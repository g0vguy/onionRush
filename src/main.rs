#![allow(non_snake_case)]

mod args;
mod chunker;
mod config;
mod download;
mod proxy;
mod resume;
mod upload;
mod upload_resume;

use anyhow::{anyhow, Context, Result};
use args::{Args, Commands, DownloadArgs};
use clap::Parser;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::Mutex;
use tracing::{error, warn};

fn setup_logging(verbose: bool, quiet: bool) {
    let env_filter = if verbose {
        "debug"
    } else if quiet {
        "error"
    } else {
        "info"
    };
    tracing_subscriber::fmt()
        .with_env_filter(env_filter)
        .with_target(false)
        .init();
}

fn output_path(url: &str, output: &Option<String>, output_dir: &Option<String>) -> PathBuf {
    if let Some(o) = output {
        return PathBuf::from(o);
    }

    let name = url
        .rsplit('/')
        .find(|s| !s.is_empty())
        .unwrap_or("download.bin");

    match output_dir {
        Some(dir) => Path::new(dir).join(name),
        None => PathBuf::from(name),
    }
}

fn spawn_interrupt_handler(quiet: bool) {
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            if !quiet {
                eprintln!("\n[!] Interrupted. Resume state has been saved for chunks that finished and were verified.");
                eprintln!("[!] Re-run the same command (same URL/output/--circuits or --chunk-size-mb) to pick up where it left off.");
            }
            std::process::exit(130);
        }
    });
}

async fn run_exec_hook(cmd: &str, out_path: &Path, quiet: bool) -> Result<()> {
    let substituted = cmd.replace("{file}", &out_path.to_string_lossy());

    if !quiet {
        println!("[*] Running --exec hook: {}", substituted);
    }

    #[cfg(target_os = "windows")]
    let status = tokio::process::Command::new("cmd")
        .arg("/C")
        .arg(&substituted)
        .status()
        .await;

    #[cfg(not(target_os = "windows"))]
    let status = tokio::process::Command::new("sh")
        .arg("-c")
        .arg(&substituted)
        .status()
        .await;

    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(anyhow!("--exec command exited with status {}", s)),
        Err(e) => Err(anyhow!("failed to run --exec command: {}", e)),
    }
}

async fn mark_chunk_complete(
    manifest: &mut resume::Manifest,
    out_path: &Path,
    index: usize,
    start: u64,
    end: u64,
) -> Result<()> {
    let hash = resume::hash_range(out_path, start, end).await?;
    if let Some(cs) = manifest.chunks.iter_mut().find(|c| c.index == index) {
        cs.completed = true;
        cs.sha256 = Some(hash);
    }
    if let Err(e) = manifest.save(out_path) {
        warn!("[!] could not persist resume state: {}", e);
    }
    Ok(())
}

fn style() -> indicatif::ProgressStyle {
    indicatif::ProgressStyle::with_template("{prefix:>10} [{bar:30}] {bytes}/{total_bytes} {bytes_per_sec} {eta}")
        .unwrap()
        .progress_chars("=>-")
}

fn aggregate_style() -> indicatif::ProgressStyle {
    indicatif::ProgressStyle::with_template("{prefix:>10} [{bar:40}] {bytes}/{total_bytes} {bytes_per_sec} {eta} ({msg})")
        .unwrap()
        .progress_chars("=>-")
}

async fn run_single_download(dl_args: &DownloadArgs, url: &str, out_path: PathBuf, quiet: bool) -> Result<PathBuf> {
    let probe_client = proxy::build_client(
        dl_args.socks(),
        &proxy::random_identity(),
        std::time::Duration::from_secs(dl_args.timeout()),
        false,
    )?;

    let target = chunker::probe(&probe_client, url)
        .await
        .context("failed to reach target host - is it online and is the SOCKS proxy reachable?")?;

    if !quiet {
        println!("[+] size: {} bytes ({:.2} GB), range support: {}",
            target.size,
            target.size as f64 / (1024.0 * 1024.0 * 1024.0),
            target.accepts_ranges
        );
    }

    let planned_chunks = if dl_args.adaptive {
        let unit_mb = dl_args.chunk_size_mb.unwrap_or_else(|| dl_args.work_unit_mb());
        if !quiet {
            println!("[*] Adaptive mode: {} MB work units, {} worker(s) pulling from a shared queue", unit_mb, dl_args.circuits());
        }
        chunker::plan_work_units(target.size, unit_mb).context("invalid work unit size")?
    } else if let Some(chunk_size_mb) = dl_args.chunk_size_mb {
        chunker::plan_chunks_by_size(target.size, chunk_size_mb).context("invalid --chunk-size-mb")?
    } else {
        chunker::plan_chunks(target.size, dl_args.circuits())
    };

    let mut manifest = match resume::Manifest::load(&out_path) {
        Some(m)
            if m.url == url
                && m.total_size == target.size
                && m.chunk_layout_matches(&planned_chunks) =>
        {
            if !quiet {
                println!("[*] Found resume state from a previous run, verifying integrity...");
            }
            m
        }
        Some(_) => {
            if !quiet {
                println!("[!] Resume state found but doesn't match this run (URL, remote size, or chunk layout changed). Starting fresh.");
            }
            resume::Manifest::delete(&out_path);
            resume::Manifest::fresh(url, &out_path, target.size, &planned_chunks)
        }
        None => resume::Manifest::fresh(url, &out_path, target.size, &planned_chunks),
    };

    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).with_context(|| format!("could not create output directory {:?}", parent))?;
    }

    let file_ok = out_path.exists()
        && std::fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0) == target.size;

    if !file_ok {
        if !quiet && manifest.chunks.iter().any(|c| c.completed) {
            println!("[!] Output file missing or wrong size; discarding resume state.");
        }
        let file = std::fs::File::create(&out_path)
            .with_context(|| format!("could not create output file {:?}", out_path))?;
        file.set_len(target.size)?;
        drop(file);
        manifest = resume::Manifest::fresh(url, &out_path, target.size, &planned_chunks);
    }

    for cs in manifest.chunks.iter_mut() {
        if cs.completed {
            match resume::hash_range(&out_path, cs.start, cs.end).await {
                Ok(h) if Some(&h) == cs.sha256.as_ref() => {}
                _ => {
                    if !quiet {
                        println!("[!] Chunk {} failed integrity check, will be re-downloaded", cs.index);
                    }
                    cs.completed = false;
                    cs.sha256 = None;
                }
            }
        }
    }
    manifest.save(&out_path)?;

    let pending: Vec<chunker::Chunk> = planned_chunks
        .into_iter()
        .filter(|c| !manifest.chunks.iter().any(|cs| cs.index == c.index && cs.completed))
        .collect();

    let already_done = manifest.chunks.iter().filter(|c| c.completed).count();
    if already_done > 0 && !quiet {
        println!(
            "[*] Resuming: {} of {} chunks already verified complete, {} remaining",
            already_done,
            manifest.chunks.len(),
            pending.len()
        );
    }

    let (completed, failures) = if pending.is_empty() {
        if !quiet {
            println!("[+] All chunks already complete and verified.");
        }
        (0, 0)
    } else if dl_args.adaptive {
        run_worker_pool(dl_args, &target.url, &out_path, pending, manifest, quiet).await?
    } else {
        run_burst(dl_args, &target.url, &out_path, pending, manifest, quiet).await?
    };
    let _ = completed;

    if failures > 0 {
        println!(
            "[-] {} chunk(s) failed. Resume state has been saved -- re-run the same command once the host is back to continue.",
            failures
        );
        return Err(anyhow!("{} chunk(s) failed, output is incomplete", failures));
    }

    let metadata = std::fs::metadata(&out_path)?;
    if metadata.len() != target.size {
        return Err(anyhow!("File size mismatch: expected {}, got {}", target.size, metadata.len()));
    }

    if let Some(expected) = &dl_args.sha256 {
        if !quiet {
            println!("[*] Verifying SHA-256 checksum...");
        }
        let actual = resume::hash_range(&out_path, 0, target.size.saturating_sub(1))
            .await
            .context("failed to hash completed file for --sha256 verification")?;

        if !actual.eq_ignore_ascii_case(expected) {
            return Err(anyhow!(
                "SHA-256 mismatch: expected {}, got {} -- file may be corrupt or the hash you supplied is wrong",
                expected,
                actual
            ));
        }
        if !quiet {
            println!("[+] SHA-256 verified: {}", actual);
        }
    }

    resume::Manifest::delete(&out_path);

    println!("[+] Download complete! File saved to: {:?}", out_path);
    if !quiet {
        println!("[+] Total size: {} bytes ({:.2} GB)",
            target.size,
            target.size as f64 / (1024.0 * 1024.0 * 1024.0)
        );
    }

    if let Some(cmd) = &dl_args.exec {
        run_exec_hook(cmd, &out_path, quiet).await?;
    }

    Ok(out_path)
}

async fn run_burst(
    dl_args: &DownloadArgs,
    url: &str,
    out_path: &Path,
    pending: Vec<chunker::Chunk>,
    mut manifest: resume::Manifest,
    quiet: bool,
) -> Result<(usize, usize)> {
    if !quiet {
        println!("[*] Downloading {} chunk(s)", pending.len());
    }

    let multi = indicatif::MultiProgress::new();
    let mut set = tokio::task::JoinSet::new();

    for chunk in pending {
        let pb = if quiet {
            indicatif::ProgressBar::hidden()
        } else {
            multi.add(indicatif::ProgressBar::new(chunk.end - chunk.start + 1))
        };
        pb.set_style(style());
        pb.set_prefix(format!("chunk {}", chunk.index));

        let dl_args = dl_args.clone();
        let url = url.to_string();
        let out_path_c = out_path.to_path_buf();
        let index = chunk.index;
        let start = chunk.start;
        let end = chunk.end;

        set.spawn(async move {
            let result = download::download_chunk(&dl_args, &url, &chunk, &out_path_c, &pb).await;
            match &result {
                Ok(()) => pb.finish_with_message("[+] done"),
                Err(e) => pb.finish_with_message(format!("[-] failed: {}", e)),
            }
            (index, start, end, result)
        });
    }

    let mut completed = 0;
    let mut failures = 0;
    let total = set.len();

    while let Some(res) = set.join_next().await {
        match res {
            Ok((index, start, end, Ok(()))) => {
                match mark_chunk_complete(&mut manifest, out_path, index, start, end).await {
                    Ok(()) => completed += 1,
                    Err(e) => {
                        error!("[-] Chunk {} downloaded but could not be hashed: {}", index, e);
                        failures += 1;
                    }
                }
            }
            Ok((index, _, _, Err(e))) => {
                error!("[-] Chunk {} failed: {}", index, e);
                failures += 1;
            }
            Err(e) => {
                error!("[-] Task panicked: {}", e);
                failures += 1;
            }
        }
        if total > 0 && !quiet {
            let progress = (completed + failures) as f64 / total as f64 * 100.0;
            eprint!("\r[*] Progress: {:.1}% ({} completed, {} failed)", progress, completed, failures);
        }
    }
    if !quiet {
        eprintln!();
    }

    Ok((completed, failures))
}

async fn run_worker_pool(
    dl_args: &DownloadArgs,
    url: &str,
    out_path: &Path,
    pending: Vec<chunker::Chunk>,
    manifest: resume::Manifest,
    quiet: bool,
) -> Result<(usize, usize)> {
    let total_bytes: u64 = pending.iter().map(|c| c.end - c.start + 1).sum();
    let total_units = pending.len();

    if !quiet {
        println!("[*] Downloading {} work unit(s) ({} bytes) with {} worker(s)", total_units, total_bytes, dl_args.circuits());
    }

    let queue = Arc::new(Mutex::new(VecDeque::from(pending)));
    let manifest = Arc::new(Mutex::new(manifest));
    let bytes_done = Arc::new(AtomicU64::new(0));
    let completed = Arc::new(AtomicUsize::new(0));
    let failures = Arc::new(AtomicUsize::new(0));

    let agg_pb = if quiet {
        indicatif::ProgressBar::hidden()
    } else {
        let pb = indicatif::ProgressBar::new(total_bytes);
        pb.set_style(aggregate_style());
        pb.set_prefix("adaptive");
        pb
    };
    agg_pb.set_message(format!("0/{} units", total_units));

    let workers = dl_args.circuits().max(1);
    let mut set = tokio::task::JoinSet::new();

    for _ in 0..workers {
        let queue = queue.clone();
        let manifest = manifest.clone();
        let bytes_done = bytes_done.clone();
        let completed = completed.clone();
        let failures = failures.clone();
        let agg_pb = agg_pb.clone();
        let dl_args = dl_args.clone();
        let url = url.to_string();
        let out_path = out_path.to_path_buf();

        set.spawn(async move {
            loop {
                let chunk = {
                    let mut q = queue.lock().await;
                    q.pop_front()
                };
                let Some(chunk) = chunk else { break };

                let unit_len = chunk.end - chunk.start + 1;
                let index = chunk.index;
                let start = chunk.start;
                let end = chunk.end;

                let hidden_pb = indicatif::ProgressBar::hidden();

                let result = download::download_chunk(&dl_args, &url, &chunk, &out_path, &hidden_pb).await;

                match result {
                    Ok(()) => {
                        let mut m = manifest.lock().await;
                        match mark_chunk_complete(&mut m, &out_path, index, start, end).await {
                            Ok(()) => {
                                let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
                                let total_done = bytes_done.fetch_add(unit_len, Ordering::Relaxed) + unit_len;
                                agg_pb.set_position(total_done);
                                agg_pb.set_message(format!("{}/{} units", done, total_units));
                            }
                            Err(e) => {
                                error!("[-] Unit {} downloaded but could not be hashed: {}", index, e);
                                failures.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                    }
                    Err(e) => {
                        error!("[-] Unit {} failed: {}", index, e);
                        failures.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        });
    }

    while set.join_next().await.is_some() {}
    agg_pb.finish_with_message(format!("{}/{} units", completed.load(Ordering::Relaxed), total_units));

    let completed = completed.load(Ordering::Relaxed);
    let failures = failures.load(Ordering::Relaxed);
    Ok((completed, failures))
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();

    match args.command {
        Commands::Download(mut dl_args) => {
            if dl_args.quiet && dl_args.verbose {
                return Err(anyhow!("--quiet and --verbose cannot be used together"));
            }
            let quiet = dl_args.quiet;

            setup_logging(dl_args.verbose, quiet);

            let file_config = config::ConfigFile::load(&dl_args.config)
                .context("failed to load config file")?;
            dl_args.apply_config(&file_config);

            let urls = dl_args.resolve_urls()?;
            let is_batch = urls.len() > 1;

            if !quiet {
                println!("[+] onionRush v{} :: Download mode", env!("CARGO_PKG_VERSION"));
                if is_batch {
                    println!("[*] Batch mode: {} URL(s) from --input-list", urls.len());
                }
            }

            spawn_interrupt_handler(quiet);

            if dl_args.verify_isolation {
                let _ = proxy::verify_isolation(dl_args.socks()).await?;
            }

            let mut succeeded = 0usize;
            let mut failed_urls: Vec<(String, anyhow::Error)> = Vec::new();

            for url in &urls {
                let out_path = if is_batch {
                    output_path(url, &None, &dl_args.output_dir)
                } else {
                    output_path(url, &dl_args.output, &dl_args.output_dir)
                };

                if is_batch && !quiet {
                    println!("\n[*] === {} -> {:?} ===", url, out_path);
                }

                match run_single_download(&dl_args, url, out_path, quiet).await {
                    Ok(_) => succeeded += 1,
                    Err(e) => {
                        if is_batch {
                            error!("[-] {} failed: {}", url, e);
                            failed_urls.push((url.clone(), e));
                        } else {
                            return Err(e);
                        }
                    }
                }
            }

            if is_batch {
                println!(
                    "\n[*] Batch complete: {}/{} succeeded",
                    succeeded,
                    urls.len()
                );
                if !failed_urls.is_empty() {
                    for (u, e) in &failed_urls {
                        println!("[-] {}: {}", u, e);
                    }
                    return Err(anyhow!("{} of {} URL(s) failed", failed_urls.len(), urls.len()));
                }
            }
        }
        Commands::Upload(mut up_args) => {
            setup_logging(up_args.verbose, up_args.quiet);

            let file_config = config::ConfigFile::load(&up_args.config)
                .context("failed to load config file")?;
            up_args.apply_config(&file_config);

            if !up_args.quiet {
                println!("[+] onionRush v{} :: Upload mode", env!("CARGO_PKG_VERSION"));
                println!("[!] WARNING: This tool is for educational purposes only");
                println!("[!] Ensure you have permission to upload to the target");
            }

            spawn_interrupt_handler(up_args.quiet);

            upload::upload_file(&up_args).await?;
        }
    }

    Ok(())
}
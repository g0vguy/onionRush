use clap::{Parser, Subcommand};

pub const DEFAULT_CIRCUITS: usize = 8;
pub const DEFAULT_SOCKS: &str = "127.0.0.1:9050";
pub const DEFAULT_RETRIES: u32 = 4;
pub const DEFAULT_TIMEOUT: u64 = 120;
pub const DEFAULT_WORK_UNIT_MB: u64 = 8;

pub const DEFAULT_UPLOAD_STREAMS: usize = 4;
pub const DEFAULT_UPLOAD_RETRIES: u32 = 3;
pub const DEFAULT_UPLOAD_TIMEOUT: u64 = 60;

#[derive(Parser, Debug, Clone)]
#[command(name = "onionRush", version, about = "Parallel multi-circuit downloader and uploader over Tor")]
pub struct Args {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand, Debug, Clone)]
pub enum Commands {
    Download(DownloadArgs),
    Upload(UploadArgs),
}

#[derive(Parser, Debug, Clone)]
pub struct DownloadArgs {
    pub url: Option<String>,

    #[arg(long)]
    pub input_list: Option<String>,

    #[arg(short, long)]
    pub output: Option<String>,

    /// Directory to write output files into when using --input-list (ignored
    #[arg(long)]
    pub output_dir: Option<String>,

    /// Number of parallel circuits/chunks (default: 8, overridable via --config)
    #[arg(short = 'n', long)]
    pub circuits: Option<usize>,

    /// Tor SOCKS5 proxy address (default: 127.0.0.1:9050, overridable via --config)
    #[arg(long)]
    pub socks: Option<String>,

    /// Retries per chunk before giving up (default: 4, overridable via --config)
    #[arg(short, long)]
    pub retries: Option<u32>,

    /// Per-request timeout in seconds (default: 120, overridable via --config)
    #[arg(short, long)]
    pub timeout: Option<u64>,

    #[arg(long)]
    pub chunk_size_mb: Option<u64>,

    #[arg(long)]
    pub adaptive: bool,

    #[arg(long)]
    pub work_unit_mb: Option<u64>,

    #[arg(long)]
    pub verify_isolation: bool,

    #[arg(long)]
    pub exec: Option<String>,

    /// Extra request headers, e.g. -H "Authorization: Bearer token" (repeatable)
    #[arg(short = 'H', long = "header")]
    pub headers: Option<Vec<String>>,

    /// Cookie string(s), e.g. --cookie "session=abc123" (repeatable)
    #[arg(long)]
    pub cookie: Option<Vec<String>>,

    /// Override the User-Agent header
    #[arg(long)]
    pub user_agent: Option<String>,

    /// Expected SHA-256 of the completed file. Optional - not every host publishes one.
    #[arg(long)]
    pub sha256: Option<String>,

    #[arg(long)]
    pub config: Option<String>,

    #[arg(short, long)]
    pub verbose: bool,

    #[arg(short = 'q', long)]
    pub quiet: bool,
}

impl DownloadArgs {
    pub fn circuits(&self) -> usize {
        self.circuits.unwrap_or(DEFAULT_CIRCUITS)
    }

    pub fn socks(&self) -> &str {
        self.socks.as_deref().unwrap_or(DEFAULT_SOCKS)
    }

    pub fn retries(&self) -> u32 {
        self.retries.unwrap_or(DEFAULT_RETRIES)
    }

    pub fn timeout(&self) -> u64 {
        self.timeout.unwrap_or(DEFAULT_TIMEOUT)
    }

    pub fn work_unit_mb(&self) -> u64 {
        self.work_unit_mb.unwrap_or(DEFAULT_WORK_UNIT_MB)
    }

    // Resolves the list of URLs to download: either the single positional
    pub fn resolve_urls(&self) -> anyhow::Result<Vec<String>> {
        match (&self.url, &self.input_list) {
            (Some(_), Some(_)) => Err(anyhow::anyhow!(
                "pass either a URL or --input-list, not both"
            )),
            (Some(u), None) => Ok(vec![u.clone()]),
            (None, Some(path)) => {
                let text = std::fs::read_to_string(path)
                    .map_err(|e| anyhow::anyhow!("could not read --input-list {path:?}: {e}"))?;
                let urls: Vec<String> = text
                    .lines()
                    .map(|l| l.trim())
                    .filter(|l| !l.is_empty() && !l.starts_with('#'))
                    .map(|l| l.to_string())
                    .collect();
                if urls.is_empty() {
                    return Err(anyhow::anyhow!("--input-list {path:?} contains no URLs"));
                }
                Ok(urls)
            }
            (None, None) => Err(anyhow::anyhow!("provide a URL or --input-list")),
        }
    }

    pub fn apply_config(&mut self, config: &crate::config::ConfigFile) {
        if self.circuits.is_none() {
            self.circuits = config.circuits;
        }
        if self.socks.is_none() {
            self.socks = config.socks.clone();
        }
        if self.retries.is_none() {
            self.retries = config.retries;
        }
        if self.timeout.is_none() {
            self.timeout = config.timeout;
        }
        if self.chunk_size_mb.is_none() {
            self.chunk_size_mb = config.chunk_size_mb;
        }
        if self.user_agent.is_none() {
            self.user_agent = config.user_agent.clone();
        }
    }
}

#[derive(Parser, Debug, Clone)]
pub struct UploadArgs {
    pub url: String,

    #[arg(short, long)]
    pub file: String,

    #[arg(short = 'H', long)]
    pub headers: Option<Vec<String>>,

    #[arg(short = 'C', long)]
    pub cookies: Option<Vec<String>>,

    #[arg(long)]
    pub interval: Option<String>,

    pub chunk_size: u64,

    #[arg(short = 'n', long)]
    pub streams: Option<usize>,

    #[arg(long)]
    pub socks: Option<String>,

    #[arg(short, long)]
    pub retries: Option<u32>,

    #[arg(short, long)]
    pub timeout: Option<u64>,

    /// Path to a TOML config file. Falls back to ~/.onionrush.toml if present.
    pub config: Option<String>,

    #[arg(short = 'q', long)]
    pub quiet: bool,

    /// Ignore any existing resume state for this file and start over
    #[arg(long)]
    pub no_resume: bool,

    #[arg(long)]
    pub session_pause_chance: Option<f64>,

    #[arg(long, default_value_t = 60)]
    pub session_pause_min: u64,

    #[arg(long, default_value_t = 300)]
    pub session_pause_max: u64,

    #[arg(long)]
    pub session_window: Option<f64>,

    #[arg(long, default_value = "file")]
    pub field_file: String,

    #[arg(long, default_value = "chunk_index")]
    pub field_index: String,

    #[arg(long, default_value = "chunk_offset")]
    pub field_offset: String,

    #[arg(long, default_value = "chunk_size")]
    pub field_size: String,

    #[arg(long)]
    pub randomize_fields: bool,

    #[arg(long)]
    pub reuse_connections: bool,

    #[arg(long)]
    pub strip_metadata: bool,

    #[arg(long)]
    pub skip_isolation_check: bool,

    #[arg(short, long)]
    pub verbose: bool,
}

impl UploadArgs {
    pub fn streams(&self) -> usize {
        self.streams.unwrap_or(DEFAULT_UPLOAD_STREAMS)
    }

    pub fn socks(&self) -> String {
        self.socks
            .clone()
            .unwrap_or_else(|| DEFAULT_SOCKS.to_string())
    }

    pub fn retries(&self) -> u32 {
        self.retries.unwrap_or(DEFAULT_UPLOAD_RETRIES)
    }

    pub fn timeout(&self) -> u64 {
        self.timeout.unwrap_or(DEFAULT_UPLOAD_TIMEOUT)
    }

    pub fn apply_config(&mut self, config: &crate::config::ConfigFile) {
        let upload = &config.upload;
        if self.socks.is_none() {
            self.socks = upload.socks.clone().or_else(|| config.socks.clone());
        }
        if self.streams.is_none() {
            self.streams = upload.streams;
        }
        if self.retries.is_none() {
            self.retries = upload.retries.or(config.retries);
        }
        if self.timeout.is_none() {
            self.timeout = upload.timeout.or(config.timeout);
        }
        if self.interval.is_none() {
            self.interval = upload.interval.clone();
        }
        if self.session_pause_chance.is_none() {
            self.session_pause_chance = upload.session_pause_chance;
        }
    }
}
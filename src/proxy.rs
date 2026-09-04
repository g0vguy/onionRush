use anyhow::{Context, Result};
use rand::Rng;
use reqwest::{Client, Proxy};
use std::time::Duration;
use tracing::{info, warn};

pub fn random_identity() -> String {
    let mut rng = rand::thread_rng();
    let n: u64 = rng.r#gen();
    format!("rush{n:x}")
}

pub fn build_client(socks_addr: &str, identity: &str, timeout: Duration, reuse_connections: bool) -> Result<Client> {
    let url = format!("socks5h://{identity}:{identity}@{socks_addr}");
    let proxy = Proxy::all(&url).context("bad socks proxy url")?;

    let mut builder = Client::builder()
        .proxy(proxy)
        .timeout(timeout)
        .tcp_keepalive(Duration::from_secs(30))
        .user_agent(random_user_agent());

    if !reuse_connections {
        builder = builder
            .pool_max_idle_per_host(0)
            .pool_idle_timeout(Duration::from_secs(0));
    }

    builder.build().context("failed building http client")
}

pub async fn verify_isolation(socks_addr: &str) -> Result<bool> {
    info!("[*] Performing Tor SOCKS isolation validation check...");
    let id_a = random_identity();
    let id_b = random_identity();

    let client_a = build_client(socks_addr, &id_a, Duration::from_secs(20), false)?;
    let client_b = build_client(socks_addr, &id_b, Duration::from_secs(20), false)?;

    let fetch_ip = |client: Client| async move {
        client
            .get("https://api.ipify.org")
            .send()
            .await?
            .text()
            .await
    };

    let (ip_a, ip_b) = tokio::join!(fetch_ip(client_a), fetch_ip(client_b));

    match (ip_a, ip_b) {
        (Ok(a), Ok(b)) => {
            let a = a.trim();
            let b = b.trim();
            if a == b {
                warn!(
                    "[!] WARNING: Tor circuit isolation check failed. Both SOCKS credentials resolved to IP: {}",
                    a
                );
                warn!("[!] Ensure that 'IsolateSOCKSAuth' is configured inside your torrc.");
                Ok(false)
            } else {
                info!("[+] Tor circuit isolation check passed: SOCKS identities mapped to different exit IPs.");
                Ok(true)
            }
        }
        _ => {
            warn!("[!] SOCKS isolation self-test could not complete (destination server offline or unreachable). Proceeding...");
            Ok(true)
        }
    }
}

pub fn random_user_agent() -> String {
    let agents = [
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36",
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:109.0) Gecko/20100101 Firefox/121.0",
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36",
        "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36",
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/119.0.0.0 Safari/537.36 Edg/119.0.0.0",
    ];
    let mut rng = rand::thread_rng();
    agents[rng.gen_range(0..agents.len())].to_string()
}
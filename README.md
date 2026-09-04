<p align="center">
  <img src="assets/banner.svg" alt="onionRush — parallel multi-circuit downloader &amp; uploader over Tor" width="680">
</p>

# onionRush 🧅

Parallel multi-circuit downloader and uploader over Tor for high-speed anonymous file transfers.

[![Rust](https://img.shields.io/badge/Rust-1.70%2B-orange.svg)](https://www.rust-lang.org/)
[![License](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Tor](https://img.shields.io/badge/Tor-Compatible-purple.svg)](https://www.torproject.org/)
[![Version](https://img.shields.io/badge/version-1.2.0-green.svg)](https://github.com/g0vguy/onionRush)

## Features

### Download
- **Parallel Downloads**: Split files into chunks and download simultaneously
- **Tor Circuit Isolation**: Each chunk uses a unique SOCKS5 auth identity for separate circuits
- **Resume Support**: Interrupted downloads resume from the last verified chunk
- **Stall Detection**: Automatically detects and recovers from stalled connections
- **Exponential Backoff**: Jittered exponential backoff between chunk retries instead of a fixed delay, so failed chunks don't all hammer the proxy in lockstep
- **Multi-Progress Bars**: Real-time per-chunk progress display
- **Integrity Verification**: SHA-256 per-chunk hashing and file size validation, plus an *optional* whole-file `--sha256` check against a known-good hash
- **Flexible Chunking**: Fixed chunk count or custom chunk size in MB
- **Config File**: Set default socks/circuits/retries/timeout/chunk-size/user-agent via `--config` or `~/.onionrush.toml`
- **Quiet Mode**: `-q, --quiet` suppresses progress bars and informational output, leaving only the final result and errors
- **Fail-Fast on Permanent Errors**: A chunk that gets a 401/403/404 back stops retrying immediately instead of burning the full `--retries` budget with backoff
- **Adaptive Work-Stealing**: `--adaptive` splits the file into many small work units pulled from a shared queue by a fixed pool of `--circuits` workers, so faster circuits naturally pick up more work instead of being paired 1:1 with a static chunk
- **Isolation Self-Test**: `--verify-isolation` opens two SOCKS identities and confirms they resolve to different exit IPs before downloading
- **Batch Downloads**: `--input-list <file>` downloads many URLs sequentially (one per line), with `--output-dir` and a pass/fail summary at the end
- **Post-Download Hook**: `--exec "<cmd>"` runs a command (with `{file}` substituted) after a successful download
- **Safe Interrupts**: Ctrl+C prints a clear resume message instead of leaving you guessing whether it's safe to stop

### Upload
- **Parallel Uploads**: Chunked multipart upload across multiple Tor streams
- **Tor Circuit Isolation**: Each stream uses an isolated SOCKS5 identity
- **Paced Scheduling**: Randomised (log-normal) or fixed inter-chunk delays to avoid pattern fingerprinting
- **Session Pausing**: Optional probabilistic session-level gaps to simulate human behaviour
- **Metadata Stripping**: Automatic EXIF/document metadata removal via `mat2` before upload
- **Isolation Verification**: Self-test confirms SOCKS identities route through different Tor exit IPs
- **Custom Form Fields**: Configurable multipart field names with optional randomised field ordering
- **Connection Reuse**: Optional persistent HTTP connections per stream for compatible endpoints
- **Exponential Backoff**: Automatic retry with jittered backoff on failure
- **Fail-Fast on Permanent Errors**: A 401/403/404 response stops retrying that chunk immediately
- **Resume Support**: Interrupted uploads resume from the last acknowledged chunk, using the exact chunk layout from the first attempt
- **Config File**: Set default socks/streams/retries/timeout/interval via `--config` (shares the same TOML file as download, under an `[upload]` table)
- **Quiet Mode**: `-q, --quiet` suppresses informational logging

## How It Works

onionRush leverages Tor's `IsolateSOCKSAuth` feature to create independent circuits per chunk. By assigning random credentials to each SOCKS5 connection, traffic is spread across multiple Tor circuits simultaneously.

```
Chunk 0 ──► Circuit A (Identity: rush1a2b3c)
Chunk 1 ──► Circuit B (Identity: rush4d5e6f)
Chunk 2 ──► Circuit C (Identity: rush7g8h9i)
   ...         ...
Chunk N ──► Circuit N (Identity: rush...)
```

## Installation

### From Source

```bash
git clone https://github.com/g0vguy/onionRush.git
cd onionRush
cargo build --release
```

Binary at `target/release/onionRush.exe` (Windows) or `target/release/onionRush` (Unix).

### From Crates.io

```bash
cargo install onionRush
```

## Requirements

- [Tor](https://www.torproject.org/) running with SOCKS5 proxy enabled
- Tor configured with `IsolateSOCKSAuth` (default on most distributions)
- *(Optional)* [`mat2`](https://0xacab.org/jvoisin/mat2) for metadata stripping on upload
- *(Optional)* A `~/.onionrush.toml` config file for download defaults — see [Config File](#config-file) below

### Tor Configuration

Add to your `torrc`:
```
SocksPort 9050 IsolateSOCKSAuth
```

## Usage

```
onionRush <COMMAND>

Commands:
  download    Download a file over Tor using parallel circuits
  upload      Upload a file over Tor using parallel streams
```

---

### Download

```bash
onionRush download [OPTIONS] <URL>
onionRush download [OPTIONS] --input-list <FILE>
```

| Option | Description | Default |
|--------|-------------|---------|
| `-o, --output <PATH>` | Output file path (single-URL mode only) | Filename from URL |
| `--input-list <FILE>` | Text file with one URL per line (`#` comments allowed) for batch downloads. Mutually exclusive with a positional `<URL>` | None |
| `--output-dir <DIR>` | Directory to write files into when using `--input-list` | Current directory |
| `-n, --circuits <NUM>` | Number of parallel circuits/chunks | 8 (or `--config`) |
| `--socks <ADDR>` | Tor SOCKS5 proxy address | 127.0.0.1:9050 (or `--config`) |
| `-r, --retries <NUM>` | Retries per chunk, with jittered exponential backoff between attempts. A 401/403/404 response skips the remaining retries for that chunk immediately, since the server is refusing the request rather than the network dropping it | 4 (or `--config`) |
| `-t, --timeout <SEC>` | Per-request timeout in seconds | 120 (or `--config`) |
| `--chunk-size-mb <MB>` | Chunk size in MB (overrides `--circuits`) | Auto (or `--config`) |
| `--adaptive` | Work-stealing scheduler: split the file into small work units and let a pool of `--circuits` workers pull from a shared queue, instead of one static chunk per circuit | Disabled |
| `--work-unit-mb <MB>` | Work-unit size in `--adaptive` mode (`--chunk-size-mb` is used instead if both are set) | 8 |
| `--verify-isolation` | Run an isolation self-test (two SOCKS identities, compare exit IPs) before downloading | Disabled |
| `--exec <CMD>` | Run this command after a successful download; `{file}` is replaced with the output path | None |
| `-H, --header <KEY: VALUE>` | Extra request header (repeatable) | None |
| `--cookie <VALUE>` | Cookie string, e.g. `session=abc` (repeatable) | None |
| `--user-agent <UA>` | Override the User-Agent header | Random (or `--config`) |
| `--sha256 <HASH>` | Expected SHA-256 of the completed file. Optional — not every host publishes one. Verified after download; mismatch fails the run | None |
| `--config <PATH>` | Path to a TOML config file with default values. Falls back to `~/.onionrush.toml` if present and this isn't given. CLI flags always win over the config file | None |
| `-v, --verbose` | Verbose logging | Disabled |
| `-q, --quiet` | Suppress progress bars and informational output; only the final result and errors print. Cannot be combined with `-v` | Disabled |

#### Examples

```bash
# Basic download
onionRush download http://example.onion/file.zip

# 16 parallel circuits
onionRush download http://example.onion/file.zip -n 16

# Fixed 1 GB chunks
onionRush download http://example.onion/file.zip --chunk-size-mb 1024

# Verbose with increased timeout and retries
onionRush download http://example.onion/file.zip -v --timeout 300 -r 10

# Custom auth header and cookie
onionRush download http://example.onion/file.zip \
  -H "Authorization: Bearer <token>" \
  --cookie "session=abc123"

# Custom User-Agent
onionRush download http://example.onion/file.zip \
  --user-agent "Mozilla/5.0 (compatible; mybot/1.0)"

# Verify the completed file against a known hash
onionRush download http://example.onion/file.zip \
  --sha256 "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"

# Use defaults from a config file, override just the circuit count
onionRush download http://example.onion/file.zip --config ~/.onionrush.toml -n 32

# Quiet mode for scripts/cron — only the final result or an error is printed
onionRush download http://example.onion/file.zip -q

# Adaptive scheduling: 12 workers pulling 16 MB work units off a shared queue
onionRush download http://example.onion/bigfile.iso --adaptive -n 12 --work-unit-mb 16

# Verify circuit isolation before starting
onionRush download http://example.onion/file.zip --verify-isolation

# Run a command after the download finishes
onionRush download http://example.onion/file.zip --exec "sha256sum {file}"

# Batch download every URL in a list, into a directory
onionRush download --input-list urls.txt --output-dir ./downloads -n 8
```

`urls.txt` is one URL per line; blank lines and lines starting with `#` are ignored:
```
# mirrors
http://example1.onion/file.zip
http://example2.onion/file.zip
```

#### Config File

`--config <PATH>` (or `~/.onionrush.toml` if present and no `--config` is given) sets defaults for `socks`, `circuits`, `retries`, `timeout`, `chunk_size_mb`, and `user_agent`. Any flag passed on the command line always overrides the config file. Upload-specific defaults (`streams`, `interval`, `session_pause_chance`, and optional per-command overrides of `socks`/`retries`/`timeout`) live under an `[upload]` table in the same file — see [Upload](#upload) below.

```toml
# ~/.onionrush.toml
socks = "127.0.0.1:9050"
circuits = 16
retries = 6
timeout = 180
chunk_size_mb = 512
user_agent = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36"

[upload]
streams = 8
interval = "rand:mean=20,jitter=10"
# socks/retries/timeout here override the top-level values above,
# only for the upload command
```

---

### Upload

```bash
onionRush upload [OPTIONS] <URL> --file <FILE> <CHUNK_SIZE>
```

| Option | Description | Default |
|--------|-------------|---------|
| `-f, --file <PATH>` | File to upload | *(required)* |
| `<CHUNK_SIZE>` | Chunk size in bytes | *(required)* |
| `-n, --streams <NUM>` | Number of parallel upload streams | 4 (or `--config`) |
| `--socks <ADDR>` | Tor SOCKS5 proxy address | 127.0.0.1:9050 (or `--config`) |
| `-r, --retries <NUM>` | Retries per chunk. A 401/403/404 response skips remaining retries for that chunk immediately | 3 (or `--config`) |
| `-t, --timeout <SEC>` | Per-request timeout in seconds | 60 (or `--config`) |
| `--config <PATH>` | Path to a TOML config file. Falls back to `~/.onionrush.toml` if present. See [Config File](#config-file) | None |
| `-q, --quiet` | Suppress informational logging; only warnings, errors, and the final result print | Disabled |
| `--no-resume` | Ignore any existing resume state for this file and start over | Disabled |
| `--interval <SPEC>` | Delay between chunks: `rand`, `rand:mean=<s>,jitter=<s>`, or integer seconds | None |
| `--session-pause-chance <0.0-1.0>` | Probability of injecting a session-level gap between chunks | None |
| `--session-pause-min <SEC>` | Minimum session gap duration | 60 |
| `--session-pause-max <SEC>` | Maximum session gap duration | 300 |
| `--session-window <HOURS>` | Spread upload evenly across a time window | None |
| `--field-file <NAME>` | Multipart field name for file data | `file` |
| `--field-index <NAME>` | Multipart field name for chunk index | `chunk_index` |
| `--field-offset <NAME>` | Multipart field name for chunk offset | `chunk_offset` |
| `--field-size <NAME>` | Multipart field name for chunk size | `chunk_size` |
| `--randomize-fields` | Randomise multipart field ordering per request | Disabled |
| `--reuse-connections` | Reuse HTTP connections per stream | Disabled |
| `--strip-metadata` | Strip file metadata via `mat2` before upload | Disabled |
| `--skip-isolation-check` | Skip SOCKS circuit isolation self-test | Disabled |
| `-H, --headers <KEY: VALUE>` | Extra request headers (repeatable) | None |
| `-C, --cookies <VALUE>` | Cookie strings (repeatable) | None |
| `-v, --verbose` | Verbose logging | Disabled |

#### Examples

```bash
# Basic upload, 4 streams, 10 MB chunks
onionRush upload http://example.onion/upload --file secret.zip 10485760

# 8 streams, randomised inter-chunk delay averaging 30s
onionRush upload http://example.onion/upload --file data.tar.gz 5242880 -n 8 --interval rand:mean=30,jitter=15

# Strip metadata, custom auth header, spread over 2-hour window
onionRush upload http://example.onion/upload --file document.pdf 2097152 \
  --strip-metadata \
  --session-window 2.0 \
  -H "Authorization: Bearer <token>"

# Reuse connections, randomise fields, skip isolation check
onionRush upload http://example.onion/upload --file archive.zip 10485760 \
  --reuse-connections \
  --randomize-fields \
  --skip-isolation-check

# Interrupted? Just re-run the same command -- already-uploaded chunks are
# skipped automatically. Add --no-resume to force a clean restart instead.
onionRush upload http://example.onion/upload --file secret.zip 10485760
```

Uploads are resumable by default: a sidecar `<file>.onionrush-upload-resume.json` tracks which chunks the server has already acknowledged, using the exact byte layout from the first attempt (so a resumed run doesn't re-jitter chunk boundaries and lose track of what was already sent). Resume is skipped when `--strip-metadata` is used, since that produces a differently-named temp file on every run. The sidecar is deleted automatically once the upload completes.

---

## Output Example

```
[+] onionRush v1.1.0 :: Download mode
[+] size: 10737418240 bytes (10.00 GB), range support: true
[*] Downloading 8 chunk(s)
   chunk 0 [==============================] 1.25 GiB/1.25 GiB 9.63 MiB/s 0s
   chunk 1 [==============================] 1.25 GiB/1.25 GiB 9.63 MiB/s 0s
   chunk 2 [==============================] 1.25 GiB/1.25 GiB 9.63 MiB/s 0s
   chunk 3 [==============================] 1.25 GiB/1.25 GiB 9.63 MiB/s 0s
   chunk 4 [==============================] 1.25 GiB/1.25 GiB 9.63 MiB/s 0s
   chunk 5 [==============================] 1.25 GiB/1.25 GiB 9.63 MiB/s 0s
   chunk 6 [==============================] 1.25 GiB/1.25 GiB 9.63 MiB/s 0s
   chunk 7 [==============================] 1.25 GiB/1.25 GiB 9.63 MiB/s 0s
[*] Progress: 100.0% (8 completed, 0 failed)
[+] Download complete! File saved to: "file.zip"
[+] Total size: 10737418240 bytes (10.00 GB)
```

With `-q, --quiet`:

```
[+] Download complete! File saved to: "file.zip"
```

## Performance Tips

1. **Circuits/Streams**: Start with `-n 8` for downloads, `-n 4` for uploads, and scale up
2. **Tor Bandwidth**: Raise limits in `torrc` if you control the relay:
   ```
   RelayBandwidthRate 50 MB
   RelayBandwidthBurst 100 MB
   ```
3. **Chunk Size**: Use `--chunk-size-mb` for large files to control memory usage
4. **Timeouts**: Slow onion services may need `--timeout 300` or higher
5. **Upload Pacing**: Use `--interval rand:mean=20,jitter=10` to blend into normal traffic patterns
6. **Repeated Runs**: If you always use the same `--circuits`/`--socks`/`--timeout`, put them in `~/.onionrush.toml` instead of retyping flags every time

7. **Uneven circuit speeds**: If some circuits are consistently much slower than others (common with Tor), try `--adaptive` so idle workers pick up more work instead of waiting on whichever chunk landed on the slow circuit

## Troubleshooting

### "failed to reach target host - is it online and is the SOCKS proxy reachable?"

- Confirm Tor is running: `systemctl status tor` (Linux) or check Windows services
- Verify SOCKS address matches `torrc` (default `127.0.0.1:9050`)
- Confirm the target is reachable via Tor Browser first

### A chunk fails immediately with "permanent failure, not retrying"

- The server returned 401, 403, or 404 for that byte range -- retrying with a new circuit won't change a server-side rejection, so onionRush stops burning retries on it right away
- Check that any `-H "Authorization: ..."` / `--cookie` you're passing is still valid
- Confirm the URL is still correct and the resource hasn't been removed

### Interrupted with Ctrl+C

- That's safe: resume state is only ever written for chunks that finished downloading/uploading *and* passed integrity verification, so nothing gets marked done prematurely
- Re-run the exact same command (same URL/file, same `--output`/`--circuits` or `--chunk-size-mb`) to pick up where it left off

### Chunks timing out or stalling

- Increase timeout: `--timeout 300`
- Reduce parallelism: `-n 4`
- Add more retries: `-r 10`

### Slow speeds

- Increase circuit count: `-n 16` or `-n 32`
- Tor will cycle exit nodes automatically across retries
- Check Tor bandwidth configuration

### "File size mismatch"

- Use `--chunk-size-mb` for finer-grained chunks
- Increase retries and timeout
- The remote file may have changed during the download

### "SHA-256 mismatch"

- Only appears if you passed `--sha256`; the file downloaded fine and passed per-chunk verification, but the whole-file hash doesn't match what you supplied
- Double-check the hash you were given actually corresponds to this file/version
- If it still fails after a fresh re-download, the remote file itself may not match its published hash

### Upload isolation check warning

- Add `IsolateSOCKSAuth` to your `torrc` `SocksPort` line
- Use `--skip-isolation-check` to bypass the check if you're certain isolation is configured elsewhere

## Building for Production

```bash
RUSTFLAGS="-C target-cpu=native" cargo build --release
```

## Security Considerations

- All traffic is routed exclusively through Tor's SOCKS5 proxy
- Unique SOCKS5 credentials per chunk enforce circuit isolation
- Upload pacing and session gaps reduce traffic-analysis correlation
- `--strip-metadata` removes EXIF/document properties before transmission
- No sensitive data is logged at the default log level

## License

MIT License — see [LICENSE](LICENSE) for details.

## Disclaimer

This tool is for educational and legitimate purposes only. Users are responsible for complying with all applicable laws and regulations. The authors assume no liability for misuse.
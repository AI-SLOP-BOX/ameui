//! Bounded HTTP(S) network-image transport, decode, and GPU texture upload.
//!
//! The transport shells out to the platform `curl` binary so TLS, proxy
//! settings, and header handling follow the host configuration. Redirects are
//! followed here rather than by curl (`-L`) so every hop is re-validated
//! against the SSRF blocklist before its body is requested. Response size,
//! wall-clock timeout, and redirect depth are all bounded before bytes reach
//! the decoder.

use std::io::Read as _;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, TryRecvError};
use std::time::{Duration, Instant};

use crate::net_image::{NetFetchError, NetFetcher};

/// Limits applied to one network-image request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HttpImageLimits {
    pub max_bytes: usize,
    pub timeout_ms: u64,
    pub max_redirects: u32,
}

impl Default for HttpImageLimits {
    fn default() -> Self {
        Self {
            max_bytes: 16 * 1024 * 1024,
            timeout_ms: 10_000,
            max_redirects: 5,
        }
    }
}

/// Request description passed to the curl transport.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpImageRequest {
    pub url: String,
    pub limits: HttpImageLimits,
}

impl HttpImageRequest {
    pub fn new(url: impl Into<String>, limits: HttpImageLimits) -> Self {
        Self {
            url: url.into(),
            limits,
        }
    }

    /// Builds the curl argument vector for one request hop: fail on HTTP
    /// error, request timeout, maximum body size, and a trailing
    /// status/redirect line the caller parses after the body.
    ///
    /// Redirects are deliberately *not* delegated to curl: `-L` would chase a
    /// `Location` into loopback, private, or link-local space that only the
    /// first URL was validated against. [`fetch_http_image`] evaluates each
    /// hop itself.
    ///
    /// `-q` disables local `.curlrc` overrides and must come first; `-g`
    /// disables URL globbing so `{a,b}` or `[1-2]` in a URL cannot expand into
    /// extra requests; `--` terminates options so a hostile URL can never be
    /// parsed as a flag.
    pub fn curl_args(&self) -> Vec<String> {
        // curl rejects `--max-time` values that overflow its millisecond
        // parser, so absurd host timeouts are clamped here while the caller's
        // own elapsed-time check still enforces the requested overall limit.
        let timeout_ms = self.limits.timeout_ms.clamp(1, MAX_CURL_TIMEOUT_MS);
        let timeout_secs = format!("{:.3}", timeout_ms as f64 / 1000.0);
        vec![
            "-q".into(),
            "-g".into(),
            "-sS".into(),
            "--fail".into(),
            "--max-time".into(),
            timeout_secs,
            "--max-filesize".into(),
            self.limits.max_bytes.max(1).to_string(),
            "--proto".into(),
            "=http,https".into(),
            "--write-out".into(),
            format!("{HTTP_META_MARKER}%{{http_code}} %{{redirect_url}}"),
            "--".into(),
            self.url.clone(),
        ]
    }
}

/// Trailer curl appends after the body so the status code and redirect target
/// can be read without scanning attacker-controlled body bytes for headers.
const HTTP_META_MARKER: &str = "\n__ame_http_meta__ ";
/// Extra bytes allowed past `max_bytes` for the trailer line.
const META_SLACK_BYTES: usize = 8 * 1024;
/// Largest per-hop `--max-time` handed to curl (one year in milliseconds).
const MAX_CURL_TIMEOUT_MS: u64 = 365 * 24 * 60 * 60 * 1000;

fn parse_http_authority(url: &str) -> Option<(&str, u16)> {
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let (rest, default_port) = if let Some(rest) = url.strip_prefix("http://") {
        (rest, 80)
    } else if let Some(rest) = url.strip_prefix("https://") {
        (rest, 443)
    } else {
        return None;
    };
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    if authority.is_empty() {
        return None;
    }
    if let Some(bracketed) = authority.strip_prefix('[') {
        let (host, tail) = bracketed.split_once(']')?;
        host.parse::<Ipv6Addr>().ok()?;
        let port = match tail {
            "" => default_port,
            suffix => suffix.strip_prefix(':')?.parse::<u16>().ok()?,
        };
        if port == 0 {
            return None;
        }
        return Some((host, port));
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().ok()?),
        None => (authority, default_port),
    };
    if host.is_empty() || host.contains([':', '[', ']']) || port == 0 {
        return None;
    }
    Some((host, port))
}

fn is_blocked_ip(ip: IpAddr) -> bool {
    let ip = ip.to_canonical();
    match ip {
        IpAddr::V4(v4) => is_blocked_ipv4(v4),
        IpAddr::V6(v6) => is_blocked_ipv6(v6),
    }
}

fn is_blocked_ipv4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_documentation()
        || ip.is_multicast()
        || octets[0] == 0
        || octets[0] >= 240
        || (octets[0] == 100 && (64..=127).contains(&octets[1]))
        || (octets[0] == 192 && octets[1] == 0 && octets[2] == 0)
        || (octets[0] == 198 && (octets[1] == 18 || octets[1] == 19))
        || (octets[0] == 192 && octets[1] == 88 && octets[2] == 99)
}

fn is_blocked_ipv6(ip: Ipv6Addr) -> bool {
    let segments = ip.segments();
    ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_multicast()
        || (segments[0] & 0xfe00) == 0xfc00
        || (segments[0] & 0xffc0) == 0xfe80
        || (segments[0] & 0xffc0) == 0xfec0
        || (segments[0] == 0x2001 && segments[1] == 0x0db8)
        || (segments[0] == 0x0064 && segments[1] == 0xff9b)
}

/// Resolves `host` and rejects the request when any resolved address is
/// loopback, private, link-local, or reserved. Returns the validated
/// addresses so curl can be pinned to exactly those (`--resolve`), closing
/// the DNS-rebinding window between validation and connection.
fn resolve_public_addresses(host: &str, port: u16) -> Result<Vec<IpAddr>, NetFetchError> {
    let mut addresses = Vec::new();
    for addr in (host, port)
        .to_socket_addrs()
        .map_err(|_| NetFetchError::Transport)?
    {
        if is_blocked_ip(addr.ip()) {
            return Err(NetFetchError::Transport);
        }
        if !addresses.contains(&addr.ip()) {
            addresses.push(addr.ip());
        }
    }
    if addresses.is_empty() {
        return Err(NetFetchError::Transport);
    }
    Ok(addresses)
}

/// Pins curl to the addresses that were validated with `--resolve` for a DNS
/// host. IP literals connect to themselves and need no pinning.
fn pinned_resolve_args(host: &str, port: u16, addresses: &[IpAddr]) -> Vec<String> {
    if host.parse::<IpAddr>().is_ok() {
        return Vec::new();
    }
    let mut args = Vec::new();
    for address in addresses {
        let rendered = match address {
            IpAddr::V4(v4) => v4.to_string(),
            IpAddr::V6(v6) => format!("[{v6}]"),
        };
        args.push("--resolve".to_owned());
        args.push(format!("{host}:{port}:{rendered}"));
    }
    args
}

/// Inserts extra options (such as `--resolve` pinning) before the `--`
/// option terminator so the URL stays last.
fn curl_command_args(request: &HttpImageRequest, extra: &[String]) -> Vec<String> {
    let mut args = request.curl_args();
    if !extra.is_empty() {
        let separator = args.len().saturating_sub(2);
        args.splice(separator..separator, extra.iter().cloned());
    }
    args
}

/// One completed curl hop: the bounded body, the HTTP status, and the
/// resolved `Location` target for a redirect response.
struct HttpHop {
    body: Vec<u8>,
    status: u16,
    redirect_url: String,
}

fn find_last_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    (0..=haystack.len() - needle.len())
        .rev()
        .find(|&start| &haystack[start..start + needle.len()] == needle)
}

/// Splits curl's stdout into the response body and the trailing
/// `http_code redirect_url` line. The trailer is always the final bytes curl
/// writes, so the last marker position is the genuine one.
fn split_curl_output(mut output: Vec<u8>) -> Result<(Vec<u8>, u16, String), NetFetchError> {
    let marker = HTTP_META_MARKER.as_bytes();
    let start = find_last_subslice(&output, marker).ok_or(NetFetchError::Transport)?;
    let meta = std::str::from_utf8(&output[start + marker.len()..])
        .map_err(|_| NetFetchError::Transport)?;
    let (code_text, redirect) = meta.split_once(' ').unwrap_or((meta, ""));
    let status = code_text
        .trim()
        .parse::<u16>()
        .map_err(|_| NetFetchError::Transport)?;
    let redirect_url = redirect.trim().to_owned();
    if redirect_url.contains("__ame_http_meta__") {
        return Err(NetFetchError::Transport);
    }
    output.truncate(start);
    Ok((output, status, redirect_url))
}

/// Runs one curl hop without following redirects, reading at most
/// `max_bytes + META_SLACK_BYTES + 1` bytes from stdout so a hostile server
/// cannot buffer past the cap in process memory, and giving up at
/// `total_timeout` (measured from `started`).
fn fetch_hop(
    url: &str,
    limits: &HttpImageLimits,
    resolve_args: &[String],
    started: Instant,
    total_timeout: Duration,
) -> Result<HttpHop, NetFetchError> {
    let request = HttpImageRequest::new(url.to_owned(), *limits);
    let mut child = Command::new("curl")
        .args(curl_command_args(&request, resolve_args))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| NetFetchError::Transport)?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(NetFetchError::Transport);
    };
    let max_bytes = limits.max_bytes;
    let read_cap = max_bytes.saturating_add(META_SLACK_BYTES);
    let (tx, rx) = mpsc::channel();
    let reader = std::thread::spawn(move || {
        let limit = u64::try_from(read_cap)
            .unwrap_or(u64::MAX)
            .saturating_add(1);
        let mut bytes = Vec::new();
        let result = stdout.take(limit).read_to_end(&mut bytes).map(|_| bytes);
        let _ = tx.send(result);
    });
    let read_result = loop {
        match rx.try_recv() {
            Ok(result) => break result,
            Err(TryRecvError::Disconnected) => break Err(std::io::Error::other("reader exited")),
            Err(TryRecvError::Empty) => {
                if started.elapsed() >= total_timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = reader.join();
                    return Err(NetFetchError::Transport);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    };
    let output = match read_result {
        Ok(bytes) if bytes.len() <= read_cap => bytes,
        _ => {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            return Err(NetFetchError::Transport);
        }
    };
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < total_timeout => {
                std::thread::sleep(Duration::from_millis(5));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Err(NetFetchError::Transport);
            }
        }
    };
    let _ = reader.join();
    if !status.success() {
        return Err(match status.code() {
            Some(28) => NetFetchError::Transport,
            _ => NetFetchError::NoResponse,
        });
    }
    let (body, status_code, redirect_url) = split_curl_output(output)?;
    if body.len() > max_bytes {
        return Err(NetFetchError::Transport);
    }
    Ok(HttpHop {
        body,
        status: status_code,
        redirect_url,
    })
}

/// Fetches a URL synchronously through `curl`, following redirects one hop at
/// a time and validating every hop with `validate` before connecting.
///
/// `curl --max-filesize` is enforced by curl itself, but the response is also
/// read through a bounded window so a hostile or misbehaving server (for
/// example a chunked response) can never buffer more than the cap in process
/// memory. The wall-clock timeout covers the whole redirect chain.
fn fetch_with_validator(
    request: &HttpImageRequest,
    mut validate: impl FnMut(&str) -> Result<Vec<IpAddr>, NetFetchError>,
) -> Result<Vec<u8>, NetFetchError> {
    let started = Instant::now();
    let total_timeout = Duration::from_millis(request.limits.timeout_ms.max(1));
    let mut url = request.url.clone();
    let mut redirects = 0u32;
    loop {
        let (host, port) = parse_http_authority(&url).ok_or(NetFetchError::Transport)?;
        let addresses = validate(&url)?;
        let resolve_args = pinned_resolve_args(host, port, &addresses);
        let elapsed = started.elapsed();
        if elapsed >= total_timeout {
            return Err(NetFetchError::Transport);
        }
        let remaining_ms = u64::try_from((total_timeout - elapsed).as_millis())
            .unwrap_or(u64::MAX)
            .max(1);
        let hop_limits = HttpImageLimits {
            timeout_ms: remaining_ms,
            ..request.limits
        };
        let hop = fetch_hop(&url, &hop_limits, &resolve_args, started, total_timeout)?;
        if matches!(hop.status, 301 | 302 | 303 | 307 | 308) {
            if redirects >= request.limits.max_redirects || hop.redirect_url.is_empty() {
                return Err(NetFetchError::Transport);
            }
            redirects += 1;
            url = hop.redirect_url;
            continue;
        }
        return if (200..300).contains(&hop.status) {
            Ok(hop.body)
        } else {
            Err(NetFetchError::NoResponse)
        };
    }
}

/// Fetches a URL synchronously through `curl`, returning bounded response bytes.
///
/// Redirect hops are followed manually and each target is resolved and
/// checked against the private/loopback/link-local blocklist, so a public URL
/// cannot redirect the fetcher into internal networks. Validated addresses
/// are pinned for curl with `--resolve` against DNS rebinding.
pub fn fetch_http_image(request: &HttpImageRequest) -> Result<Vec<u8>, NetFetchError> {
    fetch_with_validator(request, |url| {
        let (host, port) = parse_http_authority(url).ok_or(NetFetchError::Transport)?;
        resolve_public_addresses(host, port)
    })
}

/// Runs the redirect-validated fetch without the address blocklist; only
/// tests may call this with a loopback fixture server.
fn fetch_http_image_unchecked(request: &HttpImageRequest) -> Result<Vec<u8>, NetFetchError> {
    fetch_with_validator(request, |url| {
        let (host, port) = parse_http_authority(url).ok_or(NetFetchError::Transport)?;
        if let Ok(address) = host.parse::<IpAddr>() {
            return Ok(vec![address]);
        }
        let addresses: Vec<IpAddr> = (host, port)
            .to_socket_addrs()
            .map_err(|_| NetFetchError::Transport)?
            .map(|addr| addr.ip())
            .collect();
        if addresses.is_empty() {
            return Err(NetFetchError::Transport);
        }
        Ok(addresses)
    })
}

/// `NetFetcher` adapter backed by the bounded curl transport, so callers can
/// feed it directly into [`crate::net_image::NetImageLoader`].
#[derive(Clone, Copy, Debug, Default)]
pub struct CurlHttpFetcher {
    limits: HttpImageLimits,
}

impl CurlHttpFetcher {
    pub fn new(limits: HttpImageLimits) -> Self {
        Self { limits }
    }
}

impl NetFetcher for CurlHttpFetcher {
    fn take(&mut self, url: &str) -> Option<Vec<u8>> {
        fetch_http_image(&HttpImageRequest::new(url, self.limits)).ok()
    }

    fn cancel(&mut self, _url: &str) {}
}

/// Decoded RGBA8 bitmap ready for GPU upload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodedNetImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Decodes image bytes with the same 4096px / 16MP bounds as inline images.
pub fn decode_net_image(bytes: &[u8]) -> Result<DecodedNetImage, String> {
    const MAX_DIMENSION: u32 = 4096;
    const MAX_PIXELS: u64 = 16 * 1024 * 1024;
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| format!("invalid network image: {error}"))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_PIXELS.saturating_mul(8));
    let mut reader = reader;
    reader.limits(limits);
    let decoded = reader
        .decode()
        .map_err(|error| format!("invalid network image: {error}"))?;
    let width = decoded.width();
    let height = decoded.height();
    if width == 0
        || height == 0
        || width > MAX_DIMENSION
        || height > MAX_DIMENSION
        || u64::from(width) * u64::from(height) > MAX_PIXELS
    {
        return Err("network image exceeds the 4096 pixel / 16 megapixel limit".to_owned());
    }
    Ok(DecodedNetImage {
        width,
        height,
        rgba: decoded.to_rgba8().into_raw(),
    })
}

/// Uploads a decoded bitmap into a wgpu texture owned by the renderer.
pub fn upload_net_image_texture(
    device: &vello::wgpu::Device,
    queue: &vello::wgpu::Queue,
    image: &DecodedNetImage,
) -> vello::wgpu::Texture {
    let texture = device.create_texture(&vello::wgpu::TextureDescriptor {
        label: Some("ame-net-image"),
        size: vello::wgpu::Extent3d {
            width: image.width,
            height: image.height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: vello::wgpu::TextureDimension::D2,
        format: vello::wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: vello::wgpu::TextureUsages::TEXTURE_BINDING | vello::wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        vello::wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: vello::wgpu::Origin3d::ZERO,
            aspect: vello::wgpu::TextureAspect::All,
        },
        &image.rgba,
        vello::wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(image.width * 4),
            rows_per_image: Some(image.height),
        },
        vello::wgpu::Extent3d {
            width: image.width,
            height: image.height,
            depth_or_array_layers: 1,
        },
    );
    texture
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    fn serve_once(response: &'static [u8], delay_ms: u64) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().expect("accept");
            let mut buffer = [0u8; 1024];
            let _ = socket.read(&mut buffer);
            if delay_ms > 0 {
                std::thread::sleep(Duration::from_millis(delay_ms));
            }
            let _ = socket.write_all(response);
            let _ = socket.flush();
            let _ = tx.send(());
        });
        let _ = rx;
        format!("http://{addr}/image")
    }

    fn serve_redirect_once(location: String) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().expect("accept");
            let mut buffer = [0u8; 1024];
            let _ = socket.read(&mut buffer);
            let response = format!(
                "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            let _ = socket.write_all(response.as_bytes());
            let _ = socket.flush();
        });
        format!("http://{addr}/redirect")
    }

    fn curl_available() -> bool {
        std::process::Command::new("curl")
            .arg("--version")
            .output()
            .is_ok()
    }

    #[test]
    fn curl_args_enforce_size_timeout_and_single_hop_limits() {
        let request = HttpImageRequest::new(
            "https://example.invalid/a.png",
            HttpImageLimits {
                max_bytes: 2048,
                timeout_ms: 1500,
                max_redirects: 3,
            },
        );
        let args = request.curl_args();
        assert!(args.windows(2).any(|w| w == ["--max-filesize", "2048"]));
        assert!(args.windows(2).any(|w| w == ["--max-time", "1.500"]));
        assert!(args.contains(&"--fail".to_owned()));
        assert_eq!(args.first().map(String::as_str), Some("-q"));
        // URL globbing must be disabled so `{a,b}` / `[1-2]` cannot expand
        // one validated URL into extra curl requests.
        assert!(args.contains(&"-g".to_owned()));
        assert!(args.windows(2).any(|w| w == ["--proto", "=http,https"]));
        // Redirects are followed and validated in Rust, never by curl's -L.
        assert!(!args.iter().any(|arg| arg == "-L" || arg == "--location"));
        assert!(args.iter().all(|arg| arg != "--proto-redir"));
        let write_out = args
            .windows(2)
            .find(|w| w[0] == "--write-out")
            .map(|w| w[1].as_str())
            .expect("trailer option");
        assert!(write_out.contains(HTTP_META_MARKER));
        assert!(write_out.contains("%{http_code}"));
        assert!(write_out.contains("%{redirect_url}"));
        assert_eq!(args[args.len() - 2], "--");
        assert_eq!(args.last().unwrap(), "https://example.invalid/a.png");
    }

    #[test]
    fn resolve_fields_pin_domains_and_skip_ip_literals() {
        let public: [IpAddr; 2] = [
            "93.184.216.34".parse().unwrap(),
            "2606:2800:220:1:248:1893:25c8:1946".parse().unwrap(),
        ];
        let args = pinned_resolve_args("example.com", 443, &public);
        assert_eq!(
            args,
            vec![
                "--resolve",
                "example.com:443:93.184.216.34",
                "--resolve",
                "example.com:443:[2606:2800:220:1:248:1893:25c8:1946]",
            ]
        );
        let literal = ["127.0.0.1".parse().unwrap()];
        assert!(pinned_resolve_args("127.0.0.1", 8080, &literal).is_empty());
    }

    #[test]
    fn rejects_private_loopback_link_local_and_bad_schemes() {
        assert!(is_blocked_ip("127.0.0.1".parse().unwrap()));
        assert!(is_blocked_ip("10.0.0.5".parse().unwrap()));
        assert!(is_blocked_ip("172.16.4.5".parse().unwrap()));
        assert!(is_blocked_ip("192.168.1.20".parse().unwrap()));
        assert!(is_blocked_ip("169.254.169.254".parse().unwrap()));
        assert!(is_blocked_ip("100.64.0.1".parse().unwrap()));
        assert!(is_blocked_ip("0.0.0.0".parse().unwrap()));
        assert!(is_blocked_ip("::1".parse().unwrap()));
        assert!(is_blocked_ip("fe80::1".parse().unwrap()));
        assert!(is_blocked_ip("fc00::1".parse().unwrap()));
        assert!(is_blocked_ip("::ffff:127.0.0.1".parse().unwrap()));
        assert!(!is_blocked_ip("8.8.8.8".parse().unwrap()));
        assert!(!is_blocked_ip("1.1.1.1".parse().unwrap()));
        assert!(!is_blocked_ip("2606:4700:4700::1111".parse().unwrap()));

        assert_eq!(
            parse_http_authority("http://example.com/a"),
            Some(("example.com", 80))
        );
        assert_eq!(
            parse_http_authority("https://example.com:8443/a?b"),
            Some(("example.com", 8443))
        );
        assert_eq!(
            parse_http_authority("http://[::1]:8080/a"),
            Some(("::1", 8080))
        );
        assert_eq!(
            parse_http_authority("https://user@example.com/"),
            Some(("example.com", 443))
        );
        assert_eq!(parse_http_authority("file:///etc/passwd"), None);
        assert_eq!(parse_http_authority("https://example.com/a b"), None);
        assert_eq!(parse_http_authority("https://[::1/a"), None);

        let local = serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\npng!", 0);
        let blocked = fetch_http_image(&HttpImageRequest::new(local, HttpImageLimits::default()));
        assert_eq!(blocked, Err(NetFetchError::Transport));
        for url in [
            "http://localhost:1/a",
            "http://169.254.169.254/latest/meta-data",
            "http://10.0.0.1/a",
            "http://[::1]:8080/a",
            "ftp://example.com/a",
        ] {
            assert!(
                fetch_http_image(&HttpImageRequest::new(url, HttpImageLimits::default())).is_err()
            );
        }
    }

    #[test]
    fn fetches_success_and_reports_non_2xx() {
        if !curl_available() {
            return;
        }
        let ok_url = serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\npng!", 0);
        let bytes =
            fetch_http_image_unchecked(&HttpImageRequest::new(ok_url, HttpImageLimits::default()))
                .expect("success");
        assert_eq!(bytes, b"png!");
        let missing_url = serve_once(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n", 0);
        assert_eq!(
            fetch_http_image_unchecked(&HttpImageRequest::new(
                missing_url,
                HttpImageLimits::default()
            )),
            Err(NetFetchError::NoResponse)
        );
    }

    #[test]
    fn follows_redirects_manually_within_the_hop_cap() {
        if !curl_available() {
            return;
        }
        let final_url = serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nfinal!", 0);
        let redirect_url = serve_redirect_once(final_url.clone());
        let request = HttpImageRequest::new(redirect_url.clone(), HttpImageLimits::default());
        assert_eq!(fetch_http_image_unchecked(&request), Ok(b"final!".to_vec()));
        // Zero redirect allowance refuses a redirect before following it.
        let second_target = serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nfinal!", 0);
        let second_redirect = serve_redirect_once(second_target);
        let no_redirects = HttpImageRequest::new(
            second_redirect,
            HttpImageLimits {
                max_redirects: 0,
                ..HttpImageLimits::default()
            },
        );
        assert_eq!(
            fetch_http_image_unchecked(&no_redirects),
            Err(NetFetchError::Transport)
        );
    }

    #[test]
    fn redirect_hops_are_revalidated_and_blocked_targets_are_not_fetched() {
        if !curl_available() {
            return;
        }
        let final_url = serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nsecret", 0);
        let redirect_url = serve_redirect_once(final_url.clone());
        let request = HttpImageRequest::new(redirect_url.clone(), HttpImageLimits::default());
        let mut hops = Vec::new();
        let result = fetch_with_validator(&request, |url| {
            hops.push(url.to_owned());
            if url == redirect_url {
                Ok(vec!["127.0.0.1".parse().unwrap()])
            } else {
                Err(NetFetchError::Transport)
            }
        });
        assert_eq!(result, Err(NetFetchError::Transport));
        assert_eq!(
            hops,
            vec![redirect_url, final_url],
            "the redirect target must be validated like the initial URL"
        );
    }

    #[test]
    fn redirect_targets_with_other_schemes_are_rejected() {
        if !curl_available() {
            return;
        }
        let redirect_url = serve_redirect_once("file:///etc/passwd".to_owned());
        let request = HttpImageRequest::new(redirect_url, HttpImageLimits::default());
        assert_eq!(
            fetch_http_image_unchecked(&request),
            Err(NetFetchError::Transport)
        );
    }

    #[test]
    fn extreme_timeout_does_not_overflow_the_deadline() {
        if !curl_available() {
            return;
        }
        let url = serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\npng!", 0);
        let request = HttpImageRequest::new(
            url,
            HttpImageLimits {
                timeout_ms: u64::MAX,
                ..HttpImageLimits::default()
            },
        );
        assert_eq!(fetch_http_image_unchecked(&request), Ok(b"png!".to_vec()));
    }

    #[test]
    fn enforces_timeout_and_oversized_body_limits() {
        if !curl_available() {
            return;
        }
        let slow_url = serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nslow", 500);
        let start = Instant::now();
        let limits = HttpImageLimits {
            timeout_ms: 50,
            ..HttpImageLimits::default()
        };
        assert!(fetch_http_image_unchecked(&HttpImageRequest::new(slow_url, limits)).is_err());
        assert!(start.elapsed() < Duration::from_millis(450));
        let big = b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n0123456789012345678901234567890123456789012345678901234567890123456789012345678901234567890123456789";
        let big_url = serve_once(big, 0);
        let limits = HttpImageLimits {
            max_bytes: 16,
            ..HttpImageLimits::default()
        };
        assert!(fetch_http_image_unchecked(&HttpImageRequest::new(big_url, limits)).is_err());

        // Length-less streaming body: curl cannot pre-reject from a header, so
        // the bounded read must cap in-process buffering and fail the fetch.
        let streamed = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n0123456789012345678901234567890123456789012345678901234567890123456789";
        let streamed_url = serve_once(streamed, 0);
        assert!(fetch_http_image_unchecked(&HttpImageRequest::new(streamed_url, limits)).is_err());
    }

    #[test]
    fn decodes_bounded_rgba_and_rejects_corrupt_payloads() {
        let mut encoded = Vec::new();
        let image = image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]));
        image::DynamicImage::ImageRgba8(image)
            .write_to(
                &mut std::io::Cursor::new(&mut encoded),
                image::ImageFormat::Png,
            )
            .expect("encode");
        let decoded = decode_net_image(&encoded).expect("decode");
        assert_eq!((decoded.width, decoded.height), (2, 2));
        assert_eq!(decoded.rgba.len(), 16);
        assert!(decode_net_image(b"not an image").is_err());
    }
}

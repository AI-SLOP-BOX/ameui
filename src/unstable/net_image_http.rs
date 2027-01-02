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

use crate::net_image::{NetFetchError, NetFetcher, parse_url_authority as parse_http_authority};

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
        || segments[..6] == [0; 6]
        || (segments[..5] == [0, 0, 0, 0, 0xffff] && segments[5] == 0)
        || (segments[0] & 0xfe00) == 0xfc00
        || (segments[0] & 0xffc0) == 0xfe80
        || (segments[0] & 0xffc0) == 0xfec0
        || segments[0] == 0x0100 && segments[1] == 0 // 100::/64 discard-only
        || (segments[0] == 0x2001 && (segments[1] == 0x0db8 || segments[1] == 0x0000))
        || segments[0] == 0x2002
        || (segments[0] == 0x0064 && segments[1] == 0xff9b)
}

/// Resolves `host` within `time_left` and rejects the request when any
/// resolved address is loopback, private, link-local, or reserved. Returns the
/// validated addresses so curl can be pinned to exactly those (`--resolve`),
/// closing the DNS-rebinding window between validation and connection. The
/// system resolver is blocking and has its own retry schedule, so it runs on a
/// helper thread that is abandoned at the request deadline.
fn resolve_public_addresses(
    host: &str,
    port: u16,
    time_left: Duration,
) -> Result<Vec<IpAddr>, NetFetchError> {
    let resolved = if let Ok(ip) = host.parse::<IpAddr>() {
        vec![ip]
    } else {
        if time_left.is_zero() {
            return Err(NetFetchError::Transport);
        }
        let (tx, rx) = mpsc::channel();
        let owned_host = host.to_owned();
        std::thread::spawn(move || {
            let result = (owned_host.as_str(), port)
                .to_socket_addrs()
                .map(|addrs| addrs.map(|addr| addr.ip()).collect::<Vec<_>>())
                .map_err(|_| NetFetchError::Transport);
            let _ = tx.send(result);
        });
        rx.recv_timeout(time_left)
            .map_err(|_| NetFetchError::Transport)??
    };
    let mut addresses = Vec::new();
    for ip in resolved {
        if is_blocked_ip(ip) {
            return Err(NetFetchError::Transport);
        }
        if !addresses.contains(&ip) {
            addresses.push(ip);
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
    mut validate: impl FnMut(&str, Duration) -> Result<Vec<IpAddr>, NetFetchError>,
) -> Result<Vec<u8>, NetFetchError> {
    let started = Instant::now();
    let total_timeout = Duration::from_millis(request.limits.timeout_ms.max(1));
    let mut url = request.url.clone();
    let mut redirects = 0u32;
    loop {
        let (host, port) = parse_http_authority(&url).ok_or(NetFetchError::Transport)?;
        let elapsed = started.elapsed();
        if elapsed >= total_timeout {
            return Err(NetFetchError::Transport);
        }
        let addresses = validate(&url, total_timeout - elapsed)?;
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
    fetch_with_validator(request, |url, time_left| {
        let (host, port) = parse_http_authority(url).ok_or(NetFetchError::Transport)?;
        resolve_public_addresses(host, port, time_left)
    })
}

/// Runs the redirect-validated fetch without the address blocklist; only
/// tests may call this with a loopback fixture server.
#[cfg(test)]
fn fetch_http_image_unchecked(request: &HttpImageRequest) -> Result<Vec<u8>, NetFetchError> {
    fetch_with_validator(request, |url, time_left| {
        let (host, port) = parse_http_authority(url).ok_or(NetFetchError::Transport)?;
        let resolved = if let Ok(address) = host.parse::<IpAddr>() {
            vec![address]
        } else {
            if time_left.is_zero() {
                return Err(NetFetchError::Transport);
            }
            let (tx, rx) = mpsc::channel();
            let owned_host = host.to_owned();
            std::thread::spawn(move || {
                let result = (owned_host.as_str(), port)
                    .to_socket_addrs()
                    .map(|addrs| addrs.map(|addr| addr.ip()).collect::<Vec<_>>())
                    .map_err(|_| NetFetchError::Transport);
                let _ = tx.send(result);
            });
            rx.recv_timeout(time_left)
                .map_err(|_| NetFetchError::Transport)??
        };
        if resolved.is_empty() {
            return Err(NetFetchError::Transport);
        }
        Ok(resolved)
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
#[path = "net_image_http_tests.rs"]
mod tests;

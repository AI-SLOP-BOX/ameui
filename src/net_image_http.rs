//! Bounded HTTP(S) network-image transport, decode, and GPU texture upload.
//!
//! The transport shells out to the platform `curl` binary so TLS, redirects,
//! and proxy settings follow the host configuration. Response size, wall-clock
//! timeout, and redirect depth are all bounded before bytes reach the decoder.

use std::io::Read as _;
use std::process::{Command, Stdio};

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

    /// Builds the curl argument vector enforcing fail-on-HTTP-error, redirect
    /// cap, request timeout, and maximum body size.
    pub fn curl_args(&self) -> Vec<String> {
        let timeout_secs = format!("{:.3}", self.limits.timeout_ms.max(1) as f64 / 1000.0);
        vec![
            "-sS".into(),
            "-L".into(),
            "--fail".into(),
            "--max-time".into(),
            timeout_secs,
            "--max-filesize".into(),
            self.limits.max_bytes.max(1).to_string(),
            "--max-redirs".into(),
            self.limits.max_redirects.to_string(),
            "--proto".into(),
            "=http,https".into(),
            self.url.clone(),
        ]
    }
}

/// Fetches a URL synchronously through `curl`, returning bounded response bytes.
///
/// `curl --max-filesize` is enforced by curl itself, but the response is also
/// read through a `max_bytes + 1` window so a hostile or misbehaving server
/// (for example a chunked response) can never buffer more than the cap in
/// process memory.
pub fn fetch_http_image(request: &HttpImageRequest) -> Result<Vec<u8>, NetFetchError> {
    let max_bytes = request.limits.max_bytes;
    let mut child = Command::new("curl")
        .args(request.curl_args())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| NetFetchError::Transport)?;
    let mut bytes = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        let limit = u64::try_from(max_bytes)
            .unwrap_or(u64::MAX)
            .saturating_add(1);
        if stdout.take(limit).read_to_end(&mut bytes).is_err() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(NetFetchError::Transport);
        }
    }
    if bytes.len() > max_bytes {
        let _ = child.kill();
        let _ = child.wait();
        return Err(NetFetchError::Transport);
    }
    let status = child.wait().map_err(|_| NetFetchError::Transport)?;
    if !status.success() {
        return Err(match status.code() {
            Some(28) => NetFetchError::Transport,
            _ => NetFetchError::NoResponse,
        });
    }
    Ok(bytes)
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
        usage: vello::wgpu::TextureUsages::TEXTURE_BINDING
            | vello::wgpu::TextureUsages::COPY_DST,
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

    fn curl_available() -> bool {
        std::process::Command::new("curl")
            .arg("--version")
            .output()
            .is_ok()
    }

    #[test]
    fn curl_args_enforce_size_timeout_and_redirect_limits() {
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
        assert!(args.windows(2).any(|w| w == ["--max-redirs", "3"]));
        assert!(args.contains(&"--fail".to_owned()));
    }

    #[test]
    fn fetches_success_and_reports_non_2xx() {
        if !curl_available() {
            return;
        }
        let ok_url = serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\npng!", 0);
        let bytes = fetch_http_image(&HttpImageRequest::new(ok_url, HttpImageLimits::default()))
            .expect("success");
        assert_eq!(bytes, b"png!");
        let missing_url = serve_once(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n",
            0,
        );
        assert_eq!(
            fetch_http_image(&HttpImageRequest::new(
                missing_url,
                HttpImageLimits::default()
            )),
            Err(NetFetchError::NoResponse)
        );
    }

    #[test]
    fn enforces_timeout_and_oversized_body_limits() {
        if !curl_available() {
            return;
        }
        let slow_url = serve_once(
            b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nslow",
            500,
        );
        let start = Instant::now();
        let limits = HttpImageLimits {
            timeout_ms: 50,
            ..HttpImageLimits::default()
        };
        assert!(fetch_http_image(&HttpImageRequest::new(slow_url, limits)).is_err());
        assert!(start.elapsed() < Duration::from_millis(450));
        let big = b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n0123456789012345678901234567890123456789012345678901234567890123456789012345678901234567890123456789";
        let big_url = serve_once(big, 0);
        let limits = HttpImageLimits {
            max_bytes: 16,
            ..HttpImageLimits::default()
        };
        assert!(fetch_http_image(&HttpImageRequest::new(big_url, limits)).is_err());

        // Length-less streaming body: curl cannot pre-reject from a header, so
        // the bounded read must cap in-process buffering and fail the fetch.
        let streamed = b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n0123456789012345678901234567890123456789012345678901234567890123456789";
        let streamed_url = serve_once(streamed, 0);
        assert!(fetch_http_image(&HttpImageRequest::new(streamed_url, limits)).is_err());
    }

    #[test]
    fn decodes_bounded_rgba_and_rejects_corrupt_payloads() {
        let mut encoded = Vec::new();
        let image = image::RgbaImage::from_pixel(2, 2, image::Rgba([10, 20, 30, 255]));
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut std::io::Cursor::new(&mut encoded), image::ImageFormat::Png)
            .expect("encode");
        let decoded = decode_net_image(&encoded).expect("decode");
        assert_eq!((decoded.width, decoded.height), (2, 2));
        assert_eq!(decoded.rgba.len(), 16);
        assert!(decode_net_image(b"not an image").is_err());
    }
}

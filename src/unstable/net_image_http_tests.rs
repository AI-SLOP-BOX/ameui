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
    // IPv4-compatible, IPv4-translated, 6to4, Teredo, and discard prefixes
    // embed or tunnel IPv4 and must not escape the blocklist.
    assert!(is_blocked_ip("::7f00:1".parse().unwrap()));
    assert!(is_blocked_ip("::127.0.0.1".parse().unwrap()));
    assert!(is_blocked_ip("::ffff:0:7f00:1".parse().unwrap()));
    assert!(is_blocked_ip("2002:7f00:1::".parse().unwrap()));
    assert!(is_blocked_ip("2001::1".parse().unwrap()));
    assert!(is_blocked_ip("100::1".parse().unwrap()));
    assert!(is_blocked_ip("64:ff9b::7f00:1".parse().unwrap()));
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
        parse_http_authority("http://127.0.0.1/a"),
        Some(("127.0.0.1", 80))
    );
    assert_eq!(
        parse_http_authority("https://example.com/a@b"),
        Some(("example.com", 443))
    );
    // Userinfo can leak credentials and lets a URL name one host while
    // another parser reads a different one, so it is rejected outright.
    assert_eq!(parse_http_authority("https://user@example.com/"), None);
    assert_eq!(parse_http_authority("https://user:pass@example.com/"), None);
    assert_eq!(parse_http_authority("https://example.com@127.0.0.1/"), None);
    assert_eq!(parse_http_authority("https://a@b@example.com/"), None);
    assert_eq!(
        parse_http_authority("https://example.com\\@127.0.0.1/"),
        None
    );
    assert_eq!(parse_http_authority("file:///etc/passwd"), None);
    assert_eq!(parse_http_authority("https://example.com/a b"), None);
    assert_eq!(parse_http_authority("https://[::1/a"), None);
    assert_eq!(parse_http_authority("https://example.com:0/a"), None);
    assert_eq!(parse_http_authority("https://example.com:70000/a"), None);
    assert_eq!(parse_http_authority("https://example..com/a"), None);
    assert_eq!(parse_http_authority("https://example.com./a"), None);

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
fn rejects_numeric_host_forms_curl_reads_as_ip_literals() {
    // libcurl accepts legacy octal/hex/decimal IPv4 forms; e.g. it reads
    // `0177.0.0.1` as 127.0.0.1, while the system resolver hands Rust
    // 177.0.0.1, so the address check alone sees a public host and curl
    // bypasses --resolve for IP literals. Every such form must be rejected
    // before validation or fetch.
    for host in [
        "0177.0.0.1",
        "0x7f000001",
        "0X7F000001",
        "0x7f.0.0.1",
        "2130706433",
        "127.1",
        "127.0.1",
        "017700000001",
    ] {
        let url = format!("http://{host}:80/a");
        assert_eq!(parse_http_authority(&url), None, "{host} must be rejected");
        assert_eq!(
            fetch_http_image_unchecked(&HttpImageRequest::new(
                &url,
                HttpImageLimits::default()
            )),
            Err(NetFetchError::Transport),
            "{host} must never reach curl"
        );
    }
    assert_eq!(
        parse_http_authority("http://8.8.8.8/a"),
        Some(("8.8.8.8", 80))
    );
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
    let result = fetch_with_validator(&request, |url, _| {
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

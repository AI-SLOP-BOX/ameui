# Network image loading

`net_image_http` provides the bounded transport used by `NetImageLoader`:

- `CurlHttpFetcher` implements `NetFetcher` using the host `curl` binary with
  `--fail`, `--max-time`, `--max-filesize`, and `--max-redirs` limits.
- `decode_net_image` enforces the same 4096 px / 16 MP decode budget as inline
  images.
- `upload_net_image_texture` creates and writes an RGBA8 wgpu texture for the
  renderer.

`HttpImageRequest::curl_args` is pinned by tests for limit propagation, and the
fetcher is tested against a loopback HTTP server for success, non-2xx, timeout,
and oversized-response handling. Cache LRU behavior remains covered by the
existing `net_image` tests.

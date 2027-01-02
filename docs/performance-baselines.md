# Performance baselines

These measurements are environment-specific observations, not cross-machine
performance guarantees or CI thresholds. Record the build mode, hardware, sample
count, and workload when comparing future runs.

The pinned policy/decision foundations added in this session are a different
kind of artifact and are **not measurements**; they are collected separately in
[Pinned performance policy foundations](#pinned-performance-policy-foundations-not-measurements)
at the end of this document.

The native `FrameMetrics` HUD and `AME_UI_DIAGNOSTICS=1` output group primary
pointer releases that arrive before the next successful frame. `input_release_count`
shows how many clicks are included; end-to-end latency starts at the first
release, while `dispatch` sums the synchronous work of the grouped releases.
This preserves the oldest click's wait when the event loop is busy.
`redraw_wait` (release-to-redraw) and `present_overhead` (redraw-to-present
minus measured frame work) help distinguish scheduling delay from render work,
but presentation timing does not include physical display scanout or completed
GPU execution. The `app`/`widget` callback segmentation and surface-acquire
retries are not instrumented (both read as `None`); only grouping, synchronous
dispatch, and the end-to-end spans are wired.

## macOS Apple M4, 2026-10-30

Command: `cargo run --example bench_catalog -- 10` (development profile)

The benchmark renders the real `workspace_catalog.ame` screen at 600×440 and
980×680, with 10 warmup frames and 10 measured frames per viewport. It updates
live bindings on each frame, rebuilds the shared view tree, records the UI into
a Vello scene, submits the scene to an offscreen GPU texture, then waits for GPU
completion. The host reported `Apple M4 (Metal, IntegratedGpu)` and no Vello CPU
fallback.

| Catalog rows | Binding update p50 | Tree build p50 | Layout + scene p50 | GPU completion p50 | Total p50 | Total p95 |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 20 | 0.03 ms | 0.83 ms | 10.61 ms | 5.02 ms | 16.42 ms | 16.73 ms |
| 500 | 0.03 ms | 0.82 ms | 10.45 ms | 4.69 ms | 15.98 ms | 16.96 ms |
| 2,000 | 0.04 ms | 0.88 ms | 10.50 ms | 4.63 ms | 15.95 ms | 17.16 ms |

Root-scope windowed `ForEach` selection, measured separately without GPU work:

| Rows | Cold filter rescan p50 | Warm after unrelated update p50 |
| ---: | ---: | ---: |
| 20 | 0.13 ms | 0.10 ms |
| 500 | 0.87 ms | 0.11 ms |
| 2,000 | 3.14 ms | 0.11 ms |

The synthetic `amec measure` click on the stateful animated `Move panel`
control completed dispatch plus tree rebuild in 1.21 ms at 760×420. A catalog
`Refresh` click took 0.34 ms at 980×680. These are CPU-side headless numbers;
they exclude native event conversion, event-loop wait, GPU execution, and
presentation, so they cannot explain or rule out a delay perceived in a live
window. Use `amec preview FILE.ame --metrics` or `AME_UI_DIAGNOSTICS=1` on the
native window to inspect that end-to-end path.


All 10 runs reported 8 layout overflows. This sample is useful for exercising
the framework's analyzer, but it is not a native-window latency reproduction;
the running app's input-to-frame metric is still needed to attribute a
one-second delay to event scheduling, app callbacks, rendering, or presentation.
`--output summary` now includes `overflow_details` with the affected element,
parent, measured bounds, and overflow amount, so these layout findings can be
triaged without opening the window.

Repeated visible navigation clicks in one headless run, same viewport and
development binary, alternating `再生中` and `ライブラリ` for 10 clicks:

| Measurement | p50 | p95 / max |
| --- | ---: | ---: |
| Click dispatch + tree rebuild | 4.24 ms | 4.36 ms |

The 8 ms per-click budget passed. Initial build/layout/record was 242.42 ms and
the analyzer again reported 8 overflows. This run also exposed and fixed a
headless target-selection bug: duplicate labels in inactive responsive
branches could be selected before the visible navigation item. The result is
still CPU-side synthetic input and cannot account for native event-loop or
presentation delay.

The frame total is near a 16.67 ms 60 Hz budget in the development profile.
Before using it as a regression threshold, repeat on a release build, collect
more samples, and record additional machines and viewport conditions.

## macOS Apple M4, 2026-10-30 — optimized release profile

Command: `cargo run --release --example bench_catalog -- 30`

This uses the same workspace catalog, 600×440 and 980×680 viewports, and
20/500/2,000 row counts as the development run above. It collects 30 measured
frames per size after 10 warmups. Values are p50/p95 in milliseconds:

| Catalog rows | Tree build | Layout + scene | GPU completion | Total |
| ---: | ---: | ---: | ---: | ---: |
| 20 | 0.12 / 0.13 | 0.82 / 0.88 | 1.87 / 2.30 | 2.81 / 3.40 |
| 500 | 0.12 / 0.12 | 0.81 / 0.85 | 0.98 / 1.37 | 1.93 / 2.40 |
| 2,000 | 0.12 / 0.13 | 0.81 / 0.88 | 0.98 / 1.83 | 1.92 / 2.55 |

Root-scope windowed `ForEach` selection in the same release profile:

| Rows | Cold filter rescan p50/p95 | Warm after unrelated update p50/p95 |
| ---: | ---: | ---: |
| 20 | 0.02 / 0.02 ms | 0.02 / 0.02 ms |
| 500 | 0.08 / 0.08 ms | 0.02 / 0.02 ms |
| 2,000 | 0.28 / 0.29 ms | 0.02 / 0.02 ms |

The offscreen release frame stays below 3.5 ms p95 on this host. This measures
tree construction, layout/scene recording, and completed GPU work for the
catalog benchmark; it still does not measure native event-loop scheduling,
input dispatch, physical scanout, or the user-reported one-second navigation
delay. Those require `amec preview --metrics` or `AME_UI_DIAGNOSTICS=1` on the
affected native app.

### Adapter-identified rerun

Command: `cargo run --release --example bench_catalog -- 10`. The benchmark now
prints the selected adapter before recording timings; this run used
`Apple M4 (Metal, IntegratedGpu)`. It waited for GPU completion on every sample.
Values are p50/p95 in milliseconds:

| Catalog rows | Tree build | Layout + scene | GPU completion | Total |
| ---: | ---: | ---: | ---: | ---: |
| 20 | 0.12 / 0.14 | 0.82 / 0.96 | 1.94 / 2.24 | 2.88 / 3.35 |
| 500 | 0.12 / 0.12 | 0.82 / 0.87 | 1.59 / 2.03 | 2.41 / 2.97 |
| 2,000 | 0.12 / 0.13 | 0.81 / 0.90 | 1.43 / 1.86 | 2.23 / 2.82 |

This confirms the offscreen path uses Metal and finishes the measured GPU work
within a few milliseconds for this catalog. It still cannot account for the
native window's release-to-redraw scheduling or physical presentation delay.

## macOS Apple M4, 2026-10-31 — current worktree and variable-height rerun

Command: `cargo run --release --example bench_catalog -- 10`. The benchmark
reported `Apple M4 (Metal, IntegratedGpu)`, used 10 warmup frames, and recorded
10 samples per viewport and catalog size. This rerun includes the current
VirtualList metric-reuse changes. The catalog workload uses the existing
catalog layout; a separate variable-row-height workload now directly exercises
the cache. Values are p50/p95 in milliseconds:

| Catalog rows | Tree build | Layout + scene | GPU completion | Total |
| ---: | ---: | ---: | ---: | ---: |
| 20 | 0.12 / 0.14 | 0.83 / 0.93 | 2.03 / 2.31 | 3.02 / 3.39 |
| 500 | 0.12 / 0.12 | 0.83 / 0.84 | 1.58 / 2.01 | 2.46 / 2.97 |
| 2,000 | 0.12 / 0.13 | 0.82 / 0.85 | 1.45 / 1.68 | 2.44 / 2.62 |

The new variable-height case builds one VirtualList with varying row heights,
draws it 10 times to warm caches, then measures 10 unchanged-height frames at
980×680. It measures CPU layout and scene recording only, without GPU submit:

| Rows | Cached layout + scene p50/p95 |
| ---: | ---: |
| 20 | 0.002 / 0.002 ms |
| 500 | 0.014 / 0.014 ms |
| 2,000 | 0.052 / 0.052 ms |
| 10,000 | 0.261 / 0.278 ms |

The root-scope windowed `ForEach` selection in the same run measured cold
filter-rescan p50/p95 at 0.023/0.023 ms (20 rows), 0.085/0.086 ms (500), and
0.275/0.280 ms (2,000). Warm selection after an unrelated update was
0.020/0.024 ms (20), 0.020/0.021 ms (500), and 0.021/0.026 ms (2,000). The
variable-height result describes a warm repeated frame, not a before/after
comparison or a full native interaction. All these measurements exclude native
event scheduling and presentation. Ten measured samples are a smoke baseline;
collect more samples before treating the p95 values as stable thresholds.

### 30-sample release rerun

Command: `cargo run --release --example bench_catalog -- 30`. This used the
same Apple M4 Metal adapter, 10 warmups, alternating 600×440 and 980×680
viewports, and 30 measured frames for each catalog size. Values are p50/p95 in
milliseconds:

| Catalog rows | Binding update | Tree build | Layout + scene | GPU completion | Total |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 20 | 0.01 / 0.01 | 0.13 / 0.14 | 0.82 / 0.86 | 1.79 / 2.36 | 2.62 / 3.32 |
| 500 | 0.01 / 0.01 | 0.13 / 0.14 | 0.81 / 0.87 | 0.97 / 1.37 | 1.90 / 2.38 |
| 2,000 | 0.01 / 0.01 | 0.13 / 0.13 | 0.82 / 0.85 | 0.99 / 1.37 | 1.95 / 2.37 |

The unchanged-height variable `VirtualList` path measured p50/p95 of
0.002/0.002 ms (20 rows), 0.014/0.014 ms (500), 0.051/0.052 ms (2,000), and
0.270/0.285 ms (10,000). The root-scope windowed `ForEach` cold filter scans
measured 0.024/0.024 ms, 0.087/0.088 ms, and 0.281/0.287 ms at 20, 500, and
2,000 rows. Warm scans after unrelated updates measured 0.020/0.021 ms,
0.021/0.022 ms, and 0.021/0.027 ms respectively.

This run gives a more useful release-profile sample than the earlier 10-frame
smoke run, but remains an offscreen benchmark. It does not include native event
dispatch, window scheduling, display presentation, or the reported one-second
navigation delay; those require metrics from the affected native application.
The CLI's `--output summary` reports click-dispatch sample count, p50, p95, and
maximum under `timing.click_dispatch_ms`, so repeated clicks can be compared
without manually aggregating the raw `clicks` array.

### Borrowed text-measurement cache lookup rerun

After changing the renderer's measurement cache to look up borrowed `&str`
values, `cargo run --release --example bench_catalog -- 30` reported p50/p95
total frame times of 2.72/3.30 ms (20 rows), 1.88/2.14 ms (500 rows), and
1.84/2.10 ms (2,000 rows) on the same Apple M4 Metal adapter. Layout plus
scene recording remained 0.81–0.82 ms p50. This catalog benchmark does not
isolate text-cache hit allocations, so it supports a no-obvious-regression
check only; it does not quantify the allocation reduction or prove a user-visible
speedup.

### Repeated headless click dispatch

Command: `amec measure examples/workspace_catalog.ame --viewport 980x680`
with ten alternating `All items`, `Development`, and `Design` clicks, using
the development CLI build on the same Apple M4. The measured synchronous click
dispatch plus state update and view-tree rebuild was 0.313 ms p50 and 0.351 ms
maximum across 10 clicks. Initial compile took 8.51 ms and initial build,
layout, and scene recording took 181.66 ms. The repeated click callbacks are
fast for this example and workload; the initial build cost is reported
separately. Neither number includes native event-loop waiting, post-click GPU
presentation, or physical display scanout. A perceived delay in a native
window must be diagnosed with on-window input-to-frame metrics, which separately
report release-to-redraw wait, callback/dispatch, rendering, and presentation
overhead.

### Current worktree smoke rerun, release profile

Command: `cargo run --release --example bench_catalog -- 10`, Apple M4 Metal.
With ten measured frames, total p50/p95 was 3.05/3.21 ms (20 rows),
2.28/2.78 ms (500 rows), and 1.94/2.45 ms (2,000 rows). The variable-height
VirtualList cached-layout path measured 0.002 ms at 20 rows, 0.014 ms at 500,
0.055 ms at 2,000, and 0.287 ms at 10,000. Warm windowed `ForEach` selection
was 0.020–0.021 ms p50. This offscreen smoke run cannot explain or rule out a
one-second delay in a native window; use the per-click `AME_UI_DIAGNOSTICS=1`
breakdown on that window to identify dispatch, redraw waiting, and presentation
costs separately.

### Current worktree release rerun, 2026-10-31

Command: `cargo run --release --example bench_catalog -- 10`. The benchmark
reported `Apple M4 (Metal, IntegratedGpu)`, used 10 warmups, and collected 10
samples per catalog size and viewport. Values are p50/p95 in milliseconds:

| Catalog rows | Binding update | Tree build | Layout + scene | GPU completion | Total |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 20 | 0.01 / 0.01 | 0.13 / 0.13 | 0.81 / 0.85 | 1.98 / 2.20 | 2.93 / 3.17 |
| 500 | 0.01 / 0.01 | 0.13 / 0.13 | 0.82 / 0.86 | 1.42 / 1.63 | 2.31 / 2.59 |
| 2,000 | 0.01 / 0.01 | 0.13 / 0.15 | 0.81 / 0.92 | 1.21 / 1.49 | 2.16 / 2.57 |

The same run measured an unchanged-height, warmed variable-height `VirtualList`
at 980×680 without GPU submission:

| Rows | Cached layout + scene p50/p95 |
| ---: | ---: |
| 20 | 0.002 / 0.002 ms |
| 500 | 0.015 / 0.015 ms |
| 2,000 | 0.057 / 0.060 ms |
| 10,000 | 0.301 / 0.311 ms |

Root-scope windowed `ForEach` selection measured cold filter-rescan p50/p95 of
0.023/0.023 ms (20 rows), 0.084/0.085 ms (500), and 0.275/0.279 ms (2,000).
Warm selection after an unrelated update was 0.020 ms at all three sizes.
This is a short smoke sample, and its measurements are offscreen; they confirm
that the measured workload uses Metal and that these CPU/GPU phases complete
quickly on this host. They do not include native input delivery, event-loop
redraw waiting, or display presentation, so they cannot attribute the reported
one-second delay. That still requires per-click metrics from the affected
native window.

## Enforced stable-hardware performance baseline

`tests/perf_baselines.rs` is the CI-enforced counterpart to the observation
tables above. It drives the real `examples/workspace_catalog.ame` screen at
500 and 2,000 rows through the headless Vello engine and records p50
nanoseconds per phase: `tree_build`, `layout`, `scene`, `submit`, and `frame`.
Budgets live in `tests/fixtures/perf_baselines.json` with a 15% tolerance ratio
(`baseline * 1.15`); regressions outside that noise band fail the test with
the measured/baseline ratio and allowed threshold.

The gate runs in `.github/workflows/perf-baseline.yml` on the pinned
self-hosted runner label set `[self-hosted, linux, x64, ameui-perf]`. That
runner must be dedicated (no concurrent jobs), on the same CPU/GPU/kernel as
the committed baseline, and use the same Rust toolchain. It also needs
`pkg-config`, `libfontconfig1-dev`, the Linux window-system headers, and
Mesa/Vulkan drivers installed (the same packages the `verify` and `coverage`
jobs install via apt) so the headless Vello backend can run. This is the only
self-hosted job in the repository; macOS, iOS, and Windows checks stay on
GitHub-hosted runners. Run manually on it:

```sh
cargo test --locked --release --test perf_baselines -- --ignored --nocapture
```

Re-record the budgets only on the pinned runner after an intentional change,
review the JSON diff, and commit it with the change:

```sh
AMEUI_UPDATE_PERF_BASELINES=1 cargo test --locked --release --test perf_baselines -- --ignored --nocapture
```

The workflow uploads `perf-report.txt` with every phase ratio. GitHub-hosted
runners are intentionally not used for this gate because their shared hardware
cannot provide a stable baseline.

## Pinned performance policy foundations (not measurements)

Everything above is an observation from an actual benchmark run. The foundations
below, added in this session (the REQ-563–576 "roadmap-discovered foundations"
slice plus the earlier cache/perf policy modules), are **different in kind**:
each is a pure, `std`-only **policy or decision model, pinned by deterministic
unit tests**. They compute, validate, or aggregate numbers a host supplies; they
never observe the GPU, the display, the allocator, or the event loop. Their
correctness is established by pins, not by measured speed. Do not treat any
value derived from them as a baseline or regression threshold.

**Explicitly out of scope — what these are NOT:** none of the modules below
performs a **real GPU timestamp query**, a **real partial GPU submission**, a
**real fuzzer run**, or a **real hardware measurement**, and none is wired to a
renderer, window, shader, or CI job here. They provide the rule and a stable
identity/accounting model; the host must supply genuine inputs for the numbers
to describe reality.

- **GpuProfile / GpuBudgetGuard (REQ-568, `src/render/gpu_profile.rs`).** `GpuPass`
  holds a pass label plus raw begin/end query ticks (`u64` nanoseconds,
  saturating so a wrapped/reset counter never yields negative time).
  `GpuProfile` aggregates passes into total/worst/mean time and carries an
  explicit `timing_source` provenance label. `GpuBudgetGuard::check` compares a
  profile against a `GpuBudget` (frame-total and per-pass limits) and returns
  *every* `GpuViolation` in a stable order. Pinned by 5 unit tests.
  **Honest scope:** no wgpu timestamp-query pool is created, no query is written
  or read back, and no renderer pass is instrumented. The runtime
  `FrameMetrics::gpu_submit_ms` stays a CPU-wall submission proxy; these numbers
  are real GPU timestamps only when a host feeds genuine query ticks and sets
  an honest source (`gpu_timestamp_query` vs `host_supplied_pass_duration`). No
  HUD/DSL/CLI wiring is included.

- **OffscreenCache (REQ-386, `src/render/offscreen_cache.rs`), ShapingCache (REQ-019,
  `src/render/shaping_cache.rs`), MemoryBudget (REQ-507, `src/infra/memory_budget.rs`) LRU
  policies.** These pin bounded LRU eviction and accounting: stable content
  fingerprints/keys, frame- or clock-based recency, byte- and/or entry-capped
  eviction of the least-recently-used resident, prefix invalidation, and
  hit/miss/eviction/invalidation counters. Pinned by deterministic unit tests
  (9 / 4 / 8 pins respectively in the request history; the memory-budget pins
  span `memory_budget.rs` and `render_memory.rs`).
  **Honest scope:** `TextureId` is an opaque, caller-owned handle — there is no
  wgpu/Vello texture allocation, no render-to-texture, no `static {}` bake pass,
  no retained-subtree re-baking, no shaping/font engine, and no widget/layout
  dependency. These modules pin the cache *policy* only.

- **DirtyRegion partial-submission gate (REQ-565, `src/render/dirty_region.rs`).**
  `DirtyRect` is a sanitized logical-pixel rectangle; `track_dirty(old, new)`
  emits the pixels an element left plus those it now covers (an unchanged
  element contributes nothing); `union_dirty` coalesces a frame's contributions
  into a minimal, non-overlapping set; `should_repaint` is the frame-level
  "no pixel changed → skip presentation" gate and `DirtyRegion::affects` is the
  tile-level gate. Hostile geometry (NaN, negative extents) is sanitized to a
  no-op rather than panicking. Pinned by 6 unit tests.
  **Honest scope:** this is the geometry/policy slice, not a paint pass — no
  scissor rects, partial texture updates, previous-frame retention, or actual
  GPU capture. Mapping the rectangles onto a real partial submission is the
  renderer host's job.

- **PerfRecord / PerfReport (REQ-551, `src/infra/snapshot_policy.rs`).** `PerfRecord`
  carries a caller-supplied `frame_ms` plus cache hit/miss counters, sanitizes
  negative/non-finite timings to `0.0`, and reports a `BudgetStatus`
  (`NoBudget` / `Within` / `Exceeded`) against an optional frame budget.
  `PerfReport` aggregates a labeled set of records (worst/mean frame time,
  timings, hit rate, exceeded-budget count) and serializes for `amec measure`.
  Pinned by 5 unit tests (shared with the scene-digest pins; see
  [VisualRegression digest + diff](quality-gate.md#visualregression--digest--diff-req-575--req-551)).
  **Honest scope:** the module starts no timer and measures no real frame; it
  validates budgets and *carries* caller-supplied timing for tools/consumers.

## Measured `wasm32-unknown-unknown` release sizes (#590)

Measured on Rust 1.100.1 with `--release --locked --target wasm32-unknown-unknown` (after PR #596):

| Preset | Flags | Raw `.wasm` (bytes) | Raw (MiB) | gzip (bytes) | gzip (MiB) |
| --- | --- | ---: | ---: | ---: | ---: |
| `minimal` | `--no-default-features --features minimal` | `13,648,897` | 13.02 | `5,379,700` | 5.13 |
| `desktop` | `--no-default-features --features desktop` | `16,143,902` | 15.40 | `6,212,956` | 5.93 |
| `studio` | `--no-default-features --features studio` | `16,121,544` | 15.37 | `6,211,495` | 5.92 |

- **Delta (`minimal` vs `studio`)**: `-2,472,647` bytes (**-15.3%** raw) / `-831,795` bytes (**-13.4%** gzip).
- Both `minimal` (`aot-runtime`) and `studio` compile cleanly on `wasm32-unknown-unknown` with zero errors.
- `desktop` and `studio` are nearly identical on `wasm32` because `notify` (`watch`) and `ameui-motion/morph-fx` (`motion-fx`) add negligible wasm code; `compiler` (`toml_edit`) and `svg` (`resvg`) account for the ~2.4 MiB delta.
- Native release binary size measurements and remaining module-level `#[cfg(feature = ...)]` gating remain tracked in #590.

## Criterion microbenchmark suite (#3290)

`benches/` is the deterministic regression suite for frame-budget hot paths.
It uses `criterion` with plotting disabled and runs without a GPU or window
system:

| Bench target | Hot path |
| --- | --- |
| `benches/parser.rs` | `.ame` compile for small/medium/large single-file apps and a multi-file import |
| `benches/layout.rs` | Taffy flat 1,000-node list, deeply nested flex/grid tree, incremental relayout after one dirty node |
| `benches/retained_tree.rs` | `RetainedTree::reconcile` on a 10,000-node tree with 1% / 10% / 100% churn |
| `benches/paint_scene.rs` | CPU `vello::Scene` construction for a mixed text/button tree plus dirty-region union |
| `benches/text_shaping.rs` | Parley text shaping: repeated cache-hit draws vs cold-cache unique text |

Run everything locally:

```sh
cargo bench --no-run
cargo bench
```

### Hotspot investigation (#3309)

`retained_tree/reconcile_*` previously serialized every `ViewNode` kind,
modifier bag, and accessibility block with `serde_json::to_vec` to build a
per-node fingerprint on every reconcile pass. That dominated the pass and made
1% churn slower than 100% churn. `RetainedNode` now stores the last reconciled
`ViewKind`/modifiers/accessibility and compares them directly, cloning only on
an actual change. On the 16-core Linux builder this reduced a 10,000-node
reconcile from 5.47/5.44/6.26 ms (1%/10%/100%) to 1.95/2.01/2.61 ms, and 1%
churn is once again cheaper than replacing the whole tree.

`text_shaping/cold_cache_unique_text` measures 120 unique paragraphs per
iteration (about 0.085 ms per paragraph, 10.2 ms total on the same builder)
versus 0.022 ms for a warm repeated draw. The cost is Parley shaping and line breaking for every
cache miss — the keys are content-addressed (`text + width + font size + wrap`),
so unique strings cannot hit the cache. The renderer keeps at most 1,024 shaped
text buffers and an 8 MiB text-measurement LRU; virtualized lists that recycle a
window of stable string keys stay warm, while per-frame unique strings (clocks,
counters, streaming logs) re-shape each frame. Treat the cold number as the
budget for "N new paragraphs visible in one frame": keep the number of unique
strings changing per frame small (batch/incremental shaping), prefer stable
strings when only layout changes, and cap dynamic text rows below the frame
budget. An incremental per-cluster shaping cache or glyph-atlas reuse across
unique strings is a follow-up optimization, not part of this measurement.

`.github/workflows/perf-baseline.yml` runs the suite on the pinned
`[self-hosted, linux, x64, ameui-perf]` runner and checks each measurement
against `benches/baselines.json` with the configured tolerance through
`scripts/bench_regression.py`. It uploads the consolidated `bench-report.json`
and the criterion estimates as artifacts. After an intentional performance
change, re-record the budgets on the same runner and commit the diff:

```sh
cargo bench -- --save-baseline current
python3 scripts/bench_regression.py --update \
  --criterion-dir target/criterion --baseline benches/baselines.json
```

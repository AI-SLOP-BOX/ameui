//! Live emulator / display-server E2E probe for AmeUI.
//!
//! Runs the real `ame_ui::app::run` event loop, `wgpu` + `vello` GPU renderer,
//! and `.ame` runtime against a live X11 (`Xvfb`) or Wayland (`Weston`) server.
//! When `AMEUI_E2E_XDOTOOL=1` is set on X11, injects real X11 pointer + key
//! events via `xdotool` and verifies `App::on_event` receives them.

use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};
use std::time::{Duration, Instant};

use ame_ui::View;
use ame_ui::app::{App, FrameMetrics, Viewport, WindowConfig};
use ame_ui::event::AmeEvent;
use ame_ui::lang::{AmeRuntime, compile};
use ame_ui::view::ViewTree;

const PROBE_AME: &str = r#"
app E2eProbe {
    window { title: "ameui-e2e-probe" size: 480, 320 min_size: 320, 240 }
    bind clicks: Int = 0;
    bind query: String = "";

    action hit {
        clicks = clicks + 1;
    }

    view {
        VStack(spacing: 12) {
            Text("E2E Probe")
            Button("ProbeClick", action: hit)
            TextField(bind: query, "Type here")
        }
        .padding(16)
    }
}
"#;

struct ProbeState {
    gpu_ready: AtomicBool,
    frames: AtomicUsize,
    events: AtomicUsize,
    done: AtomicBool,
}

struct E2eProbeApp {
    runtime: AmeRuntime,
    probe: Arc<ProbeState>,
    require_input: bool,
}

impl App for E2eProbeApp {
    fn window_config(&self) -> WindowConfig {
        WindowConfig {
            title: "ameui-e2e-probe".to_owned(),
            width: 480.0,
            height: 320.0,
            ..WindowConfig::default()
        }
    }

    fn tick_interval(&self) -> Option<Duration> {
        Some(Duration::from_millis(50))
    }

    fn on_gpu_ready(
        &mut self,
        _device: Arc<vello::wgpu::Device>,
        _queue: Arc<vello::wgpu::Queue>,
    ) {
        self.probe.gpu_ready.store(true, Ordering::SeqCst);
    }

    fn set_layout_viewport(&mut self, viewport: Viewport) {
        <AmeRuntime as App>::set_layout_viewport(&mut self.runtime, viewport);
    }

    fn view(&mut self) -> View {
        <AmeRuntime as App>::view(&mut self.runtime)
    }

    fn try_shared_view_tree(&mut self) -> Result<Option<ViewTree>, String> {
        <AmeRuntime as App>::try_shared_view_tree(&mut self.runtime)
    }

    fn try_shared_view_tree_arc(&mut self) -> Result<Option<Arc<ViewTree>>, String> {
        <AmeRuntime as App>::try_shared_view_tree_arc(&mut self.runtime)
    }

    fn on_frame_metrics(&mut self, metrics: FrameMetrics) {
        assert!(
            metrics.frame_interval_ms.is_finite() && metrics.frame_interval_ms >= 0.0,
            "non-finite frame_interval_ms: {}",
            metrics.frame_interval_ms
        );
        let count = self.probe.frames.fetch_add(1, Ordering::SeqCst) + 1;
        if !self.require_input && count >= 1 {
            self.probe.done.store(true, Ordering::SeqCst);
        }
    }

    fn on_event(&mut self, event: &AmeEvent) {
        <AmeRuntime as App>::on_event(&mut self.runtime, event);
        match event {
            AmeEvent::PointerDown { .. }
            | AmeEvent::PointerUp { .. }
            | AmeEvent::Key { .. }
            | AmeEvent::TextInput { .. } => {
                let evs = self.probe.events.fetch_add(1, Ordering::SeqCst) + 1;
                if self.require_input && evs >= 1 && self.probe.frames.load(Ordering::SeqCst) >= 1 {
                    self.probe.done.store(true, Ordering::SeqCst);
                }
            }
            _ => {}
        }
    }

    fn exit_requested(&self) -> bool {
        self.probe.done.load(Ordering::SeqCst)
    }
}

fn spawn_xdotool_driver(probe: Arc<ProbeState>) {
    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(15);
        while Instant::now() < deadline {
            if probe.gpu_ready.load(Ordering::SeqCst) && probe.frames.load(Ordering::SeqCst) >= 1 {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }

        let wid = std::process::Command::new("xdotool")
            .args(["search", "--name", "ameui-e2e-probe"])
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .and_then(|s| s.lines().next().map(str::trim).map(str::to_owned));

        if let Some(wid) = wid.filter(|w| !w.is_empty()) {
            let _ = std::process::Command::new("xdotool")
                .args(["windowactivate", "--sync", &wid])
                .status();
            let _ = std::process::Command::new("xdotool")
                .args(["mousemove", "--window", &wid, "80", "70"])
                .status();
            let _ = std::process::Command::new("xdotool")
                .args(["click", "1"])
                .status();
            let _ = std::process::Command::new("xdotool")
                .args(["key", "a"])
                .status();
        }

        std::thread::sleep(Duration::from_secs(3));
        probe.done.store(true, Ordering::SeqCst);
    });
}

fn main() {
    let runtime = compile("e2e_probe.ame", PROBE_AME).expect("failed to compile probe .ame");
    let require_input = std::env::var_os("AMEUI_E2E_XDOTOOL").is_some();
    let probe = Arc::new(ProbeState {
        gpu_ready: AtomicBool::new(false),
        frames: AtomicUsize::new(0),
        events: AtomicUsize::new(0),
        done: AtomicBool::new(false),
    });

    if require_input {
        spawn_xdotool_driver(Arc::clone(&probe));
    }

    let app = E2eProbeApp {
        runtime,
        probe: Arc::clone(&probe),
        require_input,
    };

    ame_ui::app::run(app).expect("ame_ui::app::run failed");

    let gpu_ready = probe.gpu_ready.load(Ordering::SeqCst);
    let frames = probe.frames.load(Ordering::SeqCst);
    let events = probe.events.load(Ordering::SeqCst);
    println!(
        "E2E_PROBE_OK gpu_ready={gpu_ready} frames={frames} events={events}"
    );
    assert!(gpu_ready, "wgpu/vello GPU did not initialize on live surface");
    assert!(frames >= 1, "no GPU frames were rendered on live surface");
    if require_input {
        assert!(
            events >= 1,
            "xdotool input events were not delivered to App::on_event"
        );
    }
}

//! REQ-708: headless wgpu GPU adapter and Vello render probe for `amec measure --gpu`.

/// Result of probing a headless `wgpu` adapter and offscreen Vello pipeline.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct GpuProbeReport {
    pub adapter_available: bool,
    pub vello_render_ok: bool,
    pub adapter_name: Option<String>,
    pub backend: Option<String>,
    pub device_type: Option<String>,
    pub error: Option<String>,
}

/// Probes the host's headless `wgpu` GPU adapter and, when available, renders a
/// 16x16 offscreen Vello scene to verify the GPU compute pipeline end-to-end.
pub fn probe_headless_wgpu() -> GpuProbeReport {
    let instance =
        vello::wgpu::Instance::new(vello::wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(
        &vello::wgpu::RequestAdapterOptions {
            power_preference: vello::wgpu::PowerPreference::HighPerformance,
            ..Default::default()
        },
    ));
    let Ok(adapter) = adapter else {
        return GpuProbeReport {
            adapter_available: false,
            vello_render_ok: false,
            adapter_name: None,
            backend: None,
            device_type: None,
            error: Some("no compatible headless wgpu adapter found".to_owned()),
        };
    };
    let info = adapter.get_info();
    let adapter_name = Some(info.name.clone());
    let backend = Some(format!("{:?}", info.backend));
    let device_type = Some(format!("{:?}", info.device_type));

    let device_res =
        pollster::block_on(adapter.request_device(&vello::wgpu::DeviceDescriptor::default()));
    let Ok((device, queue)) = device_res else {
        return GpuProbeReport {
            adapter_available: true,
            vello_render_ok: false,
            adapter_name,
            backend,
            device_type,
            error: Some("request_device failed".to_owned()),
        };
    };

    let renderer = vello::Renderer::new(
        &device,
        vello::RendererOptions {
            use_cpu: false,
            antialiasing_support: vello::AaSupport::area_only(),
            num_init_threads: std::num::NonZeroUsize::new(1),
            pipeline_cache: None,
        },
    );
    let Ok(mut renderer) = renderer else {
        return GpuProbeReport {
            adapter_available: true,
            vello_render_ok: false,
            adapter_name,
            backend,
            device_type,
            error: Some("failed to create vello::Renderer".to_owned()),
        };
    };

    let texture = device.create_texture(&vello::wgpu::TextureDescriptor {
        label: Some("amec_gpu_probe"),
        size: vello::wgpu::Extent3d {
            width: 16,
            height: 16,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: vello::wgpu::TextureDimension::D2,
        format: vello::wgpu::TextureFormat::Rgba8Unorm,
        usage: vello::wgpu::TextureUsages::STORAGE_BINDING
            | vello::wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&vello::wgpu::TextureViewDescriptor::default());
    let mut scene = vello::Scene::new();
    scene.fill(
        vello::peniko::Fill::NonZero,
        vello::kurbo::Affine::IDENTITY,
        vello::peniko::Color::from_rgb8(64, 160, 255),
        None,
        &vello::kurbo::Rect::new(0.0, 0.0, 16.0, 16.0),
    );
    let render_res = renderer.render_to_texture(
        &device,
        &queue,
        &scene,
        &view,
        &vello::RenderParams {
            base_color: vello::peniko::Color::BLACK,
            width: 16,
            height: 16,
            antialiasing_method: vello::AaConfig::Area,
        },
    );
    GpuProbeReport {
        adapter_available: true,
        vello_render_ok: render_res.is_ok(),
        adapter_name,
        backend,
        device_type,
        error: render_res.err().map(|e| format!("{e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_wgpu_probe_returns_structured_report_without_panicking() {
        let report = probe_headless_wgpu();
        if report.adapter_available {
            assert!(report.adapter_name.is_some());
            assert!(report.backend.is_some());
        } else {
            assert!(!report.vello_render_ok);
            assert!(report.error.is_some());
        }
    }
}

use super::*;

/// Physical decode size for a display box, clamped to the decoder's hard caps.
/// Oversized boxes (large layouts, high-DPI scale factors) shrink the decode
/// instead of returning an error that aborts the frame; the paint transform
/// stretches the decoded pixels back across the full logical box.
fn capped_pixel_size(draw_w: f32, draw_h: f32, scale: f32) -> (u32, u32) {
    let axis = |value: f32| -> u32 {
        let px = f64::from(value) * f64::from(scale);
        if !px.is_finite() || px >= f64::from(u32::MAX) {
            u32::MAX
        } else {
            (px.ceil() as u32).max(1)
        }
    };
    crate::memory_budget::capped_decode_size(
        (axis(draw_w), axis(draw_h)),
        crate::image::MAX_DIMENSION,
        crate::image::MAX_PIXELS,
    )
}

/// Places a decoded `pixel_width x pixel_height` image over the logical
/// `draw_w x draw_h` box at `(x, y)`.
fn raster_transform(
    x: f32,
    y: f32,
    draw_w: f32,
    draw_h: f32,
    pixel_width: u32,
    pixel_height: u32,
) -> Affine {
    Affine::translate((f64::from(x), f64::from(y)))
        * Affine::scale_non_uniform(
            f64::from(draw_w) / f64::from(pixel_width),
            f64::from(draw_h) / f64::from(pixel_height),
        )
}

pub(super) struct ImagePaintArgs<'a> {
    pub(super) scene: &'a mut Scene,
    pub(super) node: &'a ViewNode,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) bounds: &'a crate::layout::LayoutBox,
    pub(super) assets: &'a AssetStore,
    pub(super) state_context: &'a StateContext,
    pub(super) theme: &'a Theme,
}

impl WidgetRenderer {
    pub(super) fn paint_image_or_svg(&mut self, args: ImagePaintArgs<'_>) -> Result<(), String> {
        let ImagePaintArgs {
            scene,
            node,
            x,
            y,
            bounds,
            assets,
            state_context,
            theme,
        } = args;
        match &node.kind {
            ViewKind::Svg {
                source,
                width,
                height,
                fit,
                primary,
                secondary,
            } => {
                if bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
                    return Ok(());
                }
                let scale = if self.scale_factor.is_finite() && self.scale_factor > 0.0 {
                    self.scale_factor
                } else {
                    1.0
                };
                let clipped =
                    bounds.size.width < *width as f32 || bounds.size.height < *height as f32;
                let draw_w = (*width as f32).min(bounds.size.width).max(1.0);
                let draw_h = (*height as f32).min(bounds.size.height).max(1.0);
                // REQ-458 & REQ-710: bind duotone tokens, draw simple icons
                // directly as Vello vector paths, and fall back to device-scale
                // rasterization for filters/masks/gradients/text.
                // Retint built-in icons (default `#d7dadd`) to the active theme's
                // secondary text color so they stay legible in light mode.
                let themed_source;
                let svg_source = if primary.is_none() && source.contains("stroke='#d7dadd'") {
                    let ink = theme.secondary_text.to_rgba8();
                    themed_source = source.replace(
                        "stroke='#d7dadd'",
                        &format!("stroke='#{:02x}{:02x}{:02x}'", ink.r, ink.g, ink.b),
                    );
                    themed_source.as_str()
                } else {
                    source.as_str()
                };
                let rendered = self.svg_rasterizer.render_vector_or_raster(
                    svg_source,
                    draw_w,
                    draw_h,
                    scale,
                    *fit,
                    primary.as_deref(),
                    secondary.as_deref(),
                )?;
                let paint_svg = |scene: &mut Scene| match rendered {
                    crate::svg::SvgVectorOrRaster::Vector(vscene) => {
                        scene.append(
                            &vscene,
                            Some(Affine::translate((f64::from(x), f64::from(y)))),
                        );
                    }
                    crate::svg::SvgVectorOrRaster::Raster(image) => {
                        let transform = raster_transform(
                            x,
                            y,
                            draw_w,
                            draw_h,
                            image.width,
                            image.height,
                        );
                        scene.draw_image(
                            &ImageBrush::new(image)
                                .with_quality(vello::peniko::ImageQuality::Medium),
                            transform,
                        );
                    }
                };
                if clipped {
                    let clip_rect = vello::kurbo::Rect::new(
                        f64::from(x),
                        f64::from(y),
                        f64::from(x + bounds.size.width),
                        f64::from(y + bounds.size.height),
                    );
                    scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                    paint_svg(scene);
                    scene.pop_layer();
                } else {
                    paint_svg(scene);
                }
            }
            ViewKind::Image {
                source,
                width,
                height,
                fit,
                corner_radius,
                tint,
            } => {
                if bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
                    return Ok(());
                }
                let scale = if self.scale_factor.is_finite() && self.scale_factor > 0.0 {
                    self.scale_factor
                } else {
                    1.0
                };
                let requested_w = if *width == 0 {
                    bounds.size.width
                } else {
                    *width as f32
                };
                let requested_h = if *height == 0 {
                    bounds.size.height
                } else {
                    *height as f32
                };
                let clipped = bounds.size.width < requested_w || bounds.size.height < requested_h;
                let draw_w = requested_w.min(bounds.size.width).max(1.0);
                let draw_h = requested_h.min(bounds.size.height).max(1.0);
                let (pixel_width, pixel_height) = capped_pixel_size(draw_w, draw_h, scale);
                let animated = self.image_decoder.decode_animated_frame(
                    source,
                    pixel_width,
                    pixel_height,
                    *fit,
                )?;
                let image = if let Some(image) = animated {
                    self.active_animated_images = true;
                    image
                } else {
                    self.image_decoder
                        .decode(source, pixel_width, pixel_height, *fit)?
                };
                let image = match tint.as_deref().and_then(parse_image_tint) {
                    Some(color) => tinted_image(&image, color),
                    None => image,
                };
                let transform = raster_transform(x, y, draw_w, draw_h, pixel_width, pixel_height);
                let radius = corner_radius.unwrap_or(0.0).max(0.0);
                if clipped || radius > 0.0 {
                    let rect = vello::kurbo::Rect::new(
                        f64::from(x),
                        f64::from(y),
                        f64::from(x + bounds.size.width),
                        f64::from(y + bounds.size.height),
                    );
                    if radius > 0.0 {
                        let max_radius = (bounds.size.width.min(bounds.size.height) * 0.5) as f64;
                        let shape = rect.to_rounded_rect(f64::from(radius).min(max_radius));
                        scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &shape);
                    } else {
                        scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &rect);
                    }
                    scene.draw_image(
                        &ImageBrush::new(image).with_quality(vello::peniko::ImageQuality::Medium),
                        transform,
                    );
                    scene.pop_layer();
                } else {
                    scene.draw_image(
                        &ImageBrush::new(image).with_quality(vello::peniko::ImageQuality::Medium),
                        transform,
                    );
                }
            }
            ViewKind::AssetImage {
                asset_id,
                revision,
                width,
                height,
                fit,
            } => {
                if bounds.size.width <= 0.0 || bounds.size.height <= 0.0 {
                    return Ok(());
                }
                let clipped =
                    bounds.size.width < *width as f32 || bounds.size.height < *height as f32;
                let draw_w = (*width as f32).min(bounds.size.width).max(1.0);
                let draw_h = (*height as f32).min(bounds.size.height).max(1.0);
                let key = AssetKey {
                    id: asset_id.clone(),
                    revision: *revision,
                };
                let scale = if self.scale_factor.is_finite() && self.scale_factor > 0.0 {
                    self.scale_factor
                } else {
                    1.0
                };
                match assets.get(&key) {
                    Some(Ok(asset)) => {
                        let (pixel_width, pixel_height) = capped_pixel_size(draw_w, draw_h, scale);
                        let render_key = AssetRenderKey {
                            asset: key,
                            width: pixel_width,
                            height: pixel_height,
                            fit: *fit,
                        };
                        // Animated formats (GIF/APNG/animated WebP) decode
                        // inline and animate; mirror the data-URI Image path.
                        let is_animated_format = matches!(
                            asset.mime,
                            crate::asset::AssetMime::Gif | crate::asset::AssetMime::Webp
                        ) || (asset.mime == crate::asset::AssetMime::Png
                            && is_apng(asset.bytes.as_ref()));
                        if is_animated_format {
                            use base64::Engine as _;
                            let encoded = base64::engine::general_purpose::STANDARD
                                .encode(asset.bytes.as_ref());
                            let uri = format!("data:{};base64,{encoded}", asset.mime.as_str());
                            match self.image_decoder.decode_animated_frame(
                                &uri,
                                pixel_width,
                                pixel_height,
                                *fit,
                            ) {
                                Ok(Some(image)) => {
                                    self.active_animated_images = true;
                                    let transform = raster_transform(
                                        x,
                                        y,
                                        draw_w,
                                        draw_h,
                                        pixel_width,
                                        pixel_height,
                                    );
                                    if clipped {
                                        let clip_rect = vello::kurbo::Rect::new(
                                            f64::from(x),
                                            f64::from(y),
                                            f64::from(x + bounds.size.width),
                                            f64::from(y + bounds.size.height),
                                        );
                                        scene.push_clip_layer(
                                            Fill::NonZero,
                                            Affine::IDENTITY,
                                            &clip_rect,
                                        );
                                        scene.draw_image(
                                            &ImageBrush::new(image)
                                                .with_quality(vello::peniko::ImageQuality::Medium),
                                            transform,
                                        );
                                        scene.pop_layer();
                                    } else {
                                        scene.draw_image(
                                            &ImageBrush::new(image)
                                                .with_quality(vello::peniko::ImageQuality::Medium),
                                            transform,
                                        );
                                    }
                                    return Ok(());
                                }
                                Ok(None) => {
                                    // Static frame — fall through to the
                                    // static decode path below.
                                }
                                Err(_) => {
                                    paint_asset_error(scene, x, y, draw_w, draw_h, theme);
                                    return Ok(());
                                }
                            }
                        }
                        if let Some(image) = self.asset_images.get(&render_key) {
                            self.asset_image_order
                                .retain(|existing| existing != &render_key);
                            self.asset_image_order.push_back(render_key.clone());
                            let transform = raster_transform(
                                x,
                                y,
                                draw_w,
                                draw_h,
                                pixel_width,
                                pixel_height,
                            );
                            if clipped {
                                let clip_rect = vello::kurbo::Rect::new(
                                    f64::from(x),
                                    f64::from(y),
                                    f64::from(x + bounds.size.width),
                                    f64::from(y + bounds.size.height),
                                );
                                scene.push_clip_layer(Fill::NonZero, Affine::IDENTITY, &clip_rect);
                                scene.draw_image(
                                    &ImageBrush::new(image.clone())
                                        .with_quality(vello::peniko::ImageQuality::Medium),
                                    transform,
                                );
                                scene.pop_layer();
                            } else {
                                scene.draw_image(
                                    &ImageBrush::new(image.clone())
                                        .with_quality(vello::peniko::ImageQuality::Medium),
                                    transform,
                                );
                            }
                        } else {
                            if !self.asset_decode_in_flight.contains(&render_key)
                                && !self.asset_decode_failures.contains(&render_key)
                                && self.asset_decode_in_flight.len() < 4
                            {
                                self.asset_decode_in_flight.insert(render_key.clone());
                                let sender = self.asset_decode_sender.clone();
                                let wake = state_context.clone();
                                let asset = asset.clone();
                                let asset_key = render_key.asset.clone();
                                let worker_key = render_key.clone();
                                let token = crate::widgets::DecodeCancellation::default();
                                let job_token = token.clone();
                                let job = Box::new(move || {
                                    if job_token.is_cancelled() {
                                        return;
                                    }
                                    let result = decode_asset_data(
                                        &asset,
                                        worker_key.width,
                                        worker_key.height,
                                        worker_key.fit,
                                    );
                                    if !job_token.is_cancelled()
                                        && sender.send((worker_key, result)).is_ok()
                                    {
                                        wake.asset_ready(asset_key);
                                    }
                                });
                                // REQ-526: keep a handle so scrolled-out
                                // thumbnails can be cancelled before decode.
                                if self
                                    .asset_decode_pool
                                    .submit_with_token(&token, job)
                                    .is_err()
                                {
                                    self.asset_decode_in_flight.remove(&render_key);
                                    self.asset_decode_failures.insert(render_key.clone());
                                } else {
                                    self.asset_decode_tokens.insert(render_key.clone(), token);
                                    if let Some(owner) = self.current_virtual_item.clone() {
                                        self.asset_decode_virtual_owners
                                            .insert(render_key.clone(), owner);
                                    }
                                }
                            }
                            if self.asset_decode_failures.contains(&render_key) {
                                paint_asset_error(scene, x, y, draw_w, draw_h, theme);
                            } else {
                                paint_asset_placeholder(scene, x, y, draw_w, draw_h, theme);
                            }
                        }
                    }
                    Some(Err(_)) => paint_asset_error(scene, x, y, draw_w, draw_h, theme),
                    None => {
                        if self.requested_assets.insert(key.clone()) {
                            self.pending_asset_requests.push(key);
                        }
                        paint_asset_placeholder(scene, x, y, draw_w, draw_h, theme);
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// Whether a PNG payload carries an APNG `acTL` (animation control) chunk.
/// A false positive only steers the animated decode path; the decode
/// returns `Ok(None)` for static PNGs, which falls back to the static
/// path, so a substring scan is acceptable here.
fn is_apng(bytes: &[u8]) -> bool {
    bytes.windows(4).any(|window| window == b"acTL")
}

/// Parse `#RRGGBB` or `#RRGGBBAA` image tint colors.
fn parse_image_tint(value: &str) -> Option<[u8; 4]> {
    let hex = value.trim().strip_prefix('#')?;
    // Reject non-ASCII before byte-range slicing: a multibyte character can
    // make `hex.len()` look like 6 or 8 while the slice indexes land inside a
    // UTF-8 sequence and panic.
    if !hex.is_ascii() {
        return None;
    }
    let channel = |range: std::ops::Range<usize>| u8::from_str_radix(&hex[range], 16).ok();
    match hex.len() {
        6 => Some([channel(0..2)?, channel(2..4)?, channel(4..6)?, 255]),
        8 => Some([
            channel(0..2)?,
            channel(2..4)?,
            channel(4..6)?,
            channel(6..8)?,
        ]),
        _ => None,
    }
}

/// Multiply every decoded RGBA pixel by a tint color. The decoder emits
/// straight-alpha `Rgba8`, so scaling each lane independently preserves
/// compositing behavior.
fn tinted_image(image: &ImageData, tint: [u8; 4]) -> ImageData {
    let mut pixels = image.data.as_ref().to_vec();
    for pixel in pixels.chunks_exact_mut(4) {
        for (lane, tint_lane) in pixel.iter_mut().zip(tint) {
            *lane = (u16::from(*lane) * u16::from(tint_lane) / 255) as u8;
        }
    }
    ImageData {
        data: vello::peniko::Blob::new(std::sync::Arc::new(pixels.into_boxed_slice())),
        format: vello::peniko::ImageFormat::Rgba8,
        alpha_type: vello::peniko::ImageAlphaType::Alpha,
        width: image.width,
        height: image.height,
    }
}

#[cfg(test)]
mod tests {
    use super::parse_image_tint;

    fn one_pixel_png_uri() -> String {
        use base64::Engine as _;
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            1,
            1,
            image::Rgba([255, 0, 0, 255]),
        ))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("encode png");
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes.into_inner())
        )
    }

    struct WideImageApp {
        source: String,
    }

    impl crate::app::App for WideImageApp {
        fn view(&mut self) -> crate::view::View {
            crate::view::View::Image {
                source: self.source.clone(),
                width: 2049,
                height: 4,
                fit: crate::view::ImageFit::Contain,
                corner_radius: None,
                tint: None,
            }
        }

        fn full_bleed_layout(&self) -> bool {
            true
        }
    }

    /// A 2049px-wide image decoded at scale factor 2 needs 4098 physical
    /// pixels, one past the 4096 decode cap. The painter must clamp the decode
    /// and stretch it over the logical box rather than failing the whole frame.
    #[test]
    fn wide_image_view_paints_instead_of_aborting_the_frame() {
        let mut harness = crate::testing::UiTestHarness::new_with_scale_factor(
            WideImageApp {
                source: one_pixel_png_uri(),
            },
            crate::app::Viewport {
                width: 2100,
                height: 4,
            },
            2.0,
        )
        .expect("harness");
        harness
            .capture_snapshot()
            .expect("a 2049px image at 2x must paint");
    }

    #[test]
    fn non_ascii_tint_is_rejected_without_panicking() {
        assert_eq!(parse_image_tint("#€€"), None);
        assert_eq!(parse_image_tint("#é€€"), None);
        assert_eq!(parse_image_tint("#FF0000"), Some([255, 0, 0, 255]));
        assert_eq!(
            parse_image_tint("#11223344"),
            Some([0x11, 0x22, 0x33, 0x44])
        );
    }
}

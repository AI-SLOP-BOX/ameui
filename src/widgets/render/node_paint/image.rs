use super::*;

pub(super) struct ImagePaintContext<'a> {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) theme: &'a Theme,
    pub(super) assets: &'a AssetStore,
    pub(super) state_context: &'a StateContext,
}

impl WidgetRenderer {
    pub(super) fn paint_image_node(
        &mut self,
        scene: &mut Scene,
        node: &ViewNode,
        context: ImagePaintContext<'_>,
    ) -> Result<(), String> {
        let ImagePaintContext {
            x,
            y,
            theme,
            assets,
            state_context,
        } = context;
        match &node.kind {
            ViewKind::Svg {
                source,
                width,
                height,
                fit,
            } => {
                let scale = self.scale_factor;
                let pixel_width = ((*width as f32 * scale).ceil() as u32).max(1);
                let pixel_height = ((*height as f32 * scale).ceil() as u32).max(1);
                let themed_source = crate::icons::icon_name_from_svg(source).map(|name| {
                    let stroke = crate::icons::icon_stroke_width_from_svg(source)
                        .unwrap_or(crate::icons::DEFAULT_STROKE_WIDTH);
                    crate::icons::svg_with_color_and_stroke(
                        name,
                        (*width).max(1),
                        theme.secondary_text,
                        stroke,
                    )
                    .unwrap_or_else(|| source.clone())
                });
                let svg_source = themed_source.as_deref().unwrap_or(source);
                let image =
                    self.svg_rasterizer
                        .rasterize(svg_source, pixel_width, pixel_height, *fit)?;
                let transform = Affine::translate((f64::from(x), f64::from(y)))
                    * Affine::scale(1.0 / f64::from(scale));
                scene.draw_image(&ImageBrush::new(image), transform);
            }
            ViewKind::Image {
                source,
                width,
                height,
                fit,
            } => {
                let scale = self.scale_factor;
                let pixel_width = ((*width as f32 * scale).ceil() as u32).max(1);
                let pixel_height = ((*height as f32 * scale).ceil() as u32).max(1);
                let image = self
                    .image_decoder
                    .decode(source, pixel_width, pixel_height, *fit)?;
                let transform = Affine::translate((f64::from(x), f64::from(y)))
                    * Affine::scale(1.0 / f64::from(scale));
                scene.draw_image(&ImageBrush::new(image), transform);
            }
            ViewKind::AssetImage {
                asset_id,
                revision,
                width,
                height,
                fit,
            } => {
                let clip_radius = (theme.control_radius as f32)
                    .min(8.0)
                    .min((*width).min(*height) as f32 * 0.25);
                let clip = RoundedRect::new(
                    f64::from(x),
                    f64::from(y),
                    f64::from(x + *width as f32),
                    f64::from(y + *height as f32),
                    f64::from(clip_radius),
                );
                scene.push_layer(
                    Fill::NonZero,
                    vello::peniko::BlendMode::default(),
                    1.0,
                    Affine::IDENTITY,
                    &clip,
                );
                let key = AssetKey {
                    id: asset_id.clone(),
                    revision: *revision,
                };
                match assets.get(&key) {
                    Some(Ok(asset)) => {
                        self.resolve_asset_request(&key);
                        let pixel_width =
                            ((*width as f32 * self.scale_factor).ceil() as u32).max(1);
                        let pixel_height =
                            ((*height as f32 * self.scale_factor).ceil() as u32).max(1);
                        let render_key = AssetRenderKey {
                            asset: key,
                            width: pixel_width,
                            height: pixel_height,
                            fit: *fit,
                        };
                        if let Some(image) = self.asset_images.get(&render_key) {
                            self.asset_image_order
                                .retain(|existing| existing != &render_key);
                            self.asset_image_order.push_back(render_key.clone());
                            let transform = Affine::translate((f64::from(x), f64::from(y)))
                                * Affine::scale(1.0 / f64::from(self.scale_factor));
                            scene.draw_image(&ImageBrush::new(image.clone()), transform);
                        } else {
                            self.keep_asset_placeholder_out_of_scene_cache(&node.identity);
                            if !self.asset_decode_in_flight.contains(&render_key)
                                && !self.asset_decode_failures.contains(&render_key)
                                && !self.queued_asset_decodes.contains(&render_key)
                            {
                                if self.asset_decode_in_flight.len() < 4 {
                                    self.start_asset_decode(
                                        render_key.clone(),
                                        asset.clone(),
                                        state_context,
                                    );
                                } else {
                                    self.enqueue_pending_asset_decode(
                                        render_key.clone(),
                                        asset.clone(),
                                    );
                                }
                            }
                            if self.asset_decode_failures.contains(&render_key) {
                                paint_asset_error(
                                    scene,
                                    x,
                                    y,
                                    *width as f32,
                                    *height as f32,
                                    theme,
                                );
                            } else {
                                paint_asset_placeholder(
                                    scene,
                                    x,
                                    y,
                                    *width as f32,
                                    *height as f32,
                                    theme,
                                );
                            }
                        }
                    }
                    Some(Err(_)) => {
                        paint_asset_error(scene, x, y, *width as f32, *height as f32, theme)
                    }
                    None => {
                        self.keep_asset_placeholder_out_of_scene_cache(&node.identity);
                        if self.asset_request_failures.contains(&key) {
                            paint_asset_error(scene, x, y, *width as f32, *height as f32, theme);
                        } else {
                            self.request_asset(key);
                            paint_asset_placeholder(
                                scene,
                                x,
                                y,
                                *width as f32,
                                *height as f32,
                                theme,
                            );
                        }
                    }
                }
                scene.pop_layer();
            }
            _ => return Err("paint_image_node called for a non-image view".to_owned()),
        }
        Ok(())
    }
}

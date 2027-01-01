use super::*;
use unicode_segmentation::UnicodeSegmentation;

fn measurement_config_key(
    weight: TextWeight,
    line_height: Option<f32>,
    wrap_width: Option<f32>,
) -> u128 {
    let mut key = weight as u128;
    if let Some(line_height) = line_height {
        key |= 1u128 << 8;
        key |= u128::from(line_height.to_bits()) << 9;
    }
    if let Some(width) = wrap_width {
        key |= 1u128 << 41;
        key |= u128::from(width.to_bits()) << 42;
    }
    key
}

fn letter_spacing_milli_from_f32(letter_spacing: f32) -> Option<i32> {
    (letter_spacing.is_finite() && letter_spacing != 0.0)
        .then_some((letter_spacing * 1000.0).round() as i32)
}

impl WidgetRenderer {
    /// Measures the actual single-line painted width produced by `cosmic_text`
    /// with the same metrics and tracking as `draw_text`.
    pub(crate) fn measure_painted_line_width(&mut self, text: &str, font_size: f32) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let font_family = self.font_family.clone();
        let tracking = f32::from(crate::view::tracking_for_font_size(font_size)) / 1000.0;
        let mut builder =
            self.parley_layout_cx
                .ranged_builder(&mut self.parley_font_cx, text, 1.0, true);
        builder.push_default(parley::style::FontFamily::named(
            font_family.as_deref().unwrap_or(DEFAULT_UI_FONT_FAMILY),
        ));
        builder.push_default(parley::style::StyleProperty::FontSize(font_size));
        builder.push_default(parley::style::StyleProperty::LineHeight(
            parley::style::LineHeight::Absolute(font_size * 1.35),
        ));
        builder.push_default(parley::style::StyleProperty::LetterSpacing(tracking));
        let mut layout = builder.build(text);
        layout.break_all_lines(None);
        layout.width()
    }

    pub(crate) fn measure_text(&mut self, text: &str, font_size: f32) -> (f32, f32) {
        if self.font_profile.is_some() {
            return self.measure_text_spaced(text, font_size, 0.0, None, None);
        }
        self.measure_text_weighted(text, font_size, TextWeight::Regular)
    }

    /// REQ-442: normalize the display width of an all-digit run that opted
    /// into `tnum`. The reference advance is the measured width of a single
    /// `0`, so every digit counts the same regardless of the glyphs involved
    /// (or of any per-span letter spacing). Non-digit and non-opted runs keep
    /// their measured width unchanged.
    pub(crate) fn tabular_display_width(
        &mut self,
        spans: &[crate::view::TextSpan],
        text: &str,
        font_size: f32,
        measured_width: f32,
    ) -> f32 {
        let enabled = spans
            .iter()
            .any(|span| span.font_feature.as_deref() == Some("tnum"));
        if !enabled || text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return measured_width;
        }
        let advance = self.measure_text("0", font_size).0;
        crate::widgets::baseline::tabular_width(text.len(), advance).max(1.0)
    }

    fn measure_text_for_weight(
        &mut self,
        text: &str,
        font_size: f32,
        weight: TextWeight,
    ) -> (f32, f32) {
        if weight == TextWeight::Regular && self.font_profile.is_some() {
            return self.measure_text_spaced(text, font_size, 0.0, None, None);
        }
        self.measure_text_weighted(text, font_size, weight)
    }

    pub(crate) fn fit_text_with_overflow(
        &mut self,
        text: &str,
        width: f32,
        font_size: f32,
        overflow: crate::view::TextOverflow,
    ) -> String {
        self.fit_text_with_overflow_weighted(text, width, font_size, TextWeight::Regular, overflow)
    }

    pub(crate) fn fit_text_with_overflow_weighted(
        &mut self,
        text: &str,
        width: f32,
        font_size: f32,
        weight: TextWeight,
        overflow: crate::view::TextOverflow,
    ) -> String {
        if self.measure_text_for_weight(text, font_size, weight).0 <= width {
            return text.to_owned();
        }
        match overflow {
            crate::view::TextOverflow::Visible => text.to_owned(),
            crate::view::TextOverflow::Clip => {
                let graphemes = text.graphemes(true).collect::<Vec<_>>();
                let mut low = 0;
                let mut high = graphemes.len();
                while low < high {
                    let middle = low + (high - low).div_ceil(2);
                    let candidate = graphemes[..middle].concat();
                    if self
                        .measure_text_for_weight(&candidate, font_size, weight)
                        .0
                        <= width
                    {
                        low = middle;
                    } else {
                        high = middle - 1;
                    }
                }
                graphemes[..low].concat()
            }
            crate::view::TextOverflow::Ellipsis => {
                let ellipsis = "…";
                let ellipsis_width = self.measure_text_for_weight(ellipsis, font_size, weight).0;
                if width < ellipsis_width {
                    return String::new();
                }
                let graphemes = text.graphemes(true).collect::<Vec<_>>();
                let mut low = 0;
                let mut high = graphemes.len();
                while low < high {
                    let middle = low + (high - low).div_ceil(2);
                    let mut candidate = graphemes[..middle].concat();
                    candidate.push_str(ellipsis);
                    if self
                        .measure_text_for_weight(&candidate, font_size, weight)
                        .0
                        <= width
                    {
                        low = middle;
                    } else {
                        high = middle - 1;
                    }
                }
                let mut result = graphemes[..low].concat();
                result.push_str(ellipsis);
                result
            }
            crate::view::TextOverflow::StartEllipsis => {
                let ellipsis = "…";
                let ellipsis_width = self.measure_text_for_weight(ellipsis, font_size, weight).0;
                if width < ellipsis_width {
                    return String::new();
                }
                let graphemes = text.graphemes(true).collect::<Vec<_>>();
                let total = graphemes.len();
                let mut low = 0;
                let mut high = total;
                while low < high {
                    let middle = low + (high - low).div_ceil(2);
                    let mut candidate = String::from(ellipsis);
                    candidate.push_str(&graphemes[total - middle..].concat());
                    if self
                        .measure_text_for_weight(&candidate, font_size, weight)
                        .0
                        <= width
                    {
                        low = middle;
                    } else {
                        high = middle - 1;
                    }
                }
                let mut result = String::from(ellipsis);
                result.push_str(&graphemes[total - low..].concat());
                result
            }
            crate::view::TextOverflow::CenterEllipsis => {
                let ellipsis = "…";
                let ellipsis_width = self.measure_text_for_weight(ellipsis, font_size, weight).0;
                if width < ellipsis_width {
                    return String::new();
                }
                let graphemes = text.graphemes(true).collect::<Vec<_>>();
                let total = graphemes.len();
                let mut low = 0;
                let mut high = total;
                while low < high {
                    let middle = low + (high - low).div_ceil(2);
                    let head_len = middle / 2;
                    let tail_len = middle - head_len;
                    let mut candidate = graphemes[..head_len].concat();
                    candidate.push_str(ellipsis);
                    candidate.push_str(&graphemes[total - tail_len..].concat());
                    if self
                        .measure_text_for_weight(&candidate, font_size, weight)
                        .0
                        <= width
                    {
                        low = middle;
                    } else {
                        high = middle - 1;
                    }
                }
                let head_len = low / 2;
                let tail_len = low - head_len;
                let mut result = graphemes[..head_len].concat();
                result.push_str(ellipsis);
                result.push_str(&graphemes[total - tail_len..].concat());
                result
            }
        }
    }

    /// The ruler's reference label width and the minimum major-tick spacing
    /// that keeps labels readable. Shared by the renderer and keyboard
    /// stepping so both derive the same tick interval.
    pub(crate) fn timeline_ruler_metrics(&mut self) -> (f32, f64) {
        let (label_width, _) = self.measure_text("00:00.0", self.theme.caption_font_size);
        (label_width, (f64::from(label_width) + 24.0).max(64.0))
    }

    /// Beat-domain rulers show short bar numbers rather than timecode, so
    /// their labels remain readable at a denser four-bar cadence.
    pub(crate) fn timeline_ruler_metrics_for_axis(
        &mut self,
        axis: &crate::view::TimelineTimeAxis,
    ) -> (f32, f64) {
        let (label_width, spacing) = self.timeline_ruler_metrics();
        if matches!(axis, crate::view::TimelineTimeAxis::BeatsDomain { .. }) {
            (label_width, 48.0)
        } else {
            (label_width, spacing)
        }
    }

    pub(crate) fn measure_text_spaced(
        &mut self,
        text: &str,
        font_size: f32,
        letter_spacing: f32,
        family_override: Option<&str>,
        max_width: Option<f32>,
    ) -> (f32, f32) {
        if family_override.is_none()
            && let Some(profile) = self.font_profile.as_ref()
        {
            let bound = if max_width.is_some() {
                super::kinsoku::kinsoku_bind(text)
            } else {
                std::borrow::Cow::Borrowed(text)
            };
            let source = [TextSpan {
                text: bound.into_owned(),
                style: TextSpanStyle::Plain,
                role: None,
                target: None,
                letter_spacing: None,
                letter_spacing_milli: letter_spacing_milli_from_f32(letter_spacing),
                font_family: None,
                font_scale_per_mille: None,
                font_feature: None,
                color: None,
            }];
            let spans = font_profile_spans(&source, profile);
            let font_family = self.font_family.clone();
            let full_text: String = spans.iter().map(|s| s.text.as_str()).collect();
            let mut builder = self.parley_layout_cx.ranged_builder(
                &mut self.parley_font_cx,
                &full_text,
                1.0,
                true,
            );
            builder.push_default(parley::style::FontFamily::named(
                font_family.as_deref().unwrap_or(DEFAULT_UI_FONT_FAMILY),
            ));
            builder.push_default(parley::style::StyleProperty::FontSize(font_size));
            builder.push_default(parley::style::StyleProperty::LineHeight(
                parley::style::LineHeight::Absolute(font_size * 1.35),
            ));
            if max_width.is_some() {
                builder.push_default(parley::style::StyleProperty::OverflowWrap(
                    parley::style::OverflowWrap::BreakWord,
                ));
            }
            let mut cursor = 0usize;
            for span in &spans {
                let len = span.text.len();
                if len > 0 {
                    let range = cursor..cursor + len;
                    if let Some(family) = span.font_family.as_deref().or(font_family.as_deref()) {
                        builder.push(parley::style::FontFamily::named(family), range.clone());
                    }
                    if let Some(scale) = span.font_scale_per_mille {
                        builder.push(
                            parley::style::StyleProperty::FontSize(
                                font_size * f32::from(scale) / 1000.0,
                            ),
                            range.clone(),
                        );
                    }
                    if let Some(ls) = span.letter_spacing {
                        builder.push(
                            parley::style::StyleProperty::LetterSpacing(f32::from(ls)),
                            range.clone(),
                        );
                    }
                    if let Some(milli) = span.letter_spacing_milli {
                        builder.push(
                            parley::style::StyleProperty::LetterSpacing(milli as f32 / 1000.0),
                            range,
                        );
                    }
                    cursor += len;
                }
            }
            let mut layout = builder.build(&full_text);
            layout.break_all_lines(max_width.map(|w| w.max(1.0)));
            let width = layout.width().max(1.0);
            let height = layout.height().max(font_size * 1.35);
            return (width, height);
        }
        if letter_spacing == 0.0 && family_override.is_none() {
            return match max_width {
                Some(width) => self.measure_text_wrapped(text, font_size, width),
                None => self.measure_text(text, font_size),
            };
        }
        let font_family = family_override
            .map(str::to_owned)
            .or_else(|| self.font_family.clone());
        let shaped_text = if max_width.is_some() {
            super::kinsoku::kinsoku_bind(text)
        } else {
            std::borrow::Cow::Borrowed(text)
        };
        let mut builder = self.parley_layout_cx.ranged_builder(
            &mut self.parley_font_cx,
            shaped_text.as_ref(),
            1.0,
            true,
        );
        builder.push_default(parley::style::FontFamily::named(
            font_family.as_deref().unwrap_or(DEFAULT_UI_FONT_FAMILY),
        ));
        builder.push_default(parley::style::StyleProperty::FontSize(font_size));
        builder.push_default(parley::style::StyleProperty::LineHeight(
            parley::style::LineHeight::Absolute(font_size * 1.35),
        ));
        builder.push_default(parley::style::StyleProperty::LetterSpacing(letter_spacing));
        if max_width.is_some() {
            builder.push_default(parley::style::StyleProperty::OverflowWrap(
                parley::style::OverflowWrap::BreakWord,
            ));
        }
        let mut layout = builder.build(shaped_text.as_ref());
        layout.break_all_lines(max_width.map(|w| w.max(1.0)));
        (
            layout.width().max(1.0),
            layout.height().max(font_size * 1.35),
        )
    }

    pub(crate) fn measure_text_weighted(
        &mut self,
        text: &str,
        font_size: f32,
        weight: TextWeight,
    ) -> (f32, f32) {
        self.measure_text_weighted_with_line_height(text, font_size, weight, None)
    }

    pub(crate) fn measure_text_weighted_with_line_height(
        &mut self,
        text: &str,
        font_size: f32,
        weight: TextWeight,
        line_height: Option<f32>,
    ) -> (f32, f32) {
        let font_size_key = font_size.to_bits();
        let flags_key = measurement_config_key(weight, line_height, None);
        let lookup: (&str, u32, u128) = (text, font_size_key, flags_key);
        if let Some(size) = self.text_measurements.get(&lookup as &dyn MeasureKeyLookup) {
            return *size;
        }
        let font_family = self.font_family.clone();
        let mut builder =
            self.parley_layout_cx
                .ranged_builder(&mut self.parley_font_cx, text, 1.0, true);
        if let Some(family_name) = font_family.as_deref() {
            builder.push_default(parley::style::FontFamily::named(family_name));
        } else {
            builder.push_default(parley::style::FontFamily::named(
                crate::widgets::DEFAULT_UI_FONT_FAMILY,
            ));
        }
        builder.push_default(parley::style::StyleProperty::FontSize(font_size));
        builder.push_default(parley::style::FontWeight::new(match weight {
            TextWeight::Regular => 400.0,
            TextWeight::Medium => 500.0,
            TextWeight::Semibold => 600.0,
            TextWeight::Bold => 700.0,
        }));
        // REQ-540: measure with the SAME optical tracking the paint path uses
        // (text_leaf.rs passes tracking_for_font_size as letter_spacing_milli).
        // Without this, 13px CJK headlines measured ~0.4px/glyph narrower than
        // they paint, so they were self-ellipsized ("エフ…") inside an HStack
        // that actually had room. Parley's LetterSpacing is in px.
        if let Some(lh) = line_height {
            builder.push_default(parley::style::StyleProperty::LineHeight(
                parley::style::LineHeight::Absolute(lh),
            ));
        }
        builder.push_default(parley::style::StyleProperty::LetterSpacing(
            f32::from(crate::view::tracking_for_font_size(font_size)) / 1000.0,
        ));
        let mut layout = builder.build(text);
        layout.break_all_lines(None);
        let width = layout.width();
        let effective_lh = line_height.unwrap_or(font_size * 1.35);
        let height = effective_lh.max(layout.height());
        let intrinsic_width = if font_family.is_some() {
            width.max(1.0)
        } else if width > 1.0 {
            // Parley resolved the label against DEFAULT_UI_FONT_FAMILY, so
            // its measured width is authoritative for the paint path too
            // (which shapes the same family). Trusting it keeps Button
            // boxes from outgrowing their labels — the old per-glyph
            // conservative floor padded CJK labels by 20-30px, which left a
            // one-sided gap on the trailing edge while the label was kept
            // at `x + horizontal_padding / 2.0` (REQ-378).
            width
        } else {
            // Parley produced no measurable width (the default family was
            // unresolvable in this host). Fall back to the per-glyph floor
            // so buttons still fit their labels instead of clipping them.
            let conservative_width = text
                .chars()
                .map(|ch| {
                    if ch.is_ascii() {
                        font_size * 0.65
                    } else if (ch as u32) >= 0x1100 {
                        font_size * 1.05
                    } else {
                        font_size
                    }
                })
                .sum::<f32>();
            conservative_width.max(1.0)
        };
        // Layout measures intrinsic widths with parley, but the raster paint
        // path (cosmic-text/swash) shapes the same font a couple of percent
        // wider on average. Without this margin, single-line labels sized
        // exactly to their measured width get ellipsized at their own edge
        // (e.g. Title("Rows") clipped to "Ro…").
        let slack = intrinsic_width * 0.03 + 2.0;
        let size = (intrinsic_width + slack, height);
        self.cache_text_measurement(
            TextMeasureKey(text.to_owned(), font_size_key, flags_key),
            size,
        );
        size
    }

    pub(crate) fn measure_text_wrapped(
        &mut self,
        text: &str,
        font_size: f32,
        max_width: f32,
    ) -> (f32, f32) {
        self.measure_text_wrapped_weighted(text, font_size, max_width, TextWeight::Regular)
    }

    pub(crate) fn measure_text_wrapped_weighted(
        &mut self,
        text: &str,
        font_size: f32,
        max_width: f32,
        weight: TextWeight,
    ) -> (f32, f32) {
        self.measure_text_wrapped_weighted_with_line_height(
            text, font_size, max_width, weight, None,
        )
    }

    pub(crate) fn measure_text_wrapped_weighted_with_line_height(
        &mut self,
        text: &str,
        font_size: f32,
        max_width: f32,
        weight: TextWeight,
        line_height: Option<f32>,
    ) -> (f32, f32) {
        if self.font_profile.is_some() && line_height.is_none() {
            let tracking = f32::from(crate::view::tracking_for_font_size(font_size)) / 1000.0;
            let (iw, ih) = self.measure_text_spaced(text, font_size, tracking, None, None);
            let width = iw.min(max_width.max(1.0));
            if iw <= width {
                return (width, ih);
            }
            let (_, wh) = self.measure_text_spaced(text, font_size, tracking, None, Some(width));
            return (width, wh);
        }
        let (intrinsic_width, intrinsic_height) =
            self.measure_text_weighted_with_line_height(text, font_size, weight, line_height);
        let width = intrinsic_width.min(max_width.max(1.0));
        if intrinsic_width <= width {
            return (width, intrinsic_height);
        }
        let width_key = measurement_config_key(weight, line_height, Some(width));
        let font_size_key = font_size.to_bits();
        let lookup: (&str, u32, u128) = (text, font_size_key, width_key);
        if let Some(size) = self.text_measurements.get(&lookup as &dyn MeasureKeyLookup) {
            return *size;
        }
        let bound = super::kinsoku::kinsoku_bind(text);
        let shaped_text = bound.as_ref();
        let font_family = self.font_family.clone();
        let mut builder =
            self.parley_layout_cx
                .ranged_builder(&mut self.parley_font_cx, shaped_text, 1.0, true);
        if let Some(family_name) = font_family.as_deref() {
            builder.push_default(parley::style::FontFamily::named(family_name));
        } else {
            builder.push_default(parley::style::FontFamily::named(
                crate::widgets::DEFAULT_UI_FONT_FAMILY,
            ));
        }
        builder.push_default(parley::style::StyleProperty::FontSize(font_size));
        builder.push_default(parley::style::FontWeight::new(match weight {
            TextWeight::Regular => 400.0,
            TextWeight::Medium => 500.0,
            TextWeight::Semibold => 600.0,
            TextWeight::Bold => 700.0,
        }));
        // REQ-540: same optical tracking as the paint path so wrapped lines
        // reserve the width the glyphs actually occupy.
        if let Some(lh) = line_height {
            builder.push_default(parley::style::StyleProperty::LineHeight(
                parley::style::LineHeight::Absolute(lh),
            ));
        }
        builder.push_default(parley::style::StyleProperty::LetterSpacing(
            f32::from(crate::view::tracking_for_font_size(font_size)) / 1000.0,
        ));
        let mut layout = builder.build(shaped_text);
        layout.break_all_lines(Some(width));
        let effective_lh = line_height.unwrap_or(font_size * 1.35);
        let height = effective_lh.max(layout.height());
        let measured = (width, height);
        self.cache_text_measurement(
            TextMeasureKey(text.to_owned(), font_size_key, width_key),
            measured,
        );
        measured
    }
}

#[cfg(test)]
mod measurement_cache_regression_tests {
    use super::*;

    #[test]
    fn line_height_measurement_does_not_collide_with_wrapped_measurement() {
        let mut renderer = WidgetRenderer::new();
        let text = "hello wrapped measurement";
        let _ = renderer.measure_text_weighted_with_line_height(text, 14.0, TextWeight::Regular, Some(1.0));
        let (width, _) = renderer.measure_text_wrapped_weighted_with_line_height(
            text,
            14.0,
            4.0,
            TextWeight::Regular,
            None,
        );
        assert!(
            width <= 4.0001,
            "wrapped measurement reused an unrelated line-height cache entry: width={width}"
        );
    }

    #[test]
    fn fractional_font_sizes_do_not_share_measurement_cache_entries() {
        let mut renderer = WidgetRenderer::new();
        let small = renderer.measure_text_weighted("i", 12.25, TextWeight::Regular);
        let large = renderer.measure_text_weighted("i", 12.75, TextWeight::Regular);
        assert_ne!(
            small.0.to_bits(),
            large.0.to_bits(),
            "12.25px and 12.75px text must not share a rounded font-size cache key"
        );
    }
}

#[cfg(test)]
mod font_profile_tracking_tests {
    use super::*;

    #[test]
    fn letter_spacing_milli_widens_past_i16_and_drops_non_finite_values() {
        assert_eq!(letter_spacing_milli_from_f32(0.0), None);
        assert_eq!(letter_spacing_milli_from_f32(-0.05), Some(-50));
        assert_eq!(letter_spacing_milli_from_f32(40.0), Some(40_000));
        assert_eq!(letter_spacing_milli_from_f32(-40.0), Some(-40_000));
        assert_eq!(letter_spacing_milli_from_f32(f32::NAN), None);
        assert_eq!(letter_spacing_milli_from_f32(f32::INFINITY), None);
        assert_eq!(letter_spacing_milli_from_f32(f32::NEG_INFINITY), None);
    }

    #[test]
    fn font_profile_measurement_applies_subpixel_tracking() {
        let mut renderer = WidgetRenderer::new();
        renderer.set_font_profile(Some(&crate::font::FontProfile::default()));
        let plain = renderer
            .measure_text_spaced("iiiiiiii", 13.0, 0.0, None, None)
            .0;
        let tracked = renderer
            .measure_text_spaced("iiiiiiii", 13.0, 0.4, None, None)
            .0;
        assert!(
            tracked > plain + 0.5,
            "sub-pixel tracking was dropped by the font-profile measure path: plain={plain} tracked={tracked}"
        );
    }
}

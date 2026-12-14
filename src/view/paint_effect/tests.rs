    use super::*;
    use crate::widgets::effect_dispatch::declarative_effect_adapters;

    fn glass() -> PaintEffectSpec {
        PaintEffectSpec::LiquidGlass {
            color: "#3366ff".to_owned(),
            gradient: Some("#ffaa33".to_owned()),
            radius: 16.0,
            blur_radius: 4,
            swell: 0.0,
            light_dir: None,
        }
    }

    fn morph() -> PaintEffectSpec {
        PaintEffectSpec::PathMorph {
            from: "M 0 0 L 24 0".to_owned(),
            to: "M 0 0 L 48 0 L 48 48".to_owned(),
            progress: 0.5,
            color: Some("#ffffff".to_owned()),
            stroke_width: 3.0,
        }
    }

    const WGSL: &str = "@fragment fn main() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }";

    fn sdf() -> PaintEffectSpec {
        PaintEffectSpec::Sdf {
            expr: "union(circle(-0.4, 0, 0.5), box(0.4, 0, 0.3, 0.3))".to_owned(),
        }
    }

    fn sdf_glass() -> PaintEffectSpec {
        PaintEffectSpec::SdfGlass {
            expr: "circle(0, 0, 0.7)".to_owned(),
        }
    }

    fn shader() -> PaintEffectSpec {
        let mut floats = BTreeMap::new();
        floats.insert("u_amp".to_owned(), 0.9);
        let mut vectors = BTreeMap::new();
        vectors.insert("u_tint".to_owned(), vec![0.2, 0.6, 1.0]);
        PaintEffectSpec::Shader {
            wgsl: WGSL.to_owned(),
            entrypoint: "main".to_owned(),
            floats,
            vectors,
            builtins: BTreeMap::new(),
        }
    }

    fn shape() -> PaintEffectSpec {
        PaintEffectSpec::Shape {
            decl: "corner_smoothing=0.8; alpha_mask=fade:10|edges:all".to_owned(),
        }
    }

    #[test]
    fn spec_is_serializable_and_round_trips() {
        for spec in [glass(), morph()] {
            let json = serde_json::to_string(&spec).expect("spec serializes");
            let back: PaintEffectSpec = serde_json::from_str(&json).expect("spec deserializes");
            assert_eq!(spec, back);
        }
        let json = serde_json::to_string(&glass()).expect("serializes");
        assert!(json.contains("liquid_glass"), "wire kind: {json}");
    }

    #[test]
    fn spec_validates_ranges() {
        assert!(glass().validate().is_ok());
        assert!(morph().validate().is_ok());
        assert!(
            PaintEffectSpec::LiquidGlass {
                color: "#ffffff".to_owned(),
                gradient: None,
                radius: 200.0,
                blur_radius: 0,
                swell: 0.0,
                light_dir: None,
            }
            .validate()
            .is_err()
        );
        assert!(
            PaintEffectSpec::PathMorph {
                from: String::new(),
                to: "M 0 0".to_owned(),
                progress: 0.5,
                color: None,
                stroke_width: 2.0,
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn built_tree_exposes_a_pure_adapter_decision() {
        let tree = View::paint_effect(glass(), View::Text("glass".to_owned()))
            .build()
            .expect("tree builds")
            .tree;
        tree.validate().expect("tree validates");
        assert!(serde_json::to_string(&tree).is_ok(), "tree serializes");
        assert_eq!(
            declarative_effect_adapters(&tree),
            vec![EffectAdapter::Glass]
        );

        let tree = View::paint_effect(morph(), View::Text("morph".to_owned()))
            .build()
            .expect("tree builds")
            .tree;
        tree.validate().expect("tree validates");
        assert_eq!(
            declarative_effect_adapters(&tree),
            vec![EffectAdapter::PathMorph]
        );
    }

    /// PIN (new variants): every GPU / shape spec is serde-safe and round-trips
    /// through the internally tagged wire form without losing field values.
    #[test]
    fn gpu_and_shape_specs_round_trip() {
        for spec in [sdf(), sdf_glass(), shader(), shape()] {
            let json = serde_json::to_string(&spec).expect("spec serializes");
            let back: PaintEffectSpec = serde_json::from_str(&json).expect("spec deserializes");
            assert_eq!(spec, back, "round trip for {json}");
        }
        assert!(
            serde_json::to_string(&sdf())
                .unwrap()
                .contains("\"kind\":\"sdf\"")
        );
        assert!(
            serde_json::to_string(&shader())
                .unwrap()
                .contains("\"kind\":\"shader\"")
        );
    }

    #[test]
    fn gpu_and_shape_specs_validate_honestly() {
        assert!(sdf().validate().is_ok());
        assert!(sdf_glass().validate().is_ok());
        assert!(shader().validate().is_ok());
        assert!(shape().validate().is_ok());
        assert!(
            PaintEffectSpec::Sdf {
                expr: "circle(0, 0)".to_owned()
            }
            .validate()
            .is_err()
        );
        assert!(
            PaintEffectSpec::SdfGlass {
                expr: "nope(0)".to_owned()
            }
            .validate()
            .is_err()
        );
        assert!(
            PaintEffectSpec::Shader {
                wgsl: "not wgsl".to_owned(),
                entrypoint: "main".to_owned(),
                floats: BTreeMap::new(),
                vectors: BTreeMap::new(),
                builtins: BTreeMap::new(),
            }
            .validate()
            .is_err()
        );
        assert!(
            PaintEffectSpec::Shape {
                decl: "unknown=1".to_owned()
            }
            .validate()
            .is_err()
        );
    }

    /// PIN: the pure adapter decision routes new variants to the GPU / shape
    /// adapters without allocating a renderer spec.
    #[test]
    fn gpu_and_shape_specs_expose_pure_adapter_decisions() {
        assert_eq!(sdf().effect_adapter(), EffectAdapter::GpuEffect);
        assert_eq!(sdf_glass().effect_adapter(), EffectAdapter::GpuEffect);
        assert_eq!(shader().effect_adapter(), EffectAdapter::GpuEffect);
        assert_eq!(shape().effect_adapter(), EffectAdapter::ShapeEffects);
    }

    /// PIN: the pure spec really builds the renderer's `GpuEffectKind` through
    /// `from_sdf_expr` / `liquid_glass` / `from_shader_spec`.
    #[test]
    fn gpu_specs_build_the_renderer_payload() {
        assert_eq!(sdf().gpu_effect_kind().unwrap().kind_name(), "sdf");
        assert_eq!(
            sdf_glass().gpu_effect_kind().unwrap().kind_name(),
            "liquid_glass"
        );
        assert_eq!(shader().gpu_effect_kind().unwrap().kind_name(), "shader");
        assert!(glass().gpu_effect_kind().is_err());

        let effect = sdf().to_view_paint_effect();
        assert_eq!(effect.adapter(), EffectAdapter::GpuEffect);
        assert_eq!(effect.kind_name(), "gpu_effect");
        assert_eq!(
            shader().to_view_paint_effect().adapter(),
            EffectAdapter::GpuEffect
        );
        assert_eq!(
            shape().to_view_paint_effect().adapter(),
            EffectAdapter::ShapeEffects
        );
    }

    /// PIN: malformed GPU specs fail closed to an inert effect rather than
    /// panicking or painting a stale texture.
    #[test]
    fn invalid_gpu_spec_fails_closed() {
        let bad = PaintEffectSpec::Sdf {
            expr: "circle(0, 0)".to_owned(),
        };
        let effect = bad.to_view_paint_effect();
        assert_eq!(effect.adapter(), EffectAdapter::GpuEffect);
        assert_eq!(effect.kind_name(), "gpu_effect");
    }

    /// PIN: a real built tree carrying the new specs produces declarative
    /// effect requests with the expected adapters, in document order.
    #[test]
    fn gpu_and_shape_specs_reach_the_declarative_collector() {
        let specs = [sdf(), sdf_glass(), shader(), shape()];
        let mut view = View::Text("leaf".to_owned());
        for spec in specs.iter().rev() {
            view = View::paint_effect(spec.clone(), view);
        }
        let tree = view.build().expect("tree builds").tree;
        tree.validate().expect("tree validates");
        assert_eq!(
            declarative_effect_adapters(&tree),
            vec![
                EffectAdapter::GpuEffect,
                EffectAdapter::GpuEffect,
                EffectAdapter::GpuEffect,
                EffectAdapter::ShapeEffects,
            ]
        );
    }

    #[test]
    fn fluent_effect_presets_build_and_validate() {
        let hero = View::Text("Hero".to_owned()).hero_glass_card("#b8c8dc");
        assert!(hero.build().is_ok());

        let spot = View::Text("Spot".to_owned()).spotlight_card();
        assert!(spot.build().is_ok());

        let pill = View::Text("Pill".to_owned()).interactive_pill("#88ccff");
        let built = pill.build().expect("interactive pill builds");
        assert!(built.tree.validate().is_ok());

        let gooey = View::Text("Goo".to_owned()).with_gooey_glass(0.35);
        assert!(gooey.build().is_ok());

        let neon = View::Text("Neon".to_owned()).neon_glass_card("#38bdf8");
        assert!(neon.build().expect("neon builds").tree.validate().is_ok());

        let aurora = View::Text("Aurora".to_owned()).aurora_hero();
        assert!(
            aurora
                .build()
                .expect("aurora builds")
                .tree
                .validate()
                .is_ok()
        );

        let shimmer_glass = View::Text("Shimmer".to_owned()).shimmer_glass_card("#38bdf8");
        assert!(
            shimmer_glass
                .build()
                .expect("shimmer_glass builds")
                .tree
                .validate()
                .is_ok()
        );

        let beam = PaintEffectSpec::BorderBeam {
            color_from: "#38bdf8".to_owned(),
            color_to: "#a855f7".to_owned(),
            duration_ms: 4000,
            radius: 14.0,
            thickness: 2.0,
        };
        let mesh = PaintEffectSpec::Aurora {
            primary: "#38bdf8".to_owned(),
            secondary: "#818cf8".to_owned(),
            accent: "#f472b6".to_owned(),
            radius: 16.0,
            duration_ms: 9000,
        };
        for spec in [beam, mesh] {
            assert!(spec.validate().is_ok());
            let json = serde_json::to_string(&spec).expect("serializes");
            let back: PaintEffectSpec = serde_json::from_str(&json).expect("deserializes");
            assert_eq!(spec, back);
        }
    }

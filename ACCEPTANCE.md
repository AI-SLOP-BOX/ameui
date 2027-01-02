# AmeUI 受け入れ基準（"完全に完璧" の定義）

感覚ではなく、以下をすべて機械的に満たしたときだけ「常用して困らない」と呼ぶ。
`scripts/acceptance.sh` がこの一覧を実行する。

| ID | 基準 | 検証手段 | 合格条件 |
|---|---|---|---|
| C1 | CI が緑 | Linux CI ログ | `UNIT TEST OK` かつ `done` |
| C2 | 全ローカルテストが緑 | `cargo test --lib` / `measurement` / `codegen_cli` / `cli_e2e` / `cli_ime_escape` | すべて `0 failed` |
| C3 | examples ゲートが緑 | `scripts/check_examples.sh` | `amec check` / `measure` / wasm / `cargo test --examples` すべて PASS |
| C4 | 旗艦画面の実ピクセル E2E が緑 | `scripts/e2e/*_e2e.py` 5 本 | `FILER` / `FILER_ACTIONS` / `VISUAL` / `STANDARD_VISUAL` / `CONTROL_CENTER_MAC` すべて PASS |
| C5 | dead capability が無い | `tests/acceptance_dead_capability.rs` | 宣言した全機能がテスト・example・CLI のいずれかから到達可能 |
| C6 | 800 行制約 | `wc -l` 走査 | 全 `.rs` が 800 行以下 |
| C7 | 環境先回り | `scripts/preflight.sh` | 全ビルド/CI エントリポイントで先に実行され、容量・SSH・CI 異常を検知/是正する |
| REQ-683 | ビューポート式 | `viewport_expressions_follow_headless_resize_in_logical_pixels` | 幅・高さの閾値を越えると、HiDPI でも論理ピクセルに従ってスタックの方向が切り替わる |
| REQ-685 | `.ame` の Timeline 操作 | `timeline_cli` と `measure_click_dispatches_timeline_scrub_and_marker_delete` | 7 種類の操作が指定したアクションに届き、CLI からのスクラブとマーカー削除でも状態が変わる |
| REQ-686 | プレビューの状態保持 | `preview_reload_keeps_text_edits_and_resets_changed_binding_types` | 入力とトグルは保存後も残り、型が変わったバインディングには新しい初期値が入る |
| REQ-695 | ロケール別の数値・日時 | `locale_negotiation::formatting` のテスト | 同じ値を日本語・ドイツ語・英語の各書式で表示できる |
| REQ-709 | GPU テキストの安全な高速路 | `gpu_glyph::tests::*` 4 本 + `gpu_glyph_text_is_opt_in` | アウトライン書体だけが `draw_glyphs` に載り、色/ビットマップ絵文字は CPU ラスタへ落ちる。既定は CPU で、ネイティブホストだけが opt-in する（REQ-653 と既存の画素ピンが緑のまま） |
| REQ-710 | アイコンの解像度 | `leading_icon_rasters_at_device_scale` | 16 論理 px の leading icon が 1x/1.5x/2x で 16/24/32 px のラスタになる |
| REQ-711 | テーマ色トークン | `theme_block_overrides_selection_and_focus_ring` 他 3 本 | `selection` / `focus_ring` / `accent_hover` / `accent_pressed` / `accent_text` が `.ame` から上書きでき、未指定なら既存パレットが変わらない |
| REQ-712 | ZStack の子アライメント | `zstack_child_alignment_centres_the_content` + `horizontal_columns_shrink_to_the_desktop_viewport_without_changing_row_height` + `baseline_alignment_keeps_a_mixed_japanese_latin_row` | 絶対塗りされた ZStack の子だけが内容も中央（±1px）に来て、`align(start)` は左上に貼り付く。通常フローの `.align(center)` は stretch を維持し、600px で詳細カードが溢れない。`align_items: baseline` の和文 28px ＋ 欧文 17px が横一列を保つ |
| REQ-713 (v10) | ホスト側のカスタム accent | `host_updates_apply_a_custom_accent_and_reject_bad_ones` + `v10_host_protocol_fixtures_match_the_protocol_schema` + python `test_theme_update_can_pin_a_custom_accent` | `set_theme` の `accent` が `#RRGGBB` のみ受け付けられ、派生 ramp が `.ame` の theme と同じ。`CURRENT_VERSION` / `HOST_PROTOCOL_VERSION` と 6 アダプタの定数が一致する |
| REQ-714 | Slider のスタイル | `slider_style_options_reach_the_view_and_the_layout` / `slider_style_options_are_validated` | `height: 20` が実レイアウトの 20px になり、未指定の Slider は 32px のまま。色・太さ・高さの範囲外はコンパイル時に落ちる |
| REQ-714 (wire) | view-tree v80 | `current_view_tree_version_matches_latest_schema_filename` + python `test_view` | `CURRENT_VERSION == 80`、v80 schema / fixture / python `TREE_VERSION` が揃い、v79 は履歴として残る |
| REQ-715 | アダプタの wire バージョン | `scripts/check_adapter_versions.py --self-test` + 同スクリプト（CI ゲート） | 6 アダプタの tree / protocol 定数とテストダブルのリテラル、および現行 view-tree / host-protocol schema の `$id` と `ready` レコードの定数が Rust の `CURRENT_VERSION` / `HOST_PROTOCOL_VERSION` に一致する。一致しないと push が red になる |
| REQ-716 | amec 品質監査の可視化 | `measure_help_documents_every_quality_audit_flag` + `cargo test --bins` + `tests/fixtures/quality_audit_probe.ame` を使う CI ゲート | `measure --help` が全監査フラグを記載し、`src/bin` のテストが CI で走る。ラベルなし Slider の `--assert-a11y-complete` 失敗が `visual regression` ではなく `a11y_complete` と名指しされる |
| REQ-717 | 監査フラグの合成 | `measure examples/table_column_widths.ame --sweep-scroll --assert-no-jitter` + `measure examples/slider_style.ame --assert-a11y-complete` | スクロール sweep の後に jitter を測っても状態変化を揺らぎと誤報しない。ラベル付き Slider の例は a11y completeness を通過する |
| REQ-718 | 残る監査フラグ | `quality_contrast_probe.ame` / `quality_glyph_probe.ame` を使う CI ゲート + `--dump-a11y` の JSON 検査 | コントラストと欠落グリフはゼロ予算で kind を名指しして失敗し、緩和閾値では通る。`--dump-a11y` は `a11y_audit` をレポートに残す |
| REQ-719 | 受け入れゲート自身 | `cargo test integration targets passed` + `scripts/acceptance.sh` | C2 の 5 integration target が CI で走り、C4 の 5 本が Linux で PASS。macOS 限定の CSD 角丸は INFO（unit test は別途 green）。control E2E は `stale instances cleared` を pin し、終了後残留プロセス 0 |
| REQ-720 | ドキュメントの現行バージョン | `scripts/check_adapter_versions.py --self-test` + 同スクリプト（CI ゲート） | roadmap が `v80 is current` / `Host protocol v10` / `protocol_version: 10` / `tree_version: 80` を表明し、schema-compatibility が v80 / v10 到達の migration 見出しを持つ。漂移 self-test が両方の古い表記を検出 |

## 既知の境界（正直に明示）

- **Vello 0.11 の atlas zero-copy** は API 上存在しない。REQ-541 は `Rgba16Float` を
  `CanvasContext::composite_hdr_texture` から直接 wgpu ターゲットへ合成する経路で満たし、
  atlas に対する zero-copy 要求は `CanvasTexturePlan::Unsupported` として理由付きで拒否する。
- **ランチャー** は利用者から明示的に削除を指示されたため存在しない。Raycast 風パレットを
  復活させて「Spotlight より良い」と主張することはしない。
- **C6（800 行制約）は現状「目標」であって事実ではない**（2026-12-02 時点で 11 ファイルが超過:
  `lang/aot.rs` 902 / `widgets.rs` 851 / `core/window.rs` 845 / `bin/amec.rs` 827 / `view/controls.rs` 822 /
  `core/window/event_dispatch.rs` 815 / `event.rs` 814 / `view/kind.rs` 810 /
  `core/window/event_handler.rs` 807 / `bin/amec/measure_args_parse.rs` 804 / `bin/amec/measure_helpers.rs` 801）。
  新規コードは 800 行以下を守るが、既存分の分割は別作業として残る。

新しい要望が `docs/history/リクエスト.md` に追記されたら、この表に受け入れ基準を追加し、
`docs/history/リクエスト履歴.md` に完了記録を残してから C1〜C7 を再実行する。

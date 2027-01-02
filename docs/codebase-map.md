# AmeUIコードベース案内

このページは、AmeUIの実装がどこにあり、機能を直すときにどこから追えばよいかを示す地図です。**AmeUI本体の実装は`src/`が基準**です。`examples/`は利用例、`docs/`は仕様・設計・進捗、`schemas/`は外部ホストと共有するJSON形式を置く場所です。

## 全体の流れ

```mermaid
flowchart LR
    Ame[".ameソース"] --> Parser["src/lang/parser.rs + src/lang/parser/"]
    Parser --> AST["src/lang/ast.rs"]
    AST --> Lower["src/lang/lower.rs + src/lang/lower/"]
    RustView["Rust view! / View API"] --> View["src/view.rs + src/view/"]
    Lower --> View
    View --> Tree["ViewTree (src/view/tree.rs)"]
    Tree --> Widgets["src/widgets.rs + src/widgets/"]
    Widgets --> Layout["src/layout.rs / Taffy"]
    Widgets --> Scene["Vello Scene (src/core/engine.rs)"]
    Window["src/core/window.rs + src/core/window/"] --> Widgets
    Window --> App["src/app.rs / App"]
    Scene --> GPU["wgpu surface"]
```

`.ame`とRustの`View`は別々の描画系ではありません。`.ame`をパースしてViewへLoweringし、両方とも同じViewTree、レイアウト、ウィジェット描画、ウィンドウランタイムへ進みます。ViewTreeはホスト間で共有する境界形式でもあります。

## `src/`の配置

`src/lib.rs`はクレートルートのモジュールだけを宣言し、ドメインディレクトリの中身はそこから再公開します（`ame_ui::<module>::…` の経路は変わりません）。ファイル一覧は各ディレクトリの `mod.rs` が一次情報なので、追加・移動のあとは必ず配線を確認してください。

### ドメインディレクトリ

| 場所 | 役割 | ここを読む・変更する場面 |
| --- | --- | --- |
| `src/render/` | 純粋な描画/GPUスライス（`alpha_mask`, `atlas_packer`, `bezier_path`, `blue_noise`, `compute_fx`, `sdf`, `shader_effect`, `wgsl_noise`, `wgsl_check`, `offscreen_cache`/`offscreen_render`, `render_memory`, `tile_cache`, `dirty_region`, `hdr_integration`, `liquid_glass`, `metaball`, `path_morph`, `perspective`, `ping_pong`, `shaping_cache`, `vector_pdf`, `parley_raster`, `external_texture`, `gpu_profile`, `camera_2d`, `alpha_mask_gpu`, `shader_effect_gpu`, `text_decoration_gpu`, `gpu_timer`, `hdr_overlay`） | GPU処理・ペイント素材・オフスクリーン描画を追うとき |
| `src/window/` | ウィンドウ/デスクトップ状態（`csd_window`, `window_lifecycle`, `workspace`, `deep_link`, `multi_window`, `cross_window_dnd`, `dynamic_tray`, `global_hotkey`, `haptics`, `auto_hide`, `clipboard`, `notification`, `outbound_drag`, `overlay_passthrough`, `overlay_transition`, `resident_lifecycle`, `system_appearance`, `tear_off`）。ホストが駆動するプロセス内状態を置き、OS 固有の契約/ブリッジは `src/platform/`（`rich_clipboard`, `clipboard_listener`, `haptics`, `local_notification`/`push_notifications`/`app_badge`, `system_accent`）に置く | クリップボード・通知・複数窓・トレイ・テーマ追従などOS窓まわりの機能を追うとき |
| `src/infra/` | 共有インフラ（`atomic_file`, `backup`, `crash_recovery`, `async_guard`, `cap_policy`, `memory_budget`, `telemetry`, `persist`, `snapshot_policy`, `pkg_manager`, `feature_presets`, `host_contract`, `os_feature_matrix`） | 永続化・予算・機能プリセット・スナップショット方針を追うとき |
| `src/audio/` | 音声の純粋スライス（`audio_dsp`, `audio_viz`, `level_meter`, `midi_clock`） | 音量メーターや音声ビジュアライザを追うとき |

### 実行エンジン

| 場所 | 役割 | ここを読む・変更する場面 |
| --- | --- | --- |
| `src/core/engine.rs` | GPU・Vello描画基盤 | デバイス、サーフェス、フレーム描画を追うとき |
| `src/core/window.rs`、`src/core/window/` | winitのイベントループと`AmeApplication`、1ウィンドウ分のランタイム状態。`event_handler.rs`と`event_dispatch*.rs`がOSイベントの受け口、`event_keys*.rs`・`pointer*.rs`・`secondary_*`が入力経路、`multi_window_host.rs`が複数窓のルーティング、`controls.rs`/`actions.rs`がWidget操作の実行、`clipboard.rs`がOSクリップボード | OSイベントの結果がWidgetRenderer・ActionRegistry・Appへどう届くか追うとき |
| `src/app.rs`、`src/app/` | `traits.rs`が`App` traitと起動関数、`canvas/`（`mod.rs`, `cursor.rs`, `dispatch.rs`, `events.rs`, `gpu.rs`, `text.rs`, `vector_text.rs`）がCanvas統合、`window_manager/`（`mod.rs`, `commands.rs`, `platform.rs`）が複数窓のopen/close/message request、`config.rs`/`menu_config.rs`がnative window・メニュー・トレイ設定 | アプリtrait、Canvas統合、複数窓管理、window/menu/tray設定を変えるとき |
| `src/view.rs`、`src/view/` | Viewの公開構築API。`kind.rs`が共有ノード種別`ViewKind`、`spec.rs`が共有値型、`builder.rs`が`View`から`ViewNode`へのLoweringとコールバック登録、`tree.rs`がViewTree本体と差分、`validate.rs`がホストツリー検証、`macros.rs`が`view!`/`clone!`、`controls/`・`constructors/`・`modifiers/`・`leaves/`が各View | Rust画面記述APIやViewTree境界を変えるとき |
| `src/widgets.rs`、`src/widgets/` | `WidgetRenderer`の共有状態と入力状態の入口。`render/`がレイアウトと描画（`render/layout_nodes.rs`がTaffyツリー構築、`render/controls.rs`・`render/text*.rs`・`render/input_controls/`・`render/scroll.rs`などがノード描画）、`init`/`state/`（`cache`・`virtual_and_assets.rs`・`state_types.rs`・`target_queries.rs`）が計測・キャッシュ・アセット、`text_edit/`・`text/`（`text_helpers.rs`・`bidi.rs`・`caret_motion.rs`）・`interaction/hit_test.rs`がテキスト編集、`focus/`・`interaction/`（`hover.rs`・`scrollbar_interaction.rs`・`transform_drag.rs`）・`control_interactions/`・`interaction/drag_drop*.rs`が操作、`a11y/`（`accessibility.rs`・`a11y_nodes.rs`）がAccessKit、`animation/`がスプリング・トランジション、`draw/`が描画パイプライン補助、`overlays/`・`menu/`・`toast_overlay/`・`inspector_overlay/`がポップアップ/オーバーレイ、`timeline/`・`inspector/`・`media/` | 特定の見た目・文字・操作・フォーカスを直すとき |
| `src/lang.rs`、`src/lang/` | `.ame`コンパイラ／ランタイムの公開入口。`parser/`が字句解析と構文（`lexer.rs`, `expressions.rs`, `declarations.rs`, `widgets/`）、`ast.rs`がAST、`lower/`がView・ランタイム値へのLoweringと型検証（`validation/`）、`eval/`が式評価、`ame_runtime*.rs`・`runtime_app/`・`list_binding/`が実行時State・Action・バインド（`list_binding/state_lookup.rs`）、`aot/`がAOT、`ffi.rs`がC ABI、`codegen.rs`がTypeScript/Python宣言生成 | `.ame`構文、型検証、実行時動作、ホスト連携を直すとき |
| `src/layout.rs` | Taffyラッパー、AdaptiveGrid・VirtualList等の共通計算 | 複数Viewで共有するレイアウト計算を直すとき |

### 共通サービスと計測

| 場所 | 役割 | ここを読む・変更する場面 |
| --- | --- | --- |
| `src/state.rs`、`src/state/persistence.rs`、`src/event.rs` | Reactive State、OS設定フォルダーへのJSON永続化、型付きUIイベント | 再描画通知・アプリ設定の保存・ホストイベントを直すとき |
| `src/theme.rs`、`src/design_theme.rs`、`src/design_tokens.rs` | 色・角丸・文字・余白・密度のテーマとデザイントークン | 全体のデザイン規則を直すとき |
| `src/platform.rs`、`src/platform/` | OSごとの入力・ファイル選択・スクロール方針、アプリ独自カーソルの意味型、モバイル/デスクトップのプラットフォームブリッジ群（`src/window/` はホストが駆動するプロセス内状態、`src/platform/` は `ameui-platform` 分割候補の OS 契約） | プラットフォーム差を吸収するとき |
| `src/asset.rs`、`src/image.rs`、`src/image/`、`src/svg.rs` | アセット登録、画像デコード、SVGラスタライズ | 画像・SVGの読み込みと描画を追うとき |
| `src/canvas.rs`、`src/canvas_scene.rs` | Camera2D、座標変換、Canvas幾何 | キャンバス・エディタの座標操作を追加するとき |
| `src/docking.rs`、`src/docking/` | 永続レイアウトとワークスペースの移動／分割／閉じる操作、`group.rs`が複数ウィンドウ間転送、`view.rs`がタブ・分割ペインのViewTree構築 | IDE型ワークスペースの状態／操作や表示を直すとき |
| `src/command.rs`、`src/navigation.rs` | Command Registry、画面履歴スタック | メニュー／ショートカットや画面履歴を扱うとき |
| `src/form.rs`、`src/form_validation.rs`、`src/selection.rs` | フォーム検証と選択モデル | 入力検証や選択状態を直すとき |
| `src/motion_tokens.rs`、`crates/ameui-motion` | モーショントークンとスプリング／イージング等のモーション基盤 | アニメーションの物理やトークンを直すとき |
| `src/task.rs`、`src/task/executor.rs`、`src/undo.rs` | タスクの状態・キャンセル・有界ワーカー、編集履歴 | アプリ共通タスクやUndoを直すとき |
| `src/testing.rs`、`src/testing/` | ヘッドレス操作ハーネス（`harness_*.rs`）、計測レポート、A11y/コントラスト監査、`snapshot.rs`のPNG保存と画像差分 | ウィンドウを開かず操作・見た目を検証するとき |
| `crates/amec/src/main.rs`、`crates/amec/src/amec/` | CLI。`measure*.rs`と`measure/`が計測、`frames/`がフレーム列QC、`svg.rs`がSVGベクタスナップショット、`dev.rs`・`bundle.rs`・`doctor.rs`・`new_cmd.rs`が開発補助 | `amec`コマンドや計測出力を追加するとき |
| `crates/amec/src/bin/amec-lsp.rs`、`crates/amec/src/bin/amec-lsp/refactor.rs` | LSP入出力・文書管理・診断と安全なリファクタリング | エディタ補完・診断・リネームを直すとき |
| `src/main.rs` | Todoサンプルアプリ | フレームワークAPIの利用例。コア実装場所ではない |

## 新規トップレベル純粋モジュール（REQ-552..576）

`src/*.rs` と `src/render/*.rs` に追加された純粋モジュールを、実装されている範囲別にまとめる。いずれも**意思決定ロジックと unit pin は揃っているが、実 OS / GPU / LSP プロトコルの接続は残件**（配線済みと読まないこと）。

### (a) 純粋な決定／アルゴリズム層（unit pin 付き）

| モジュール | REQ | 役割 |
| --- | --- | --- |
| `src/grid_named.rs` | 563 | 名前付き行/列トラック、複数トラックにまたがる area、名前割り当てと座標解決 |
| `src/variable_virtual.rs` | 564 | 安定キーの行高キャッシュ、可視範囲計算、アンカー保持 |
| `src/render/dirty_region.rs` | 565 | 旧/新 bounds から dirty 矩形を作り union（変更なしフレームは no-op） |
| `src/layout_direction_bridge.rs` | 557 | RTL の論理→物理 edge、magnetic snap、スクロールバー配置面の決定 |
| `src/caret_scroll.rs` | 573 | 時刻のみで決まるキャレット点滅と安定キーのスクロールアンカー |
| `src/design_tokens.rs`（+ `src/design_tokens/tests.rs`） | 574 | 名前付き Token と親継承、opacity 以外のプロパティ遷移 |
| `src/locale_negotiation.rs` | 571 | BCP-47 解析、Accept-Language 交渉、カタログ再解決 |
| `src/dsl_runtime_parity.rs` | 560 | `.ame` 宣言（3 修飾子）と ViewTree 上の実行時能力の不一致検査 |
| `src/frame_animation_bridge.rs` | 561 | 呼び出し元の `FrameClock` で NumberRoll / PressScale / ScrollProgress を標本化 |
| `src/net_image_view.rs` | 558 | ローダ状態を Placeholder / Loading / Ready / Failed + retry id へ射影 |
| `src/render/hdr_integration.rs` | 553 | theme の sRGB 色と HDR の線形色・ToneMapper / composite を純粋に結合 |
| `src/visual_regression.rs` | 575 | 安定した `CaseDigest` と許容差付き RGBA8 比較 |
| `src/quality_gate.rs`（+ `src/quality_gate/tests.rs`） | 576 | fuzz / coverage / bench のしきい値判定 |

### (b) Vello Scene へ描画するペイント・アダプタ

`src/widgets/render/` に置き、ヘッドレス計測ハーネスが実際の Vello シーンをオフスクリーン recording する。宣言の差だけがピクセル差になるため pin が判別的。

| モジュール | REQ | 役割 / 残件 |
| --- | --- | --- |
| `src/widgets/render/gpu_effect_paint.rs` | 552 | `shader_effect` / `sdf` 宣言を `GpuEffectKind` へ下ろし `Scene` へ描画。実 wgpu/WGSL シェーダや `ViewKind` 接続は未 |
| `src/widgets/render/reflow_paint.rs` | 554 | `fluid_reflow` の補間位置をテキストの paint-only Y デルタへ。通常の paint walk / アニメ時計への自動接続は未 |
| `src/widgets/render/shape_effects_paint.rs` | 562 | squircle / alpha mask / inner shadow / path-morph trim を 1 つの Vello paint に合成。`lang::compile` / 実 `ViewKind` 接続は未 |

### (c) ホスト向け API（実 OS / GPU / LSP 接続は残件）

モジュール自身は純粋で pin 済み。ホストがイベント／時刻を流し込み、決定を実 OS / GPU / LSP へ適用する必要がある。

| モジュール | REQ | 残件 |
| --- | --- | --- |
| `src/window/multi_window.rs` | 566 | OS ウィンドウを持たないグラフ。実 winit 生成・フォーカス同期はホスト側 |
| `src/window/cross_window_dnd.rs` | 569 | ネイティブドラッグ画像／クリップボードなし。ホストが窓イベントを流す |
| `src/window/dynamic_tray.rs` | 570 | トレイ spec と差分のみ。実ネイティブトレイへの反映はホスト側 |
| `src/infra/os_feature_matrix.rs` | 556 | サポート表と fallback 決定のみ。fallback の適用はホスト側 |
| `src/a11y_bridge.rs` | 567 | 告知ポリシのみ。AccessKit / DOM / 実 AT への変換・適用はホスト側 |
| `src/runtime_input_bridge.rs` | 555 | 純粋モデル→`AmeRuntime` の決定的アダプタ。DSL 側の自動登録は未 |
| `src/render/gpu_profile.rs` | 568 | ホストが渡すタイムスタンプ tick を集計。GPU timestamp query の取得・設定は未 |
| `src/lsp_features.rs`（+ `lsp_features_more.rs`, `src/lsp_features/tests.rs`） | 572 | 補完 / rename / 増分同期の意味論のみ。LSP トランスポート接続は未 |

## 機能を変更するときの追い方

### `.ame`に新しい構文を追加

1. `src/lang/ast.rs`に構文表現が必要か決める。
2. `src/lang/parser/`の該当Widgetまたは宣言パーサー（`widgets/`, `declarations.rs`, `modifiers*.rs`）で構文を読む。
3. `src/lang/lower/validation/`で型・必須値・参照先を検証する。
4. `src/lang/lower/widgets/`などから既存のView APIへ変換する。
5. ViewTree JSONの形を変える場合だけ、`schemas/ame-view-tree.schema.json`と`src/view/validate.rs`を合わせて更新する。
6. `docs/ame-language.md`に利用できる構文と制限を書く。

### Rust View／ウィジェットを追加

1. 公開型とViewKindを`src/view/kind.rs`・`src/view/spec.rs`・`src/view.rs`に加える。
2. Treeの検証・シリアライズ経路（`src/view/validate.rs`, `src/view/tree.rs`）を確認する。
3. `src/widgets/render/layout_nodes.rs`で必要な寸法を配置し、`src/widgets/render/`の該当ノード描画で描く。
4. 操作があるなら`src/widgets/interaction/`（`hit_test.rs`・`drag_drop*.rs`）、キーボードなら`src/widgets/focus/`、読み上げ対応なら`src/widgets/a11y/accessibility.rs`もつなぐ。
5. `.ame`から使わせる場合はParserとLoweringもつなぐ。Rust専用APIなら言語変更は不要。

### OS入力・ウィンドウ機能を追加

通常の入力は、`src/core/window.rs`でイベントループとランタイム状態を持ち、`event_handler.rs`・`event_dispatch*.rs`でOSイベントを受け、`event_keys*.rs`・`pointer*.rs`でAmeEventに変換してWidgetRendererまたは`App`へ送ります。`controls.rs`・`actions.rs`はクリック・キーボード操作の実行、フォーム値の反映、IMEカーソル位置の同期を担当します。`accessibility.rs`はAccessKit操作をWidgetRendererとActionRegistry経由で状態・イベントへ変換します。ウィンドウを複数使う経路は`multi_window_host.rs`を通ります。イベント変換だけで終わらず、操作結果が状態・再描画・スクリーンリーダーへどう戻るかまで追います。

### 見た目や速度を計測

ウィンドウなしの画面構造・操作確認は`UiTestHarness`（`src/testing.rs`）、SVGベクタスナップショットは`amec svg`（`crates/amec/src/amec/svg.rs`）、複数サイズの視覚確認とPNG出力は`amec measure --snapshot`、要素のレイアウト・文字の位置・アニメーション計測は`crates/amec/src/amec/measure.rs`と`crates/amec/src/amec/measure/assertions.rs`から追います。実際のウィンドウ挙動やOS依存は、これらだけでは完了判定できません。

## いまの分割状態について

責務別のサブモジュールは増えていますが、全ファイルが小さく独立した完成形になったわけではありません。特に`src/widgets.rs`、`src/view.rs`、`src/lang.rs`、`src/lang/parser.rs`、`src/widgets/render.rs`は、公開型・共通状態・複数経路の調整が残る大きな入口ファイルです。新しい機能を入れる際は、近い責務の既存サブモジュールに実装を置き、入口ファイルには宣言や接続だけを残すのが現在の分割方針です。

`mod`／`#[path]`から到達できない孤立ファイルは2026-11に整理済みです。新しいファイルは必ず`src/lib.rs`の`pub mod`か親モジュールから配線し、配線されていないファイルにテストや実装を足さないでください。

## 関連ドキュメント

- [Ameの言語ガイド](ame-language.md)：`.ame`で現在書ける構文
- [アーキテクチャ](architecture.md)：ViewTree、実行経路、設計境界
- [ロードマップ状況](roadmap-status.md)：実装済み・未完了の機能
- [1.0の受け入れ目標](mvp-1.0.md)：統合製品としての到達条件
- [デスクトップ操作](desktop-interaction.md)：入力・OS連携の責務分担
- [性能計測の記録](performance-baselines.md)：実機・ヘッドレス計測の条件と限界
- [Yureruのレイアウト実装からAmeUIへ反映する点](yureru-layout-patterns.md)：現行ソースで確認した配置・状態・アニメーションのパターン

## 機能を動かして理解する

`NavigationStack`の操作例は`examples/navigation_stack.rs`です。型付きRouteを作り、`State<NavigationStack<Route>>`に保持し、ボタンから`push`・`back`・`forward`・パンくず移動を呼び出します。実行は`cargo run --example navigation_stack`、例の動作確認は`cargo test --example navigation_stack`です。

新しい公開機能を加えたら、コアAPIだけでなく、利用側からどう組み立てるかが分かる小さな例も`examples/`へ置き、このコードマップからリンクしてください。Rust専用機能か`.ame`からも使える機能かを例と説明に明記します。

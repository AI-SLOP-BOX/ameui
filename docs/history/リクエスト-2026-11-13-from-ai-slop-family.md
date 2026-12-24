# Hirari からの要望: Ame のヘッドレス E2E を実用レベルに

- 日時: 2026-11-13
- 対象: `AmeUI`（Rust 実装 + `amec` CLI + `UiTestHarness` / `ame_ui::App`）
- 目的: Hirari（macOS ネイティブ DAW）の GUI E2E 検証を、人間の目に頼らず CI で自動実行できるようにするため。
- 出所: 2026-11-13 に `cargo test -p hirari-ui --bin hirari-ui` を物理オーディオデバイスのある macOS マシンで実行した際に、UI テストが `HirariCore::new()` を通じて実デバイスを開きに行き、`precondition violated: ptr::copy_nonoverlapping` (SIGABRT)、その後 `ptr::copy_nonoverlapping` に修正を入れても `SIGSEGV` で落ちた事象に基づく。Hirari 側で `#[cfg(test)]` 分岐による offline 経路へ切り替え、かつ `UiTestHarness::capture_snapshot()` でのヘッドレス描画に成功した。現状のままでは **Hirari が外部依存としての Ame を通じて作れるのは波形ピークやスナップショットの比較までで、実際にボタンが正しい位置にあるか・アクセシビリティノードが出るかを hirari 側で直接断定できない**。つまり AmeUI がもう一段テスト API を露出してくれれば、hirari は GUI の単純スクリーンショット比較から、アクセシブルな構造検証まで一気に拠ることができる。

---

## 現状 Hirari 側で達成済みのこと（Ame が先に提供してくれている部分）

```sh
cargo test -p hirari-ui --bin hirari-ui headless
test ameui::headless_harness_tests::app_builds_and_lays_out_at_default_viewport ... ok
test result: ok. 1 passed
cargo test -p hirari-ui --bin hirari-ui
test result: ok. 41 passed
```

- `UiTestHarness::new(app, viewport)` で 1280×800 を構築
- `UiTestHarness::capture_snapshot()` で RGBA PNG を取得
- ヒューマンインタラクション（クリック／キー入力／タブ）は `click_at` / `press_key` / `type_text` / `tab` で駆動できる
- `measurement_report()` で tree 全体の layout を取得できる

つまり「描画と基本操作」まで達成できる土台自体はある。足りないのは下の API である。

---

## 詳細要件

### E-1 [Middle] Accessibility スキル API: `measured_paint_nodes()` 相当を public に

- 現状: `WidgetRenderer::measured_paint_nodes()` は `pub(crate)` で、 paint のたびに記録した `(ViewId, [f32;4], String)` を返す。これは **どのノードがどこに何のラベルで描かれたかをピクセル比較なしに検証するために欲しい**。
- 要求: `UiTestHarness::painted_nodes(&mut self) -> Vec<crate::view::PaintedNode>` のような、既存 pub(crate) に相当する public な API を追加してほしい。最低限 `(ViewId, [f32;4], String)` を返すこと。
- 使い道: Hirari は `CanvasAccessibilityItem` に `Button`/`Slider`/`CheckBox`/`Label` ロール + ラベルを与えている。Hirari の GUI テストから「停止ボタンは画面中央に表示されている」「ミュートのチェックボックス状態は false」を assert したい。

### E-2 [Middle] 例外的に単純な画像検証 helper を `UiTestHarness` に

- 現状: `capture_snapshot()` は使えるが、「このピクセルは白い」「中央領域は真っ黒ではない」等を assert するヘルパーが無い。毎回 harness ラッパ側で `pixel_at(snapshot, x, y)` を書き捨てている（hirari もそうしている）。
- 要求: `UiTestHarness` に next のようなヘルパーを追加してほしい:
  - `pixel_at(&mut self, x: f32, y: f32) -> Result<[u8; 4]>`
  - `uniform_rect(&mut self, x: f32, y: f32, w: f32, h: f32) -> Result<[u8; 4]>` — 一様でなければエラー
  - `distinct_pixel(&mut self, a: (f32, f32), b: (f32, f32)) -> Result<()>` — 2 ピクセルが違うか
- 使い道: hirari-ui の test 内で各クリックの結果画像とシーンスナップショットを pixel-level に追跡する事で、ボタンの押下や canvas の描画を判定できる。

### E-3 [Candidate: Low-Mid] `UiTestHarness` がアクセシブルなアクションを直接叩けるように

- 現状: `AXPress` 相当のアクセシブル呼出しを `UiTestHarness` から行う経路が無い。hirari の canvas は `CanvasAccessibilityItem` の role/label/value/selected でアクセシビリティを出している。`click_at`/`click_button` はマウス座標駆動のみ。
- 要求: `harness.invoke_action(ViewId, AccessibilityAction)`（あるいは `invoke_accessibility_action(node_id, action)`）のような、**出力したアクセシビリティアクションを直接発火する** public メソッドを `UiTestHarness` に追加してほしい。`accessibility_tree` ではなく、execute する側。
- 使い道: Hirari のアクセシブルなパス（スクリーンリーダー利用）でも本当に書き込み順序が正しく発火しているかを確認できる。

### E-4 [Candidate: Low] `ImageDialog::execute()` 相当のヘッドレスファイルダイアログ注入

- 現状: hirari は `rfd` でネイティブのファイル選択ダイアログを開く（file_drop_zone、open_project、save_project の全パス）。CI でこれらのボタンを自動で押した瞬間に「ユーザー入力待ち」状態になり自動テストが回れない。
- 要求: `ame_ui::app::test_hooks` のような、次のような設定を許してほしい:
  - `set_next_file_dialog(path: PathBuf)` — 次に開くファイルダイアログで `path` を即返す
  - `set_next_save_dialog(path: PathBuf)` — 次に開く save ダイアログで `path` を即返す
- 使い道: hirari の E2E テストで「プロジェクトを開く」「プロジェクトを書く」「ファイルドロップ」の全工程を CI で駆動できる。

### Candidate: `test_mode` フラグ（optional）

- 現状: hirari の `HirariAmeApp::create_app` が `cfg(test)` のときだけ offline モードを使うという、やむを得ない分岐を入れた。`App` 実装一般のテストでは同じ分配をアプリ側ごとに書き直すのは避けたい。
- 要求: `WindowConfig { title, width, height, ... , test_mode: bool }` あるいは例の `WindowConfig` に近い形で test mode 用の `prefer_offline_engine` のようなフラグを追加してほしい。`App` 実装側がテストかどうかを判断しなくても済む。
- 優先度: low（やって頂いた後に E-1/E-2 が動くなら、この設計に吸い上げても良い）。

---

## 再現方法（2026-11-13 実測）

```sh
# このマシンで、無条件に `HirariCore::new()` が走ると UI は落ちる
cargo test -p hirari-ui --bin hirari-ui -- --test-threads=4
# 修正済み:
cargo test -p hirari-ui --bin hirari-ui
test result: ok. 41 passed
cargo test -p hirari-ui --bin hirari-ui headless
test ameui::headless_harness_tests::app_builds_and_lays_out_at_default_viewport ... ok
test result: ok. 1 passed

# 目撃できる動作（AmeUI側で無料で得られている部分を明示するため）:
# - cargo test の最初の失敗: `unsafe precondition(s) violated: ptr::copy_nonoverlapping ...` (SIGABRT)
# - 修正後の code motion: SIGSEGV (real audio device opens after cfg(test) split) — 後に `new_offline` へ
```

## 依頼まとめ（2026-11-13 以降に実装済み）

- E-1 [Middle] ✅ `UiTestHarness::painted_nodes()` — `(id, [x, y, w, h], label)` を返す。`cargo test --lib testing::tests::painted_nodes_reports_labels_and_rects_for_settled_builds` 緑。
- E-2 [Middle] ✅ `UiTestHarness::pixel_at` / `uniform_rect` / `distinct_pixel` — `UiTestError::Assertion` を追加。`testing::tests::pixel_helpers_*` 2件緑。
- E-3 [Low-Mid] ✅ `UiTestHarness::invoke_accessibility_action(id, AccessibilityAction)` — `Focus` / `Click` / `Increment` / `Decrement` / `SetValue`。ネイティブランタイムと同じ分岐を踏む。`testing::tests::accessibility_action_*` 3件緑。
- E-4 [Low] ✅ `ame_ui::platform::test_hooks::set_next_file_dialog` / `set_next_save_dialog` / `set_next_folder_dialog` / `clear()` — 次回のネイティブダイアログを一発で差し替える。`platform::tests::test_hooks_inject_scripted_file_results` 緑。
- E-5 [Optional] 却下（設計上の理由）— test モードフラグは hirari 固有の判断（オーディオデバイスを開かない offline core）を AmeUI に持ち込むことになる。Hirari 側の `cfg(test)` 分岐で完結させるべきで、AmeUI の公開 API には載せない。E-1〜E-4 が揃ったので、この設計に吸い上げ直す必要もない。

これらが揃えば、Hirari は「ユーザーが作成してファイルを保存してアプリケーションをリロードし、キャンバス上に音符が再生される」を GUI E2E として CI で担保できる。

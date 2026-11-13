# Hirari からの要望: Ame のヘッドレス E2E を実用レベルに

- 日時: 2026-11-13
- 対象: `AmeUI`（Rust 実装 / `amec` CLI / `UiTestHarness` / `ame_ui::App`）
- 目的: Hirari（macOS ネイティブ DAW）の GUI E2E 検証を、人間の目に頼らず CI で自動実行できるようにするため。
- 出所: 2026-11-13 に `cargo test -p hirari-ui --bin hirari-ui` を物理オーディオデバイスのある macOS マシンで実行した際に、UI テストが `HirariCore::new()` を通じて実デバイスを開きに行き、precondition violation → `SIGABRT`（その後さらに `SIGSEGV`）で落ちた事象に基づく。

---

## 先に結論

必要な API は 3 系統だけで、いずれも既存の `UiTestHarness` / `amec` 系統の延長である:

1. **任意の `App` 実装を本当の意味で自画面から外したビルドで検証できる仕組み**。`cargo test -p hirari-ui --bin hirari-ui` が動くためには、`create_app()` が実オーディオを開かず `new_offline()` を使う必要がある。Hirari 側で `#[cfg(test)]` 分岐を入れて回避済みであるが、これは Hirari 側が抱えた負担である。
2. **キャプチャ画像に対する検証ヘルパー**。`UiTestHarness::capture_snapshot()` で画像が取れるところまでは行っているので、CI から「この矩形はこの色だ」「この 2 ピクセルは違う色だ」を assert する道を `amec` か SDK API で完成させてほしい。
3. **Accessibility ルートの読取 API**。Hirari の canvas は AccessKit ツリーを自前で作っており、テストから assert できるのは各ピクセルの RGB くらいである。ツリーを JSON として取れれば、座標に依存せず「リワインド」「再生」「停止」など機能の存在・役割・bounds を検査できる。

---

## 詳細要件

### E-1 [Middle] `create_app` 系のコンストラクタ・ファクトリが環境依存デバイスを開かない経路

- 現状: Hirari の `hirari-ui` バイナリは `main()` → `create_app()` → `HirariCore::new()` で物理オーディオデバイスを開く。テストで使うデバイスがない環境や、デバイスのあるマシン上での並列実行でこれが起こると落ちる。実際 2026-11-13 に次の失敗を見ている:
  - `cargo test -p hirari-ui --bin hirari-ui`（--test-threads=4）: `thread '<unnamed>' (31113294) panicked at /rustc/.../library/core/src/ptr/mod.rs:529:5: unsafe precondition(s) violated: ptr::copy_nonoverlapping requires...` → `SIGABRT` → その後修正を入れても `SIGSEGV`。
- 要求: `hirari_core_bridge::HirariCore::new()` 相当の「実デバイスなし」経路が製品側 API として提供されていること。現状 Hirari はテスト専用に `new_offline()` を追加してテスト分岐から呼んでいるが、Ame のフレームワーク側から見ると「`App` 実装はデバイスを持つことが前提」ではなく「環境に応じて抽象的な工場ができる」ほうが分かりやすく、他アプリにも嬉しい。
- 条件: `cfg(test)` だけでなく `APP_OFFLINE=1` のような実行時環境変数でも切れるようにして欲しい（Hirari でデバッグ実行の時だけ切って検証する用途）。

### E-2 [Middle] `UiTestHarness::capture_snapshot()` に続けての画像検証ヘルパーを `amec` / SDK に

- 現状: `UiTestHarness::capture_snapshot()` は `image::RgbaImage` を返すが、"この矩形がこの色だ" を CI の `assert!` に書く手段がない。 Hirari のテストでは結局 hirari 側がスクリーンショットメタ情報を自前に持つ羽目になる。
- 要求: `amec` と Rust SDK の両方で次の検証を行う道を提供してほしい（可能な限り `measure` と同等の Assert 基盤に乗せてほしい）:
  - `--assert-pixel-at x,y #RRGGBB` : 指定ピクセルの RGB(A) を等式で検証する
  - `--assert-distinct-from x1,y1 x2,y2` : 2 ピクセルが異なることを確認する（中央のボタンが黒四角か、背景は角色か、など）
  - `--assert-uniform-rect x,y,w,h #RRGGBBAA` : 矩形領域が一様にこの色であることを確認する（代入のテーマ背景の検証用）
- 使い道（Hirari 側）: `scripts/gui_smoke_test.sh` などを作り、(a) 起動 → (b) 数フレーム進めて → (c) 中央の色が期待通りである → (d) 正常終了、を CI に流せるところに進む。

### E-3 [Middle] Accessibility ツリーを `UiTestHarness` から読取できるようにしてほしい

- 現状: `App` のツリーにアクセシビリティ情報が乗っていても、ハーネスからそれを読み取る道がない。Hirari の `HirariAmeApp` は `CanvasAccessibilityItem::Rect { label, role, .. }` を積んでいるが、テスト側からは「この Rect は表示されていて focus を受け取れる Katsu」といった検査が ARGB ピクセルの時しかできていない。
- 要求: `UiTestHarness::accessibility_items(&mut self) -> Vec<crate::view::AccessibilityItem>` もしくは `accessibility_json() -> serde_json::Value` など、代表的なアクセシビリティツリーのスナップショットを public API で取得できるようにしてほしい。各ノードが `id` / `role` / `label` / `bounds` / `actions` を持つのが完璧。
- 使い道: Hirari のテストで `assert!(tree.iter().any(|node| node.label == "Stop"))` や `assert_eq!(tree.bounds("Rewind"), Some([x, y, w, h]))` が書けるようになる。

---

## 再現方法（2026-11-13 実測）

```sh
cargo test -p hirari-ui --bin hirari-ui -- --test-threads=4
```

- 物理オーディオのある macOS で失敗する: `unsafe precondition(s) violated: ptr::copy_nonoverlapping requires that both pointer arguments are aligned and non-null and the specified memory ranges do not overlap` (SIGABRT)
- 本日コミットで `#[cfg(test)]` でオフライン経路に分岐させることで回避済み
- ヘッドレスハーネスによる初回計測（1280x800, scale_factor=1.0）に成功し、`capture_snapshot()` も通っている:

```sh
cargo test -p hirari-ui --bin hirari-ui headless
test ameui::headless_harness_tests::app_builds_and_lays_out_at_default_viewport ... ok
test result: ok. 1 passed; 0 failed
```

## 依頼まとめ

- E-1 [Middle] オフラインコンストラクタ経路を API として明示してほしい
- E-2 [Middle] `amec` / SDK に画像検証的アサートを追加してほしい
- E-3 [Middle] アクセシビリティツリーのスナップショット読取を public API にしてほしい
- 上記が満たされれば、Hirari は GUI E2E を CI で回して、Combined coverage（CI 既存 + 実デバイス実機）を完成させられる。

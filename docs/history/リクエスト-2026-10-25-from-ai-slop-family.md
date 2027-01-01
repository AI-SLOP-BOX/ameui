# AmeUI / Kagari コードレビューと修正リクエスト

- 日時: 2026-10-25 10:49 JST
- 対象: `AmeUI`（Rust 39,943 行）と `Kagari`（Rust 224,043 行）
- 方法: 全体構造・設計ドキュメントの確認、主要モジュールのコード読解、`cargo check / test / clippy / fmt` の実行
- 注意: レビュー中に作業ツリーが同時編集されていたため、下記の失敗は時刻時点のスナップショットです。判断前に「再現コマンド」を再実行してください。コードは一切変更していません。
- 網羅性: 全行読了ではありません。静的レビュー＋実行確認で、設計上の問題と再現できる失敗を優先して載せています。

---
じゅ７じゅ７
## 先に結論

1. **AmeUI の現在の作業ツリーは CI が赤**です。テスト 2 件失敗、`clippy -D warnings` 失敗、`cargo fmt --check` 失敗。特に `tone: secondary` の解釈変更でテストとサンプルが追随しておらず、パーサのリファクタが中途状態です。
2. **Kagari はコアの堅牢性・テスト量は強い**一方、UI が「旧 egui 75k 行」と「新 AmeUI 20k 行」の二重実装で、新 UI 側にホットパス性能の再発とパニック経路があります。
3. 最優先は **AmeUI のテスト/clippy/fmt を緑に戻す**こと。Kagari は `ame-ui = { path = "../AmeUI" }` のパス依存なので、AmeUI の破損がそのまま Kagari のビルドを止めます。

### 検証結果サマリ（2026-10-25 10:49）

| 対象 | コマンド | 結果 |
|---|---|---|
| AmeUI | `cargo check --all-targets` | 成功（警告 1） |
| AmeUI | `cargo test --all-targets` | **失敗**（lib: 124 passed / 2 failed、以降のテストは未実行） |
| AmeUI | `cargo clippy --all-targets -- -D warnings` | **失敗**（lib 12 件 + test 1 件） |
| AmeUI | `cargo fmt --all -- --check` | **失敗**（12 ファイル / 43 箇所） |
| Kagari | `cargo check --features ame --bin kagari-studio` | 成功（22.79s） |
| Kagari | `cargo clippy --features ame --bin kagari-studio -- -D warnings` | **失敗**（kagari-vfx lib 9 件） |

---

## AmeUI

### 良い点

- C ABI がパニック封じ込め済み。`ame_runtime_new` などが `catch_unwind` で境界を守り、ABI バージョンとヘッダも同期している（[src/lang/ffi.rs:97](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/lang/ffi.rs#L97)、[include/ame_ui.h:15](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/include/ame_ui.h#L15)）。
- 入力境界が明確。ViewTree の深さ 256 / ノード 100,000 上限（[src/view.rs:9](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/view.rs#L9)）、画像 4 MiB / 16 MP / 32 MiB LRU（[src/image.rs:15](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/image.rs#L15)）、SVG の外部参照禁止（[src/svg.rs:47](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/svg.rs#L47)）、Float の非有限値拒否。
- 保持ツリー設計が現実的。Taffy の `upsert` でスタイル変更時だけ無効化し（[src/layout.rs:80](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/layout.rs#L80)）、canvas-only フレームでは前回ツリーを再利用する。
- CI が充実。Linux/macOS/Windows の check/test、MSRV 1.90、cargo-deny、SBOM/attestation、モバイル cross-check、C++/Go/Java/JS/Python ホストのスモーク、fuzz ターゲット、カバレッジ取得まで定義済み（[.github/workflows/ci.yml](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/.github/workflows/ci.yml)）。
- テストは 133 件。レイアウト・ウィジェット・言語・画像境界に加え、v50 スキーマ検証と FFI 埋め込みの E2E がある。

### 指摘

#### A-1 [P0] `tone` / `size` のパーサ移行が未完了でテストが落ちる

- 再現: `cargo test --lib button_tone_and_density_are_part_of_the_ame_presentation_language` および `cargo test --lib horizontal_columns_shrink_to_the_desktop_viewport_without_changing_row_height`
- 失敗内容: `styled_buttons.ame:5` / `workspace_catalog.ame:40,42` で `unknown state 'secondary' / 'primary'`。
- 原因: `tone:` の値を `parse_expression()` で読むよう変更されたため、裸の識別子 `secondary` が「状態参照」として解釈されています（[src/lang/parser.rs:2791](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/lang/parser.rs#L2791)）。一方、テスト（[src/lang.rs:3743](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/lang.rs#L3743)）とサンプル（[examples/workspace_catalog.ame:40](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/examples/workspace_catalog.ame#L40)）は裸識別子のままです。
- さらに診断文が壊れています:
  - `"button tone must be , , or "`（[src/lang/parser.rs:2805](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/lang/parser.rs#L2805)）
  - `"button size must be , , or "`（[src/lang/parser.rs:2812](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/lang/parser.rs#L2812)）
  - `"button options are , __TEXT __DATA __OBJC others dec hex, and "`（[src/lang/parser.rs:2819](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/lang/parser.rs#L2819)）
  - `IconButton` 側は `("tone", _)` が到達不能（tone は上で処理済み）で、`Button` と実装が二重化しています。
- 依頼:
  - `tone` / `size` を「リテラル許可リスト」として解析するか、式として受けるなら `"secondary"` 文字列に統一する。どちらでもよいが、テスト・サンプル・ドキュメントを同じコミットで揃える。
  - 診断文を復元し、`Button` / `IconButton` のオプション解析を共通関数へ寄せる。
  - 失敗 2 件を直してから他の変更を積む。

#### A-2 [P1] clippy / fmt ゲートが赤

- `cargo clippy --all-targets -- -D warnings` の主な内訳:
  - 不要な `return` 5 件: [src/window/clipboard.rs:18](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/clipboard.rs#L18) ほか
  - collapsible `if`: [src/core/window.rs:2389](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/core/window.rs#L2389)
  - 不要な `format!`: [src/lang/parser.rs:2780](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/lang/parser.rs#L2780)
  - `DoubleEndedIterator::last`: [src/widgets/text_edit.rs:1464](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/widgets/text_edit.rs#L1464)（毎回全走査なので `next_back()` へ）
  - 不要なセミコロン: [src/lang/parser.rs:2871](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/lang/parser.rs#L2871)
  - 未使用テスト関数: [src/widgets/tests.rs:1572](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/widgets/tests.rs#L1572)
- `cargo fmt --all -- --check` は 12 ファイル / 43 箇所で差分。`window.rs`, `parser.rs`, `lower.rs`, `platform.rs`, `widgets/*` など主要ファイルを含みます。
- 依頼: `cargo fmt --all` を実行し、clippy を 0 にしてからコミットする。CI と同じコマンドを pre-commit かスクリプト化する。

#### A-3 [P1] 共有ビューツリー経路のパニックが隔離されていない

- `view_with_state` の構築は `catch_unwind` で囲まれ、失敗時はエラーフレームを描画します（[src/core/window.rs:1631](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/core/window.rs#L1631)）。
- 一方、`try_shared_view_tree_arc()` の呼び出しは隔離外です（[src/core/window.rs:1612](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/core/window.rs#L1612)）。ホスト（Kagari）が panic すると winit イベントループまで巻き戻ります。
- Kagari 側にも `view_tree().expect(...)` があります（後述 K-1）。
- 依頼: shared tree 取得も同じ `catch_unwind` + エラーフレーム経路に乗せる。あわせてホスト側の `expect` を除去する。

#### A-4 [P2] 巨大ファイルへの責務集中

- `core/window.rs` 3,574 行（surface 管理・イベント・アクセシビリティ・メニュー・トレイ・診断 UI が同居）
- `lang.rs` 4,285 行 + `lang/parser.rs` 4,394 行 + `lang/lower.rs` 2,469 行
- `widgets.rs` 4,291 行 + `widgets/render.rs` 4,146 行
- 依頼: 挙動を変えずに分割する。例: `window/event_loop.rs` / `window/surface.rs` / `window/accessibility.rs`、`lang/lexer.rs` / `typecheck.rs`、`widgets/draw/{text,input,scroll,table}.rs`。Kagari 側の 500 行規約と同じ基準を AmeUI にも適用すると判断がぶれない。

#### A-5 [P2] `set_binding` の無変更判定が高コスト検証の後ろにある

- 非有限値スキャンと型検証の後で、前回値との比較による早期 return をしています（[src/lang.rs:1225](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/lang.rs#L1225) → [src/lang.rs:1255](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/lang.rs#L1255)）。
- Kagari は 1 イベントあたり 205 回 `set_binding` を呼ぶため、大きい List/Record binding で毎回全走査が発生します。
- 依頼: 「前回と等しい」場合は型検証を省略できる快速路を先頭に置く（前回値は既に検証済みという前提をコメントで明示）。あるいはホスト向けに bindings の一括更新 API を用意する。

#### A-6 [P2] スキーマ 57 本のうちテスト対象は v50 のみ

- 互換方針は明文化されており妥当です（[docs/schema-compatibility.md](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/docs/schema-compatibility.md): v50 のみ受付、v1–v49 は歴史的記録）。
- ただしテストは v50 だけを検証しています（[src/view/tests.rs:6](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/view/tests.rs#L6)）。
- 依頼: `ViewTree::CURRENT_VERSION` と最新スキーマファイル名の一致テストを追加。歴史スキーマは `docs/history/schemas/` へ移してルートのノイズを減らす。

#### A-7 [P3] binding エラーの位置情報が常に `1:1`

- `set_binding` の未知 binding・型不一致診断が `self.diagnostic(1, 1, ...)` 固定です（[src/lang.rs:1204](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/src/lang.rs#L1204) 付近）。
- 依頼: binding 宣言位置を保持し、エラー時にその行を出す。ホスト開発時のデバッグ効率が上がる。

#### A-8 [P3] サンプルの dead_code 警告

- `cargo check` は成功するが、example の `main` 未使用警告が出ます（[examples/after_effects_studio.rs:571](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/examples/after_effects_studio.rs#L571)）。clippy `-D warnings` では失敗要因です。

---

## Kagari

### 良い点

- テスト量と種類が強い。`src` と `tests` に 1,769 件。理想値・回帰・fuzz・stress・GPU パリティ・ワークフロー受け入れの層がある。
- Rhai のサンドボックスが具体的。式評価は 100k operations、文字列 4 KiB、配列 1,024、モジュール 0、`eval`/`call`/`import`/`export`/JSON 系を無効化（[src/core/expression_engine/registration.rs:13](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/src/core/expression_engine/registration.rs#L13)）。
- 堅牢性の不変条件がドキュメント化され、キャッシュ・履歴・Undo・オートセーブにバイト予算と上限がある（[docs/development/ARCHITECTURE_GUIDELINES.md](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/docs/development/ARCHITECTURE_GUIDELINES.md)）。
- 過去レビューの未解決項目が R 番号で追跡されている（[docs/code_review_2026-10-04.md](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/docs/code_review_2026-10-04.md)）。
- `cargo check --features ame --bin kagari-studio` は成功。

### 指摘

#### K-1 [P1] `.ame` の診断 1 件でアプリが panic する

- `shared_view_tree` が `view_tree()` の `Result` を `expect("checked AE workspace compiles")` で潰しています（[src/bin/ame_studio/app.rs:1153](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/src/bin/ame_studio/app.rs#L1153)）。
- AmeUI のテストで実際に「unknown state」診断が出ており、`.ame` の状態変更や binding 名の変更で同じ状況になり得ます。しかも A-3 の通り AmeUI 側も隔離していません。
- 依頼: `try_shared_view_tree_arc` を実装して `Result` を返す、または `view_tree().ok()` にして AmeUI のエラーフレームに委ねる。`expect` は削除。

#### K-2 [P1] マウス移動ごとに全キーフレームを収集・ソートなしで走査している

- グラフのドラッグ `CanvasPointerPhase::Moved` で、マーカー・全レイヤーの in/out・全レイヤーのキーフレーム・全カメラのキーフレームを毎回 `Vec` に集めて最近傍を線形探索しています（[src/bin/ame_studio/app.rs:113](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/src/bin/ame_studio/app.rs#L113)〜140）。さらに同じ `Moved` で `sync_bindings()` を呼びます（[src/bin/ame_studio/app.rs:173](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/src/bin/ame_studio/app.rs#L173)）。
- 旧タイムラインでは R123 として「吸着候補の事前ソート + 二分探索」に直したはずですが、新 UI で同じ問題が再発しています。レイヤー数 N・キーフレーム数 K に対して毎マウスイベント O(N + K) の確保と走査です。
- 依頼: Composition の revision ごとにソート済み吸着候補（marker / layer edge / keyframe）をキャッシュし、Moved では近傍だけを見る。`sync_bindings` は値が変わった項目だけ送る差分方式にする。

#### K-3 [P1] UI が二重実装で、新 UI はライブラリ外にある

- 旧 UI: `legacy_egui` 75,539 行 + `app_state` 3,413 行。`gui` feature で `src/ui` として公開（[src/lib.rs:10](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/src/lib.rs#L10)）。CI は `--all-features` でこれを常時コンパイルしています（[.github/workflows/ci.yml](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/.github/workflows/ci.yml)）。
- 新 UI: `src/bin/ame_studio` 19,958 行 + `.ame` 4,099 行。バイナリ内にあり、lib のテストから直接触れません（テストは 189 行）。
- 同じ機能の修正を二重に行うリスク、CI 時間、どちらが正なのかの不明確さがあります。
- 依頼: どちらかを正式路線と宣言する。legacy を残すなら「凍結」と明記し、all-features CI から外す（`gui` を all-features 対象外にする、または legacy を別クレートへ分離）。新 UI は `src/lib` 側（例: `src/studio/`）へ移し、ドメイン状態とアクション処理をテスト可能にする。

#### K-4 [P2] 自プロジェクトの 500 行規約を大きく超えている

- 規約: 1 ファイル 500 行ソフトキャップ（[docs/development/ARCHITECTURE_GUIDELINES.md](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/docs/development/ARCHITECTURE_GUIDELINES.md) 1.1）。
- 実績: `sync_bindings.rs` 2,707 / `app.rs` 2,373 / `timeline_canvas.rs` 2,149 / `event_handlers.rs` 1,847 / `layer_ops.rs` 1,522。
- `AfterEffectsStudio` は 154 フィールドの god object（[src/bin/ame_studio.rs](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/src/bin/ame_studio.rs)）。
- 依頼: 規約を守るか規約を現実に合わせて改訂する。少なくとも `sync_bindings` は「プロジェクト / 再生 / 選択レイヤー / 素材 / 設定」に分割し、`app.rs` はポインタイベント処理を別モジュールへ出す。

#### K-5 [P2] UI 境界が文字列ベースで、同期エラーが 40 箇所で握り潰されている

- 規模: `.ame` の action 512 種、`handle_action` の match 425 アーム、`set_binding` 205 回（ユニーク 91 名）、`sync_bindings()` 呼び出し 52 箇所。
- `let _ = self.sync_bindings()` が 40 箇所。binding 名の typo や型変更があると UI が無言で更新されなくなります。AmeUI は `Err` を返しているのに捨てています。
- 未処理 action の catch-all も無言です（[src/bin/ame_studio/event_handlers.rs](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/src/bin/ame_studio/event_handlers.rs) 末尾）。
- 依頼:
  - 失敗時は `log::error!` し、デバッグビルドでは panic させる。
  - `.ame` の action / binding 宣言と Rust 側の処理を突き合わせる CI テストを追加（現状の 512 action は静的抽出可能）。
  - 可能なら action 名と binding 名を Rust の enum / struct から生成し、文字列を単一の真実にする。

#### K-6 [P2] `ae_effects_pack_v2` 〜 `v30` の番号モジュール

- 23 モジュール・計 4,261 行が追加順の名前で並んでいます（[src/core/mod.rs:141](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/src/core/mod.rs#L141)）。過去レビュー R17 の指摘のままです。
- 依頼: `blur/`, `distort/`, `generate/`, `stylize/` などカテゴリ名へ移す。互換 re-export を一時的に置けば呼び出し側の一括変更は不要。

#### K-7 [P3] 実機依存の検証が CI に入っていない

- テストは Ubuntu のみ。macOS ジョブは `.app`/DMG のビルドだけでテストを実行しません（[.github/workflows/ci.yml](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/.github/workflows/ci.yml)）。
- Metal、Hiragino などのフォント解決、音声デバイス、GPU パリティは実機でしか壊れない領域です。
- 依頼: macOS でも最低 `cargo test --features ame --lib` を実行。GPU 依存テストは `--ignored` か別ジョブに分離して定期実行する。

#### K-8 [P3] 「ゼロ unwrap」規約と実装の乖離

- 規約は core/ui の `unwrap`/`expect` を禁止（[docs/development/ARCHITECTURE_GUIDELINES.md](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/docs/development/ARCHITECTURE_GUIDELINES.md) 7.1）ですが、production コードにも残っています。
  - `keyframe/eval.rs` は空チェック後に `last().unwrap()`（[src/core/keyframe/eval.rs:159](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/src/core/keyframe/eval.rs#L159)）で安全ですが規約違反。
  - `gltf_loader.rs` の 15 件は `chunks_exact` と長さ検査で守られており実害は低い。
  - `renderer.rs` の `expect` は内部不変条件。
- 依頼: 規約を「外部入力境界では禁止、内部不変条件は理由コメント付きで許可」に改訂するか、core に `#![warn(clippy::unwrap_used)]` を入れて `#[expect(..., reason)]` で例外化する。現状は規約が守られているか誰も検証できない。

#### K-9 [P1/CI] 現行 stable の clippy で 9 件失敗

- `cargo clippy --features ame --bin kagari-studio -- -D warnings` で失敗:
  - `chunks_exact` を `as_chunks` へ（`gltf_loader.rs` 5 件）
  - 引数過多（`compute_pipeline_stub.rs:102`, `software_renderer/composite/blend_modes.rs:28`）
  - `Default::default()` 後のフィールド代入（`image_cache.rs:329`）
  - 複雑型（`autosave/manager.rs:30`）
- CI は `dtolnay/rust-toolchain@stable` を固定していないため、stable 更新で落ちる構造です。
- 依頼: 9 件を修正し、`rust-toolchain.toml` でツールチェーンを固定するか、CI の stable 更新を意図的に受ける運用にする。

---

## 追加調査（2026-10-25 10:55）: 機能ギャップとコード量による判定

「動くか」ではなく「何が足りないか」「その機能に対してコード量が釣り合っているか」で見直した結果です。

### 判定の要点

1. **AmeUI は「言語」に 3 割、描画に 1 割**。言語フロントエンド（lang.rs / parser / lower / eval）が 11,953 行で本番コードの 35% を占め、widget 描画は 4,146 行、レイアウトは 229 行です。DSL の作り込みに対して、描画・レイアウトの機能は薄いままです。
2. **AmeUI のテストは全体の 16% だが、最大の parser.rs（4,424 行）と lower.rs（2,498 行）はファイル内テスト 0**。A-1 の `tone` 回帰は「文法の主要ファイルにテストがない」ことの直接の帰結です。
3. **Kagari の機能表は 38 項目中 Done 12 / Partial 25 / Missing 1**。完全欠落は Team collaboration のみですが、Preview/Render アーキテクチャ、実映像ワークフロー、Vector/Text 制作、3D 制作など主要領域が Partial のままです。
4. **Kagari の GPU プレビューは 137 種のエフェクトのうち 4 種のみ**。さらに有効エフェクトが 2 個以上で即 CPU フォールバックします（[src/core/render_capability.rs:84](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/src/core/render_capability.rs#L84)）。
5. **Kagari には「名前が大きいのに実装が小さい」モジュールがある**。Rive ランタイム 44 行（`.riv` を読まない）、JIT コンパイラ 81 行（コード生成なし）、OpenColorIO 171 行（`.cube` LUT サブセット）など。ドキュメントの ✅ 表記と実装が一致していません。
6. **Kagari の UI は全体の約半分（110,950 行）で、テストは 3,680 行（3.3%）**。コアのテスト密度（13.2%）と比べて極端に薄いです。

### コード量の内訳

計測方法: `src/**/*.rs` の行数。本番/テストはファイル末尾のトップレベル `#[cfg(test)]` で分割（テスト専用ファイルは全体をテストとして計上）。

**AmeUI**

| 区分 | 行数 | 補足 |
|---|---:|---|
| `src` 合計 | 39,943 | |
| 本番コード | 34,035 | |
| テスト（src 内 + `widgets/tests.rs`） | 5,908 | 14.8% |
| `tests/` | 396 | 統合テスト |
| 言語フロントエンド計 | 11,953 | `lang.rs` 4,285 / `parser.rs` 4,424 / `lower.rs` 2,498 / `eval.rs` 746 |
| `widgets.rs` | 4,288 | 本番。残りはテスト |
| `widgets/render.rs` | 4,146 | 全ウィジェットの描画 |
| `layout.rs` | 229 | Taffy のラッパ |
| `core/window.rs` | 3,574 | surface / イベント / a11y / メニュー / トレイ |

**Kagari**

| 区分 | 行数 | テスト | 補足 |
|---|---:|---:|---|
| `src` 合計 | 224,043 | 18,603 | |
| `core` | 112,811 | 14,923 (13.2%) | エフェクト・レンダラ・タイムライン |
| `legacy_egui` | 75,539 | 3,405 (4.5%) | 旧 UI |
| `app_state` | 3,413 | 13 (0.4%) | 旧 UI 状態 |
| `bin`（新 UI 含む） | 31,998 | 262 (0.8%) | `ame_studio` |
| `tests/` | — | 4,550 | 統合・受け入れ |
| UI 計（legacy + app_state + bin） | 110,950 | 3,680 (3.3%) | 全体の 49.5% |
| `.ame` | 4,099（37 ファイル） | — | 新 UI の宣言 |

- `EffectType` のバリアント数: **137**（[src/core/timeline/effects.rs:17](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/src/core/timeline/effects.rs#L17)）
- GPU プレビュー対応: **4 種**（ColorTint / Levels / LensFlare(link なし) / Invert(alpha 反転なし)）
- `AfterEffectsStudio`: **154 フィールド**（[src/bin/ame_studio.rs:51](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/src/bin/ame_studio.rs#L51)）

### 機能の不足

**AmeUI: roadmap 16 領域すべて Partial**（[docs/roadmap-status.md:11-26](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/docs/roadmap-status.md#L11-L26)）。1.0 の受け入れに効く未実装:

- Reactive: `App::view()` が毎回フルツリー再構築、変更 1 ノードで全 widget scene を再記録
- GPU: zero-copy texture、canvas-only scene submission、GPU timestamp profiling、video 連携
- Layout: baseline alignment、Grid named placement、breakpoint、自動 intrinsic sizing
- Scrolling: variable-height virtualization、scroll anchoring
- Text/IME: 各 OS のネイティブ IME・clipboard 実機検証、blinking caret
- Pointer: OS-level pointer capture、per-finger raw event、cross-window drag/drop
- Advanced widgets: ネイティブ MultiSplitPane、column resizing、popovers、tab 状態保持、table/tree の a11y セマンティクス
- OS: マルチウィンドウ、parent modal、動的トレイ、通知、Android 実機起動、Linux GTK メニュー
- i18n: 複数形、RTL、locale negotiation、font fallback
- DSL/LSP: 名前付き複数スロット、rename、incremental sync
- Performance: dirty-region rendering / presentation、アイドル電力・持続メモリ計測

**Kagari: 機能表 38 項目中 Done 12 / Partial 25 / Missing 1**（[docs/ae_feature_gap_matrix.md](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/docs/ae_feature_gap_matrix.md)）。特に不足が大きい領域:

- Preview/Render アーキテクチャ（GPU 対応範囲、実時間パリティ）
- 実映像ワークフロー（footage のトリム・解像度・可変フレームレート）
- Vector/Text 制作（本格的な shape/text authoring）
- 3D 制作（scene object authoring、カメラ・ライトの制作 UI）
- Workspace の dock topology
- Roto/Paint の時間方向品質、Audio の補正・インターチェンジ
- Team collaboration（唯一の Missing）

### 追加の指摘

#### A-9 [P2] 言語フロントエンドが巨大かつテスト 0

- `parser.rs` 4,424 行・`lower.rs` 2,498 行にファイル内テストがありません。A-1 の `tone` / 診断文の破損がテストで止まらなかったのはこのためです。
- 依頼: `.ame` のスナップショットテスト（正常系）と診断メッセージのゴールデンテスト（異常系）を追加。parser を token / expression / widget 宣言に分割する。

#### A-10 [P2] roadmap が「未実装リスト」のままで、1.0 の約束が不明

- 16 領域すべて Partial で、Done/Missing の区別がありません。何が 1.0 の必須で、何が対象外かが読み取れません。
- 依頼: 各領域に「1.0 必須 / 対象外 / post-1.0」を明記し、必須項目だけをテストで固定する。特に dirty-region、variable-height virtualization、multi-window、RTL、screen-reader 実機確認は「Partial」のまま出荷すると約束違反になりやすい項目です。

#### A-11 [P3] 言語 11,953 行 vs レイアウト 229 行の非対称

- `.ame` の表現力は厚いのに、レイアウトは Taffy の薄いラッパで baseline alignment や named grid がありません。
- 依頼: 言語拡張のロードマップより先に、描画・レイアウトの未実装を埋める順序を明文化する。新構文を増やすほど、描画側の追いつきコストが増えます。

#### A-12 [P3] ドキュメントの数値・記法ドリフト

- 冒頭の「39,884 行」は現行 39,943 行。文法仕様は `tone` を裸の `primary | secondary | destructive` と定義し（[docs/ame-language.md:172](file:///Users/dev/Desktop/AI-SLOP-Family/AmeUI/docs/ame-language.md#L172)）、examples もその記法なのに、parser は式として解釈しています（A-1）。
- 依頼: 行数・スキーマ名・example の整合を CI で検査する（例: `amec check examples/*.ame` と schema 名の一致テスト）。仕様・実装・example のどれを正とするかをコミット単位で揃える。

#### K-10 [P1] GPU プレビューの対応範囲が機能名と釣り合っていない

- `gpu_preview_effect_supported` の許可リストは 4 種のみ（[src/core/effect_plugin/adapter.rs:304](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/src/core/effect_plugin/adapter.rs#L304)）。加えて有効エフェクトが 2 個以上なら即 CPU（[src/core/render_capability.rs:84](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/src/core/render_capability.rs#L84)）。
- 実質「1 エフェクトだけ GPU」。ところが UI / ドキュメントは「GPU preview」を前面に出しており、ユーザーは GPU で動いていると誤解します。
- 依頼: (a) GPU 実装を増やす、(b) UI に「CPU preview」バッジとフォールバック理由を出す、(c) エフェクトごとに GPU/CPU パリティテストを追加する。`software_preview_required` の分岐（puppet pin、mask expansion、layer style、blend mode、>1 effect）はテストで固定する。

#### K-11 [P2] 「名前が大きい小実装」モジュール

| モジュール | 本番行数 | 実態 |
|---|---:|---|
| [rive_runtime.rs](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/src/core/rive_runtime.rs#L13) | 44 | `.riv` を読まず、`is_hovered` / `click_trigger` で Idle/Hover/Click を返すだけ。「Rive State Machine Runtime Engine」は過大 |
| [jit_vfx_compiler.rs](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/src/core/jit_vfx_compiler.rs#L2) | 81 | バイトコードのスタック評価器。コード生成がなく「JIT」は誤称 |
| [ocio_color.rs](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/src/core/ocio_color.rs#L99) | 171 | `config.ocio` から `.cube` を探すサブセット + 固定 3×3 行列。一般の OCIO config は実行不可 |
| `icc_color_engine.rs` | 93 | 限定的な変換 |
| `hdr_dither.rs` | 72 | ディザのみ |
| `openfx_bridge/*` | 537 | ホスト ABI の探索・プロパティまで。描画統合は未了（docs 自身も「進行中」） |

- 依頼: 実装範囲に名前を合わせる（例: `rive_state_machine_stub`、`bytecode_vfx_evaluator`、`ocio_lut_subset`）。実験扱いのものは公開 API から外し、`docs/KAGARI_SYSTEM_REFERENCE.md` の表現を「対応」ではなく「サブセット / 実験」に直す。

#### K-12 [P2] 機能表とシステムリファレンスの不一致

- 機能表は Done 12 / Partial 25 / Missing 1 なのに、[KAGARI_SYSTEM_REFERENCE.md:172](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/docs/KAGARI_SYSTEM_REFERENCE.md#L172) は MLT 出力を「✅ 完全」、OpenFX を「✅ ホストABI実装」と表記しています。
- 実際の MLT は `export.rs` 285 行で、モジュール自身が「transforms は表現できない」と明記しています（[src/core/mlt_export.rs:1-7](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/src/core/mlt_export.rs#L1-L7)）。
- 依頼: リファレンスの ✅ を機能表と同期し、各 ✅ にテスト名を紐づける。表記の正はどちらか 1 つに決める。

#### K-13 [P2] UI のコード量とテストの非対称

- UI 110,950 行に対して in-file テスト 3,680 行（3.3%）。`core` は 112,811 行に対して 14,923 行（13.2%）。
- 新 UI の `bin` は 31,998 行でテスト 262 行。action 512 種を文字列で処理しているのに、その対応表を検証するテストがありません（K-5）。
- 依頼: K-3 の lib 化と同時に、action 処理と `sync_bindings` を純関数へ寄せ、action/binding のテーブルテストを追加する。

#### K-14 [P3] 154 フィールドの god object

- [src/bin/ame_studio.rs:51](file:///Users/dev/Desktop/AI-SLOP-Family/Kagari/src/bin/ame_studio.rs#L51) の `AfterEffectsStudio` は 154 フィールド。テスト時に構築できず、状態の所有権も不明瞭です。
- 依頼: Project / Playback / Selection / Preview / Settings の 5 構造体に分割する（K-4 の `sync_bindings` 分割と同時に行うと効果的）。

---

## 横断的な依頼

1. **AmeUI を先に緑へ。** Kagari は path 依存なので、AmeUI のテスト/clippy/fmt 失敗が Kagari の変更作業を止めます。最低 `cargo fmt --all && cargo clippy --all-targets -- -D warnings && cargo test --all-targets` を通してから Kagari へ。
2. **「規約」と「現状」を分ける。** Kagari の 500 行・ゼロ unwrap は意図としては良いですが、現状と乖離しており、レビュー時に毎回同じ指摘が出ます。守る／改訂するを決めて、機械的に検査できるものは CI にしてください。
3. **ホットパスの回帰テストを追加。** K-2 は「レイヤー 1,000・キーフレーム 10,000 で Moved 1 回の処理時間と確保回数」を計測するベンチがあると再発を防げます。A-5 も同様に binding 更新のベンチがあると判断できます。
4. **UI の自動テストを増やす。** Kagari は UI 110,950 行に対して in-file テスト 3,680 行（3.3%）、新 UI は 262 行のみです。K-3 の lib 化と K-5 の action/binding 突き合わせテストは、ここを一気に改善できます。
5. **「対応済み」の定義をテストに置く。** AmeUI の roadmap は 16/16 Partial、Kagari の機能表は 25/38 Partial です。Partial のまま ✅ と書かれている箇所（K-12）や、名前だけ大きいモジュール（K-11）は、テスト名と紐づかない限り「対応」と呼ばない運用にしてください。

---

## 優先順位

| 優先 | 項目 | 理由 |
|---|---|---|
| 1 | A-1, A-2 | 現在の CI が赤。他の作業の土台 |
| 2 | A-3, K-1 | 診断 1 件でアプリが落ちる経路を塞ぐ |
| 3 | K-9 | stable 更新で CI が落ちる。ツールチェーン固定も同時に |
| 4 | K-2, K-10 | 新 UI の操作時フレーム時間と、GPU プレビューの実態 |
| 5 | K-3, K-4, K-5, K-13, K-14 | 二重実装と god object。中長期の保守コスト |
| 6 | A-4, A-5, A-9, A-10, K-6, A-6 | 分割・性能・テスト・機能表の整理 |
| 7 | K-11, K-12, A-11, A-12, A-7, A-8, K-7, K-8 | ドキュメントと実装の整合、検証体制 |

---

## 再現コマンド

```bash
# AmeUI（/Users/dev/Desktop/AI-SLOP-Family/AmeUI）
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo test --lib button_tone_and_density_are_part_of_the_ame_presentation_language
cargo test --lib horizontal_columns_shrink_to_the_desktop_viewport_without_changing_row_height

# Kagari（/Users/dev/Desktop/AI-SLOP-Family/Kagari）
cargo check --features ame --bin kagari-studio
cargo clippy --features ame --bin kagari-studio -- -D warnings

# コード量・機能ギャップの確認（追加調査）
# AmeUI
grep -c '^' AmeUI/src/lang/parser.rs AmeUI/src/lang/lower.rs
grep -c '^' AmeUI/src/widgets.rs AmeUI/src/widgets/render.rs AmeUI/src/layout.rs
# Kagari
grep -n 'pub fn gpu_preview_effect_supported' -A 45 Kagari/src/core/effect_plugin/adapter.rs
grep -c '^' Kagari/src/core/rive_runtime.rs Kagari/src/core/jit_vfx_compiler.rs Kagari/src/core/ocio_color.rs
grep -c '✅\|🟡\|🔴' Kagari/docs/ae_feature_gap_matrix.md
```

> 注: 2026-10-25 10:49 時点の実行結果と、同日 10:55 時点のコード量計測です。作業ツリーが同時編集されているため、上記は修正済みになっている可能性があります。

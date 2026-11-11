---
name: ameui-guide
description: AmeUI (AI-SLOP-FamilyのコアUIフレームワーク) の機能解説、何ができるのか、リクエスト/不具合報告の記載ルール、および開発・検証フローを提供するガイドスキル。HirariやKagariなどファミリープロジェクトからAmeUIを利用・機能要望する際にも使用。
---

# AmeUI 総合利用・開発ガイド

AmeUI（`ame-ui`）は、AI-SLOP-Family（Hirari、Kagari、Moufu等）の中核を担う、Rust製の高パフォーマンス・クロスプラットフォーム宣言的GUIフレームワークです。

---

## 1. AmeUI は何ができるのか？（コア機能一覧）

### ① 高性能レンダリング＆テキストエンジン
- **GPU レンダリング**: Vello（wgpu / WGSL）によるリッチで滑らかな2Dベクター描画。Retained display list による静的ブランチの差分再利用。
- **次世代テキストパイプライン**: Parley 0.12 + HarfRust による高度なテキストシェーピング。Fontique によるゼロコピーフォント解析、ICU4X 準拠の CJK（日本語・中国語）禁則処理・双方向テキスト対応。
- **高DPI & ピクセルグリッドスナップ**: Retina / 4K / 8K ディスプレイでのフォント・ボーダーの完全なシャープ化。

### ② 豊富なプロフェッショナル向け標準ウィジェット
- **基本コントロール**: `Button` (Primary/Secondary/Destructive/Ghost/Icon), `TextField`, `TextArea` (IMEプレエディット・ソフトラップ・ブロック選択・Undo/Redo対応), `Checkbox`, `Slider`, `Select`, `Stepper`, `Badge`
- **クリエイティブ / プロ向けコントロール**:
  - `TimelineView`: 映像・DAW・アニメーション向けルーラー＆トラック。秒単位 / BPM・拍子小節（Beat/Bar）軸、制御可能ズーム/パン、マーカー追加/削除、ヘッダーインデント対応。
  - `GradientPicker`: マルチストップ（2〜32ストップ）、角度、色補間対応。
  - `CurveEditor`: ベジェ/イージング曲線制御（端点固定・2〜128制御点）。
  - `ColorPicker`: SV矩形・色相スライダー・RGB/HEX入力。
  - `CommandPalette`: クエリ検索、履歴（最近32件優先ランキング）、ファジーマッチング。
  - `DiffView`: unified / side-by-side コード差分表示。
  - `FontPicker`: システムフォント列挙・プレビュー。
- **レイアウト・コンテナ**:
  - `VStack`, `HStack`, `ZStack`, `Grid`, `AdaptiveGrid`, `Wrap`, `Center`, `Frame`, `RelativeFrame`, `LayoutLimits`, `Padding`, `Grow`, `Aligned`
  - `ScrollView`, `HorizontalScrollView`, `SyncScroll`
  - `VirtualList`: 何万行ものデータを数ノード分のみメモリ展開・高速スクロール。
  - `SplitPane`: アニメーション付き可動分割ペイン。

### ③ 宣言的 DSL `.ame` 言語 & 複数言語バインディング
- **`.ame` 言語**: 型安全な状態バインディング（`State<T>`）、リアクティブ式、アニメーション定義（`spring`, `ease_in_out` 等）。
- **マルチホスト対応**:
  - Rust Live API（ネイティブ）
  - JSON ViewTree プロトコル（JSON Schema v65 準拠）
  - Python (`python/`), JavaScript / TypeScript (`javascript/`), Java (`java/`), Go (`go/`)

---

## 2. リクエスト・不具合報告の配置場所とルール

AmeUI に対する新しい機能要望、ウィジェット追加、バグ報告は **リポジトリ内の `リクエスト.md`** に集約して管理しています。

### 📄 リクエストファイルの場所
- **プライマリ（正本）**: `/Users/dev/Desktop/AI-SLOP-Family/AmeUI/リクエスト.md`
- ※ AI-SLOP-Family 全体の横断課題は `/Users/dev/Desktop/AI-SLOP-Family/リクエスト.md` にもありますが、AmeUI 固有の課題は本リポジトリ内の `リクエスト.md` に記載します。

### ✍️ リクエストの記載フォーマット
`リクエスト.md` の末尾または未完了リクエスト表に以下のフォーマットで追記します：

```markdown
| 優先度 | ID | 内容 |
|---|---|---|
| P0/P1/P2/P3 | REQ-XXX | 具体的な要望内容（期待される挙動、対象プラットフォーム、関連するAPIなど） |
```

- **P0 (緊急/ブロッカー)**: ファミリープロジェクト（Hirari/Kagari等）の開発が止まる不具合、ビルド破損。
- **P1 (高優先)**: 次期リリースで必須の機能追加、コア機能の重大な欠損。
- **P2 (中優先)**: コード分割、リファクタリング、CI高速化、一般的なUIコントロール追加。
- **P3 (低優先/改善)**: ドキュメント修正、サンプルのリフレッシュ、微小なクリーンアップ。

---

## 3. 開発・検証フロー（Macストレージ保護・Linux CI連携）

AmeUI では Mac ローカルのストレージ消費（`target/` の肥大化）を防ぐため、**Linux ビルドサーバー（aislopbox）**を活用した高速ビルド・テスト運用を徹底しています。

1. **コード変更後、Linux リモートへ送信**:
   ```bash
   git push linux main
   ```
2. **CI ログとテスト結果の即時確認**:
   ```bash
   ssh aislopbox@192.168.0.21 "tail -n 25 ~/ci-logs/ameui.log"
   ```
   - 280件以上のユニットテストが約2〜3秒で実行され、`UNIT TEST OK` が確認されます。
3. **ファイル行数ルール**:
   - 保守性と可読性向上のため、**「1ファイル最大800行程度」** を目安にモジュール分割を行います。


# AmeUIコードベース案内

このページは、AmeUIの実装がどこにあり、機能を直すときにどこから追えばよいかを示す地図です。**AmeUI本体の実装は`src/`が基準**です。`examples/`は利用例、`docs/`は仕様・設計・進捗、`schemas/`は外部ホストと共有するJSON形式を置く場所です。

## 全体の流れ

```mermaid
flowchart LR
    Ame[".ameソース"] --> Parser["src/lang/parser*"]
    Parser --> AST["src/lang/ast.rs"]
    AST --> Lower["src/lang/lower*"]
    RustView["Rust view! / View API"] --> View["src/view*"]
    Lower --> View
    View --> Tree["ViewTree"]
    Tree --> Widgets["src/widgets*"]
    Widgets --> Layout["src/layout.rs / Taffy"]
    Widgets --> Scene["Vello Scene"]
    Window["src/core/window*"] --> Widgets
    Window --> App["src/app.rs / App"]
    Scene --> GPU["wgpu surface"]
```

`.ame`とRustの`View`は別々の描画系ではありません。`.ame`をパースしてViewへLoweringし、両方とも同じViewTree、レイアウト、ウィジェット描画、ウィンドウランタイムへ進みます。ViewTreeはホスト間で共有する境界形式でもあります。

## `src/`の配置

| 場所 | 役割 | ここを読む・変更する場面 |
| --- | --- | --- |
| `src/lib.rs` | ライブラリの公開モジュールと再公開API | AmeUI利用者に見えるRust APIを確認するとき |
| `src/app.rs`と`src/app/` | `app.rs`は`App` traitと起動関数。`app/canvas.rs`はGPU Canvas context・textureとCanvas向けpointer／scroll／gesture／keyboard eventの公開型。`app/metrics.rs`はFrame・CPU側cacheの指標と入力待ち・frame work・present overheadの残差計算。`app/window_manager.rs`は複数窓のopen／close／message requestと窓一覧・focused窓のsnapshot。`app/window_config.rs`はnative window設定、placement、menu、trayの公開型とaccelerator変換 | アプリtrait、Canvas統合、複数窓の管理、native window／menu／tray設定、クリック遅延の調査をするとき |
| `src/view.rs` | Viewの公開構築API、Viewの組み合わせとViewTree組み立て入口 | 新しいView APIや構築フローを追加するとき |
| `src/view/description.rs` | 宣言的な`View` enumとView合成・レイアウト指定のメソッド群。`action_area`は子の既存矩形を変えずにクリック／フォーカス領域とアクセシブル名を加え、カード面を描く`action_card`とは用途を分ける | Rustの画面記述APIやView合成を変更するとき |
| `src/view/kind.rs` | Rust・`.ame`・外部ホストで共有するシリアライズ済みノード種別`ViewKind` | ViewTreeの共有ノード仕様を追加・変更するとき |
| `src/view/spec.rs` | レイアウト、モーション、キー、テキスト、ドロップ、マテリアル等の共有値型 | View構築・ViewTreeで使う設定型を追加するとき |
| `src/view/model.rs` | シリアライズ対象のViewNode/ViewTree、アクセシビリティ情報、ツリー差分型 | ツリー境界データや差分記録型を変更するとき |
| `src/view/builder.rs` | Rustの`View`記述を構造的ID付き`ViewNode`へLoweringし、操作コールバックを登録 | Viewのビルド、キーの割り当て、イベント登録を追うとき |
| `src/view/tree.rs`、`src/view/tree/validation.rs` | `tree.rs`はversion検査、比較・差分、ノード検索、action参照、依存State検索。`tree/validation.rs`はID／identity／選択キー、portal、scroll sync、ノード制限、ViewKindの構造整合性を検証 | 不正なホストツリー、再描画差分、イベント対象の参照を追うとき |
| `src/view/macros.rs` | `view!` / `clone!` 宣言マクロ | Rustマクロの文法・展開を直すとき |
| `src/view/` | ViewのBuilder、コントロール、便利関数、修飾子、ツリー検証。`View::keyed_zstack`は画面追加・並べ替え時もStableKeyで子のIDを保つ。可変高VirtualListは`with_virtual_row_heights_revision`で安定フレームの全件比較を省略できる | `view.rs`の機能別実装を追うとき |
| `src/widgets.rs` | `WidgetRenderer`の共有状態と入力状態の入口。`TEXT_LINE_HEIGHT_FACTOR`を計測・描画・IME位置で共有する。文字計測・テキスト画像・ベースラインの予算管理は`configuration.rs`、フレーム描画は`frame.rs`、描画経路は`render/`に分けている | Renderer全体の状態やモジュール境界を追うとき |
| `src/widgets/configuration.rs` | Rendererの公開設定API、フォント・方向変更時のキャッシュ無効化、現在のテーマ・フォント・方向に一致するMarkdownキーだけを残すツリー外キャッシュ整理。ツリー上の通常テキストは借用参照で照合し、計測キャッシュはFIFOとバイト予算で管理 | 設定変更で表示が更新されない、またはキャッシュが増え続けるとき |
| `src/widgets/render/measurement.rs` | 通常／折返しテキストの計測、制約変更後の再計測、実グリフのラスタ bounds 診断、テキストベースライン計算とLRUキャッシュ | 文字幅・折返し・描画時の文字クリップ・ベースライン配置を調べるとき |
| `src/widgets/interaction_state.rs` | ボタン・入力・分割・ドラッグ等のフレーム内当たり判定状態 | 操作状態の保持形式や座標値を追うとき |
| `src/widgets/inspector_state.rs` | Inspectorが計測した要素矩形・描画矩形・クリップ情報 | Inspectorの選択要素診断データを追うとき |
| `src/widgets/text_state.rs` | Markdown文字列化、テキスト入力・画像・シーンキャッシュの記録型 | テキスト描画の保持データを追うとき |
| `src/widgets/frame.rs` | ViewTree検証後のフレーム描画、レイアウト更新、仮想リスト範囲と可変行高メトリクスの準備。行追加・削除・行高変更時は安定キーで先頭表示行を保ち、キーが消えた場合は旧インデックスをクランプして使う。ここで得たメトリクスは`render/layout.rs`で再利用 | 描画前のレイアウト更新やフレーム経路を追うとき |
| `src/widgets/render.rs` | ViewTreeからレイアウト・描画シーンを組み立てるフレーム経路 | Viewを画面へ描く順番や変形処理を追うとき |
| `src/widgets/render/` | `layout.rs`はTaffyツリー構築の振り分けとレスポンシブ枝の選択、`layout/containers.rs`はFlex・Grid・Conditionalコンテナの構築、`layout/sizing.rs`はFrame・RelativeFrame・Padding・LayoutLimits等のサイズ制約と余白、`layout/wrappers.rs`はPositioned・Offset・Overlay・Portalの配置、`layout/leaves.rs`はテキスト・ボタン・入力欄などリーフ要素の寸法、`layout/minimum.rs`はSplitPane子孫のコントロール内在最小寸法、`layout/virtualized.rs`は可変高リスト・仮想グリッドの描画ウィンドウ配置、`measurement.rs`はシェイピング計測・ベースライン・ラスタ診断、`node_paint.rs`はノード描画と子ノード巡回の振り分け、`node_paint/interaction_metadata.rs`はコンテナ上のHover・Focus・DnD・Tooltip・Toast・Selection操作領域登録、`node_paint/button.rs`はButtonの状態・テーマ・アイコン・ツールチップ描画、`node_paint/controls.rs`はCheckbox・Switchの状態別描画と操作領域、`node_paint/text_input.rs`はTextField・TextAreaの選択・スクロール・IME・キャレット描画、`node_paint/select.rs`はSelectの表示と操作領域登録、`node_paint/image.rs`はSVG・画像・非同期アセット画像、`node_paint/canvas.rs`はCanvasのクリップとペイント呼び出し、`node_paint/progress_slider.rs`はProgressBar・Spinner・Slider、`node_paint/drop_target.rs`はドラッグ種類・受け入れ判定とドロップ候補位置（通常描画で一時boundsやclip配列を複製しない）、`node_paint/drop_preview.rs`はOutline・Highlight・Ghost・Dock・InsertionMarkerの描画形状、`node_paint/material.rs`はMaterialパネル・GPUぼかし影・角度付き、粗さ／虹彩付き縁取り、`text.rs`は文字・Markdownと上限付き物理ピクセルラスタライズ、`overlays.rs`はPortal・Tooltip・ドラッグ中プレビュー、`render/inspector.rs`は文字の視覚中心とオーバーフロー診断 | 特定の見た目、文字、配置を直すとき |
| `src/widgets/interactions.rs`と`src/widgets/interactions/` | `focus.rs`はモーダルとアクセシビリティを含むフォーカス管理、動的ツリーからフォーカス対象が消えた場合は次の生存項目へ引き継ぐ。`hover.rs`はポインター／キーボードフォーカスでのツールチップとホバーアニメーション、`drag.rs`はポインター／ファイル／キーボードのドラッグ状態とドロップ解決、`controls.rs`はスライダーと分割ペインの操作、`selection.rs`は選択行のTab・矢印キー移動とホスト向け単一／複数選択値の生成。親ファイルは共通の当たり判定クエリを保持 | Tab循環やクリック、ドラッグ後の挙動を直すとき |
| `src/widgets/animation.rs` | イージング曲線と、位置・サイズ・余白・不透明度・分割ペインの補間状態 | 描画アニメーションの時間補間を直すとき |
| `src/widgets/scroll.rs` | ScrollViewの状態・計測 bounds、フォーカス中の領域を優先するPageUp／PageDown（未フォーカス時はポインター位置）、スクロールバーつまみの幾何／ドラッグ／トラックのページ移動、同期グループ収集、タッチ・慣性・端のオートスクロール | 通常の画面スクロールやタイムライン等の複数領域同期を直すとき |
| `src/widgets/menu.rs` | Select／ContextMenuの開閉、キーボード移動、項目選択 | ポップアップメニューの操作を直すとき |
| `src/widgets/hit_test.rs` | 入力位置と操作対象の照合 | 見た目とクリック領域がずれるとき |
| `src/widgets/text_edit.rs`、`src/widgets/text_edit/cursor.rs`、`src/widgets/text_edit/selection.rs`、`src/widgets/text_edit/state.rs` | `text_edit.rs`は編集・IMEイベント、`cursor.rs`は文字境界とカーソル計算、`selection.rs`はポインター選択とコピー用テキスト取得、`state.rs`は編集状態とUndo履歴 | 入力・選択・IME・テキストUndoを追うとき |
| `src/widgets/text_edit/state.rs` | エディタ状態、外部値との同期、サイズ制限付きUndo/Redo履歴 | 入力欄の状態や履歴寿命を直すとき |
| `src/widgets/text_edit/cursor.rs` | Grapheme単位のカーソル移動、選択範囲、IME合成位置 | 日本語・絵文字・選択範囲の境界を直すとき |
| `src/widgets/assets.rs` | ViewTree内アセットの収集、保持シーンのキャッシュ対象選別、共有画像デコードワーカー、保留キューの件数／バイト上限、デコード結果キャッシュ。待機登録と空き枠通知を同期 | 画像やSVGが読み込まれない／更新されないとき |
| `src/widgets/accessibility.rs` | AccessKitのツリーと操作。`Tooltip`説明文の継承、Statusのライブリージョン、Rust/`.ame`のTableと`.ame Tree`の階層レベル・選択・展開状態を通知。`.ame`の名前・説明は状態テンプレートに対応 | スクリーンリーダーやアクセシビリティを直すとき |
| `src/widgets/bounds.rs`、`src/widgets/inspector_helpers.rs`、`src/widgets/inspector_overlay.rs` | コンパイル対象のInspector実装。診断ノードの余白・中心座標・選択・再描画Flash・診断オーバーレイ描画 | Inspectorの診断表示を直すとき |
| `src/widgets/inspector.rs`、`src/widgets/inspector/geometry.rs`、`src/widgets/inspector/metrics.rs`、`src/widgets/inspector/overlay.rs`、`src/widgets/inspector_state.rs` | **未コンパイルの孤立アイランド**(`mod`参照なし)。配線は試みたが現行APIとの乖離が大きく戻されている。削除は`リクエスト.md`の「未マージ機能の孤立ファイル群」の扱いに従い、個別に判断すること | 未マージInspector実装の参照時のみ |
| `src/widgets/render/node_paint/material.rs` | Materialの半透明パネル、Bloom光彩、Neumorphic影、輪郭ハイライトのVello描画 | Materialのプリセット効果や描画命令を直すとき |
| `src/widgets/tests.rs` | コンパイル対象の回帰テスト群(~290件) | ウィジェットの挙動を修正し、対応する回帰テストを探すとき |
| `src/widgets/tests/` | 現行APIに移植できた孤立テスト群は復活済み（`tests.rs`から`tests/interactions.rs`経由で`interactions/{selection,interaction_basics}.rs`を配線、528本中の一部を実行）。残りの未移植島（`interaction_basics`以外の`interactions/accessibility.rs`・`animation.rs`・`drag_drop.rs`・`focus.rs`・`overlay_focus.rs`・`scrolling.rs`、`layout/`・`assets.rs`・`inspector.rs`・`rendering_controls.rs`・`text_edit.rs`）はspring easing・FocusPolicy・RichTextBuilder・`ContextMenuPanelBounds`・`TEXT_LINE_HEIGHT_FACTOR`・`View::radio_button`等の未マージ／撤去機能をテストしており、配線試行は73エラー規模で差し戻した。`interactions/selection.rs`のshift-anchor挙動は実装側（`src/widgets/focus.rs`の`seed_selection_anchor_for_shift`）を現行APIに合わせて修正済み | 未マージ機能の回帰テスト参照時のみ。`mod`未接続の島にテストを足しても実行されない点に注意 |
| `src/core/engine.rs` | GPU・Vello描画基盤 | デバイス、サーフェス、フレーム描画を追うとき |
| `src/core/window.rs` | 1ウィンドウ分の`AmeApplication`と`WindowRuntimeState`、共通操作（アクセシビリティ操作を含む）の実装入口 | OSイベントの結果がWidgetRenderer・ActionRegistry・Appへどう届くか追うとき |
| `src/core/window/app_handler.rs` | `winit::ApplicationHandler`実装。イベントループの待機、再描画、ネイティブイベントの受け口 | OSイベントを受けた直後の分岐や再描画予約を追うとき |
| `src/core/window/event_loop.rs` | `run`、複数ウィンドウ起動、アプリ生成、共有`StateContext`とイベントプロキシの初期化 | アプリ起動・複数窓の構成を追うとき |
| `src/core/window/input.rs` | 入力イベントのAmeEvent変換、フォーカス・IMEカーソル同期、イベント配信とWidget操作。`AME_UI_DIAGNOSTICS=1`では最初のRedrawRequested・surface occlusion・初回present計測も記録 | キー・ポインター・IMEや初回描画・クリック遅延の実行経路を追うとき |
| `src/core/window/config.rs` | OSウィンドウのタイトル、サイズ、配置、装飾、トレイ・ネイティブメニュー設定の同期 | ウィンドウ設定がOSへ反映されないとき |
| `src/core/window/group.rs` | `AmeWindowGroup`の複数窓イベントルーティング、窓間ドラッグ、動的な窓の生成・終了 | 複数ウィンドウ間の状態やD&Dを追うとき |
| `src/core/window/startup.rs` | 初回ウィンドウ生成、起動時検証、OSメニュー・トレイの登録 | 起動時だけ起きる問題を追うとき |
| `src/core/window/clipboard.rs` | OSクリップボード実装とプラットフォーム非対応時の振る舞い | コピー・切り取り・貼り付けを追うとき |
| `src/core/window/geometry.rs` | リサイズ間引き、描画失敗時のフレーム、座標・トレイ設定の検証など共有ヘルパー | 座標変換やサーフェス復旧の補助処理を追うとき |
| `src/core/window/tests.rs` | OS窓を開かずに走るイベントルーティング・入力・IME・アクセシビリティ操作のテスト | ランタイム境界の回帰テストを探すとき |
| `src/lang.rs` | `.ame`コンパイラ／ランタイムの公開入口。AST・パーサー・値モデル・非同期タスク連携などを接続する | 言語機能の入口を確認するとき |
| `src/lang/value.rs` | `.ame`の実行値、型モデル、レコード経路操作、型検証、数値正規化 | State値や型判定・値変換の挙動を追うとき |
| `src/lang/diagnostic.rs` | 診断メッセージ、ソース行と列の表示、近似候補ヒントの生成 | `.ame`のエラー表示や修正候補を直すとき |
| `src/lang/runtime/tasks.rs` | AmeRuntimeと共通TaskManagerの接続、状態・進捗・型付き結果bindingの反映 | `.ame`画面へ非同期処理の状態を反映するとき |
| `src/lang/tests.rs`、`src/lang/tests/` | 言語ランタイムの回帰テスト。アクセシビリティ、レスポンシブ計測、非同期タスクを個別モジュールに分離 | `.ame`のLoweringやホスト連携テストを探すとき |
| `src/lang/ast.rs` | `.ame`構文を表すAST | 新しい構文ノードを追加するとき |
| `src/lang/parser.rs`、`src/lang/parser/` | Parser本体とトップレベル構文の接続は`parser.rs`。字句解析は`lexer.rs`、式は`expressions.rs`、共通トークン読み取りは`reader.rs`、型・名前・重複検査は`validation.rs`と`analysis.rs`。State・Record・Action・Component・Function・設定・選択モデル・アクセシビリティ・Material・Dock宣言は`declarations.rs`、翻訳とショートカットは各専用ファイル、Widget構文は`parser/widgets/`以下。`ForEach`の可変行高は`structural.rs`で宣言し、`row_heights_revision`をバインディングから受け取る | `.ame`構文やエラー位置を直すとき |
| `src/lang/state_lookup.rs`、`src/lang/state_lookup/` | `state_lookup.rs`はBinding・Record・Action内Stateの解決とLookup実装、`collections.rs`はForEachの絞り込み／並べ替え・Tree表示行・可変行高キャッシュ計算、`virtual_list.rs`は仮想リストのキー検証・ソースID割り当てを担当。行高revisionが安定し選択配列も同一なら、導出ベクターを`Arc`で再利用 | `.ame`のBinding・コレクション表示や再ビルドコストを追うとき |
| `src/lang/lower.rs`、`src/lang/lower/` | ASTをViewやランタイム値へ変換、型・意味検証 | パースできる構文を実際のViewへつなぐとき |
| `src/lang/lower/validation.rs`、`src/lang/lower/validation/` | `validation.rs`はWidget検証の入口と共有コンテキスト、`components.rs`はComponent引数・slot・再帰、`collections.rs`はForEach／VirtualListのRecord型・キー・高さ設定、`data.rs`はTree／TableのRecord列・選択・ソート契約、`controls.rs`はTextField／TextArea／Checkboxの型付き値とアクションを検証 | `.ame`の型・構造エラーやコレクション・入力制約を直すとき |
| `src/lang/eval.rs`、`src/lang/runtime*` | 式評価、実行時のState・Action・アプリ動作 | `.ame`の実行結果やイベントを直すとき |
| `src/lang/codegen.rs` | `.ame`の型情報からTypeScript / Python宣言を生成 | ホスト言語との型連携や`amec codegen`を直すとき |
| `src/lang/ffi.rs` | C ABI | C/C++などから呼ぶ境界を変更するとき |
| `src/bin/amec.rs`、`src/bin/amec/` | CLI、プレビュー計測・検査、SVGベクタスナップショット。計測CLIの引数・各Viewport実行は`measure.rs`、1フレームのレイアウト・画像・動作診断は`measure/frame.rs`、JSONサマリー生成は`measure/summary.rs`、再利用するアサーションは`measure/assertions.rs`、`svg.rs`はペイントされたノードをSVG（設計レビュー・ドキュメント向けのベクタスナップショット）へ書き出し | `amec`コマンドや計測出力を追加するとき |
| `src/bin/amec-lsp.rs`、`src/bin/amec-lsp/refactor.rs` | `amec-lsp.rs`はLSP入出力・文書管理・診断と要求の振り分け、`refactor.rs`は安全な参照検索・リネーム。後者はコンパイラが記録した一意なComponentシンボルだけを扱い、変更後ソースも再コンパイルする。State／Record等の意味的参照解決は未対応 | エディタ補完・診断・定義移動・安全な範囲のリファクタリングを直すとき |
| `src/layout.rs` | Taffyラッパー、AdaptiveGrid・VirtualList等の共通計算。可変高リストの初回表示窓計算と累積サイズ索引もここ | 複数Viewで共有するレイアウト計算を直すとき |
| `src/state.rs`、`src/state/persistence.rs`、`src/event.rs` | Reactive State、OS設定フォルダーへのJSON永続化、型付きUIイベント | 再描画通知・アプリ設定の保存・ホストイベントを直すとき |
| `src/theme.rs` | 色、角丸、文字、余白、密度などのテーマ | 全体のデザイン規則を直すとき |
| `src/platform.rs` | OSごとの入力・ファイル選択・スクロール方針、アプリ独自カーソルの意味型とwinitへの変換 | プラットフォーム差を吸収するとき |
| `src/asset.rs`、`src/image.rs`、`src/svg.rs` | アセット登録、画像デコード、SVGラスタライズ | 画像・SVGの読み込みと描画を追うとき |
| `src/canvas.rs` | Camera2D、座標変換、Canvas幾何 | キャンバス・エディタの座標操作を追加するとき |
| `src/docking.rs`、`src/docking/group.rs`、`src/docking/view.rs` | `docking.rs`は永続レイアウトと単一ワークスペースの移動／分割／閉じる操作、`docking/group.rs`は複数ウィンドウ間転送・空になった窓のライフサイクル、`docking/view.rs`はタブ・再オープン選択・閉じるボタン・分割ペインのViewTree構築 | IDE型ワークスペースの状態／操作や表示を直すとき |
| `src/command.rs`、`src/navigation.rs` | Command Registry、画面履歴スタック。NavigationStackはRoute値とは独立した履歴エントリIDも提供し、同じRouteの再pushやreplaceでもViewキーを衝突させない | メニュー／ショートカットや画面履歴を扱うとき |
| `src/notification.rs`、`src/backup.rs`、`src/search.rs` | `notification.rs`は有界Toastキュー（優先度、最低優先度追放、1秒の重複折りたたみ、toneヒストグラム）、`backup.rs`はバックアップ台帳（in-flight非追放、prune-to-budget、完了/失敗マーク）、`search.rs`は保存済み検索レジストリ（最終利用/優先度ランキング）。いずれも`AmeRuntime`経由で配線 | 通知/履歴/検索の基盤を直すとき |
| `src/form.rs`、`src/clipboard.rs` | `form.rs`はFormState（フィールドバリデータ、item-to-item依存バリデータ、非同期検証トークン、所有辺り前後の再検証）、`clipboard.rs`はシステムクリップボード（テキスト/画像/HTML、macOS・Windows・Linuxの`text/html`経路） | フォーム検証とクリップボードを直すとき |
| `src/selection.rs`、`src/motion.rs` | `selection.rs`は選択モデル（anchor/extent、mode replace/toggle/extend）、`motion.rs`は`motion::spring`による速度保持リターゲットのバネ物理（`AnimationSpec::SpringPhysics`とは別系統、`View`/DSLレベルではなく直接API） | 選択モデルとモーション基盤を直すとき |
| `src/task.rs`、`src/task/executor.rs`、`src/undo.rs` | `task.rs`はTaskの状態・キャンセル・Scopeを管理し、完了済みで外部ハンドルのないキー付きリクエスト登録を次回要求時に整理する。`task/executor.rs`は有界キューとワーカースレッドを担当。Undoは`undo.rs`。`examples/task_search.rs`と`.ame`側に検索・進捗・期限・画面用Scopeの実例 | アプリ共通タスクの状態や実行基盤、編集履歴を直すとき |
| `src/testing.rs`、`src/testing/snapshot.rs` | `testing.rs`はヘッドレス操作ハーネス（リサイズ時も`view_with_state_and_viewport`で現在の論理サイズを渡す）と公開計測型（表示ラベルとアクセシビリティ名は別々に保持）、`testing/snapshot.rs`はPNG保存と画像差分 | ウィンドウを開かず操作・見た目を検証するとき |
| `src/testing/snapshot_tests.rs`、`src/testing/measurement.rs` | **未コンパイルの孤立アイランド**(`mod`参照なし)。66+12件のビジュアル計測・snapshotテストが現行APIへ未移植(`TypographyTokens`/`AnimatedPositionedSpec`等、未マージ機能のテストを含む)。移植は大規模プロジェクトとして保留 | 未マージsnapshotテストの参照時のみ |
| `src/main.rs` | Todoサンプルアプリ | フレームワークAPIの利用例。コア実装場所ではない |

## 機能を変更するときの追い方

### `.ame`に新しい構文を追加

1. `src/lang/ast.rs`に構文表現が必要か決める。
2. `src/lang/parser/`の該当Widgetまたは宣言パーサーで構文を読む。
3. `src/lang/lower/validation.rs`で型・必須値・参照先を検証する。
4. `src/lang/lower/widgets/`などから既存のView APIへ変換する。
5. ViewTree JSONの形を変える場合だけ、`schemas/ame-view-tree.schema.json`とTree検証を合わせて更新する。
6. `docs/ame-language.md`に利用できる構文と制限を書く。

### Rust View／ウィジェットを追加

1. 公開型とViewKindを`src/view.rs`または`src/view/`に加える。
2. Treeの検証・シリアライズ経路を確認する。
3. `src/widgets/render/layout.rs`で必要な寸法を配置し、`node_paint.rs`で描画する。
4. 操作があるなら`interactions.rs`と`hit_test.rs`、キーボードならフォーカス順、読み上げ対応なら`accessibility.rs`もつなぐ。
5. `.ame`から使わせる場合はParserとLoweringもつなぐ。Rust専用APIなら言語変更は不要。

### OS入力・ウィンドウ機能を追加

通常の入力は、`event_loop.rs`でイベントループを作り、`app_handler.rs`でOSイベントを受け、`input.rs`でAmeEventに変換してWidgetRendererまたは`App`へ送ります。`controls.rs`はクリック・キーボード操作の実行、フォーム値の反映、IMEカーソル位置の同期を担当します。`accessibility.rs`はAccessKit操作をWidgetRendererとActionRegistry経由で状態・イベントへ変換し、`events.rs`はUI操作を型付きAmeEventやアプリActionへ通知します。ウィンドウを複数使う経路は`group.rs`を通ります。イベント変換だけで終わらず、操作結果が状態・再描画・スクリーンリーダーへどう戻るかまで追います。

### 見た目や速度を計測

ウィンドウなしの画面構造・操作確認は`UiTestHarness`（`src/testing.rs`）、SVGベクタスナップショットは`amec svg`（`src/bin/amec/svg.rs`）、複数サイズの視覚確認とPNG出力は`amec measure --snapshot`、要素のレイアウト・文字の位置・アニメーション計測は`src/bin/amec/measure.rs`と`src/bin/amec/measure/assertions.rs`から追います。実際のウィンドウ挙動やOS依存は、これらだけでは完了判定できません。

## いまの分割状態について

責務別のサブモジュールは増えていますが、全ファイルが小さく独立した完成形になったわけではありません。特に`src/widgets.rs`、`src/view.rs`、`src/lang.rs`、`src/lang/parser.rs`、`src/widgets/render.rs`は、公開型・共通状態・複数経路の調整が残る大きな入口ファイルです。新しい機能を入れる際は、近い責務の既存サブモジュールに実装を置き、入口ファイルには宣言や接続だけを残すのが現在の分割方針です。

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


## コンパイル対象外の孤立アイランド（2026-11 追記）

以下は `mod` / `#[path]` から到達できず、**コンパイルに含まれないファイル**。削除すると未マージ機能（spring easing、FocusPolicy、variable-height virtualization、旧Scroll/Inspectorモデル等）の参照実装を失うため、
チームの移行判断まで保持する。**ここにテストや実装を追加しても実行・反映されません。**

- `src/window.rs` — 分割前の `src/core/window.rs` の旧重複（603行版がコンパイル対象）
- `src/lang/source.rs` — ソース読み込み/watcherの旧実装（`src/lang/compile.rs` 側に統合済みか未検証）
- `src/widgets/scroll.rs` — 旧ScrollBounds/SyncScrollモデルの実装（`widgets/render/scroll.rs`・`interactions/scrolling.rs` 等がコンパイル対象。`src/widgets/interactions/scrolling.rs` 自身も未コンパイル）
- `src/widgets/assets.rs` — 旧アセット管理（`virtual_and_assets.rs` 等がコンパイル対象）
- `src/widgets/frame.rs` — 旧Frame描画
- `src/widgets/animation.rs` — 旧アニメーション状態/ easing 曲線
- `src/widgets/configuration.rs` — 旧WidgetRenderer設定（`init.rs` に統合済みか未検証）
- `src/widgets/interaction_state.rs`, `src/widgets/text_state.rs`, `src/widgets/inspector_state.rs` — 旧状態構造体
- `src/widgets/interactions.rs` と `src/widgets/interactions/*.rs` — 旧 interaction 群（spring easing / FocusPolicy 等の未マージ機能を含む可能性）
- `src/widgets/text_edit/cursor.rs`, `selection.rs`, `state.rs` — text_edit.rs内包の移動前コピー
- `src/widgets/inspector.rs`, `src/widgets/inspector/metrics.rs`, `overlay.rs` — 未マージInspector実装
- `src/widgets/tests/` 配下全て（`inspector.rs`, `assets.rs`, `text_edit.rs`, `rendering_controls.rs`, `layout*`, `interactions*`）— 未マージテスト群。`text_edit.rs` 21件・`assets.rs` 6件は `tests.rs` へ移植済みで、残りは未マージ機能依存か現行APIへ未適合
- `src/testing/snapshot_tests.rs`, `src/testing/measurement.rs` — 未マージsnapshot/計測テスト（現行API未適合を確認済み）
- `src/app/metrics.rs` — 2026-11-13に解消（FrameMetrics拡張としてコンパイル対象へ統合）
- `src/app/window_config.rs` — 2026-11-13に解消（`app/config.rs` へ移植）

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
| `src/widgets.rs` | `WidgetRenderer`の共有状態と入力状態の入口。`TEXT_LINE_HEIGHT_FACTOR`を計測・描画・IME位置で共有する。文字計測・テキスト画像・ベースラインの予算管理は`widgets/init.rs`／`cache.rs`／`virtual_and_assets.rs`、描画経路は`render/`と`draw_pipeline.rs`に分けている | Renderer全体の状態やモジュール境界を追うとき |
| _(削除済)_ | `src/widgets/configuration.rs` は未参照 orphan。公開設定 API は現行 `widgets/init.rs` に集約。2026-11-19 削除。履歴上は `init.rs` / `cache.rs` を参照すること | — |
| `src/widgets/render/measurement.rs` | 通常／折返しテキストの計測、制約変更後の再計測、実グリフのラスタ bounds 診断、テキストベースライン計算とLRUキャッシュ | 文字幅・折返し・描画時の文字クリップ・ベースライン配置を調べるとき |
| `src/widgets/interaction_state.rs` | ボタン・入力・分割・ドラッグ等のフレーム内当たり判定状態 | 操作状態の保持形式や座標値を追うとき |
| `src/widgets/inspector_state.rs` | Inspectorが計測した要素矩形・描画矩形・クリップ情報 | Inspectorの選択要素診断データを追うとき |
| `src/widgets/text_state.rs` | Markdown文字列化、テキスト入力・画像・シーンキャッシュの記録型 | テキスト描画の保持データを追うとき |
| `src/widgets/render.rs` | ViewTreeからレイアウト・描画シーンを組み立てるフレーム経路 | Viewを画面へ描く順番や変形処理を追うとき |
| `src/widgets/render/` | `layout.rs`はTaffyツリー構築の振り分けとレスポンシブ枝の選択、`layout/containers.rs`はFlex・Grid・Conditionalコンテナの構築、`layout/sizing.rs`はFrame・RelativeFrame・Padding・LayoutLimits等のサイズ制約と余白、`layout/wrappers.rs`はPositioned・Offset・Overlay・Portalの配置、`layout/leaves.rs`はテキスト・ボタン・入力欄などリーフ要素の寸法、`layout/minimum.rs`はSplitPane子孫のコントロール内在最小寸法、`layout/virtualized.rs`は可変高リスト・仮想グリッドの描画ウィンドウ配置、`measurement.rs`はシェイピング計測・ベースライン・ラスタ診断、`node_paint.rs`はノード描画と子ノード巡回の振り分け、`node_paint/interaction_metadata.rs`はコンテナ上のHover・Focus・DnD・Tooltip・Toast・Selection操作領域登録、`node_paint/button.rs`はButtonの状態・テーマ・アイコン・ツールチップ描画、`node_paint/controls.rs`はCheckbox・Switchの状態別描画と操作領域、`node_paint/text_input.rs`はTextField・TextAreaの選択・スクロール・IME・キャレット描画、`node_paint/select.rs`はSelectの表示と操作領域登録、`node_paint/image.rs`はSVG・画像・非同期アセット画像、`node_paint/canvas.rs`はCanvasのクリップとペイント呼び出し、`node_paint/progress_slider.rs`はProgressBar・Spinner・Slider、`node_paint/drop_target.rs`はドラッグ種類・受け入れ判定とドロップ候補位置（通常描画で一時boundsやclip配列を複製しない）、`node_paint/drop_preview.rs`はOutline・Highlight・Ghost・Dock・InsertionMarkerの描画形状、`node_paint/material.rs`はMaterialパネル・GPUぼかし影・角度付き、粗さ／虹彩付き縁取り、`text.rs`は文字・Markdownと上限付き物理ピクセルラスタライズ、`overlays.rs`はPortal・Tooltip・ドラッグ中プレビュー、`render/inspector.rs`は文字の視覚中心とオーバーフロー診断 | 特定の見た目、文字、配置を直すとき |
| `src/widgets/interactions.rs`と`src/widgets/interactions/` | `focus.rs`はモーダルとアクセシビリティを含むフォーカス管理、動的ツリーからフォーカス対象が消えた場合は次の生存項目へ引き継ぐ。`hover.rs`はポインター／キーボードフォーカスでのツールチップとホバーアニメーション、`drag.rs`はポインター／ファイル／キーボードのドラッグ状態とドロップ解決、`controls.rs`はスライダーと分割ペインの操作、`selection.rs`は選択行のTab・矢印キー移動とホスト向け単一／複数選択値の生成。親ファイルは共通の当たり判定クエリを保持 | Tab循環やクリック、ドラッグ後の挙動を直すとき |
| `src/widgets/menu.rs` | Select／ContextMenuの開閉、キーボード移動、項目選択 | ポップアップメニューの操作を直すとき |
| `src/widgets/hit_test.rs` | 入力位置と操作対象の照合 | 見た目とクリック領域がずれるとき |
| `src/widgets/text_edit.rs`、`src/widgets/text_helpers.rs`、`src/widgets/bidi.rs`、`src/widgets/hit_test.rs` | `text_edit.rs`は編集・IMEイベント、`text_helpers.rs`は境界判定とword移動 (`visible_text_scroll_dir`を含む)、`bidi.rs`はBiDi/RTLのキャレット・selection・word movement、`hit_test.rs`はpointer選択/clip経路の境界判定 | 入力・選択・IME・テキストUndo・BiDiを追うとき |
| `src/widgets/text_helpers.rs` | 文字境界判定、word移動 (`WordClass`)、選択range、visible-scroll のRTL-対応 helper | 文字単位の境界・word選択・スクロールを直すとき |
| `src/widgets/bidi.rs` | BiDi/RTL での caret（visual order）、paint、selection spans（`LayoutRun::highlight`-derived）、script-seam aware word movement | RTL/BiDi の移動・表示・選択を直すとき |
| `src/widgets/virtual_and_assets.rs` | ViewTree内のアセット invalidation、保持シーンのキャッシュ対象選別、画像デコードキャッシュ、pending-decode の budget 制御。横断的なアセット struct は `widgets.rs` 側に一元化 | 画像やSVGが読み込まれない／更新されないとき |
| `src/widgets/accessibility.rs` | AccessKitのツリーと操作。`Tooltip`説明文の継承、Statusのライブリージョン、Rust/`.ame`のTableと`.ame Tree`の階層レベル・選択・展開状態を通知。`.ame`の名前・説明は状態テンプレートに対応 | スクリーンリーダーやアクセシビリティを直すとき |
| `src/widgets/bounds.rs`、`src/widgets/inspector_helpers.rs`、`src/widgets/inspector_overlay.rs` | コンパイル対象のInspector実装。診断ノードの余白・中心座標・選択・再描画Flash・診断オーバーレイ描画 | Inspectorの診断表示を直すとき |
| _(削除済)_ | `src/widgets/inspector.rs`、`inspector/{geometry,metrics,overlay}.rs` は2026-11-19 削除 (orphan)。現行の Inspector は `src/widgets/inspector_overlay.rs`+`src/widgets/inspector_helpers.rs`（コンパイル対象） | — |
| `src/widgets/render/node_paint/material.rs` | Materialの半透明パネル、Bloom光彩、Neumorphic影、輪郭ハイライトのVello描画 | Materialのプリセット効果や描画命令を直すとき |
| `src/widgets/tests.rs` | コンパイル対象の回帰テスト群(~290件) | ウィジェットの挙動を修正し、対応する回帰テストを探すとき |
| `src/widgets/tests/` | 現行 `tests/interactions/{interaction_basics.rs, selection.rs}` と `tests/layout/{containers.rs, text_layout.rs}` が配線済み。旧孤立群 (`assets`/`inspector`/`text_edit`/`rendering_controls`/`layout/{adaptive_grid,scroll,sizing,split_pane,variable_height,virtual_list}`/`interactions/{accessibility,animation,drag_drop,focus,overlay_focus,scrolling}`) は 2026-11-19 削除 | 孤立テスト参照時のみ。`mod`未接続の島は実行されない |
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
| `src/window/notification.rs`、`src/infra/backup.rs`、`src/search.rs` | `notification.rs`は有界Toastキュー（優先度、最低優先度追放、1秒の重複折りたたみ、toneヒストグラム）、`backup.rs`はバックアップ台帳（in-flight非追放、prune-to-budget、完了/失敗マーク）、`search.rs`は保存済み検索レジストリ（最終利用/優先度ランキング）。いずれも`AmeRuntime`経由で配線 | 通知/履歴/検索の基盤を直すとき |
| `src/form.rs`、`src/window/clipboard.rs` | `form.rs`はFormState（フィールドバリデータ、item-to-item依存バリデータ、非同期検証トークン、所有辺り前後の再検証）、`clipboard.rs`はシステムクリップボード（テキスト/画像/HTML、macOS・Windows・Linuxの`text/html`経路） | フォーム検証とクリップボードを直すとき |
| `src/selection.rs`、`src/motion.rs` | `selection.rs`は選択モデル（anchor/extent、mode replace/toggle/extend）、`motion.rs`は`motion::spring`による速度保持リターゲットのバネ物理（`AnimationSpec::SpringPhysics`とは別系統、`View`/DSLレベルではなく直接API） | 選択モデルとモーション基盤を直すとき |
| `src/task.rs`、`src/task/executor.rs`、`src/undo.rs` | `task.rs`はTaskの状態・キャンセル・Scopeを管理し、完了済みで外部ハンドルのないキー付きリクエスト登録を次回要求時に整理する。`task/executor.rs`は有界キューとワーカースレッドを担当。Undoは`undo.rs`。`examples/task_search.rs`と`.ame`側に検索・進捗・期限・画面用Scopeの実例 | アプリ共通タスクの状態や実行基盤、編集履歴を直すとき |
| `src/testing.rs`、`src/testing/snapshot.rs` | `testing.rs`はヘッドレス操作ハーネス（リサイズ時も`view_with_state_and_viewport`で現在の論理サイズを渡す）と公開計測型（表示ラベルとアクセシビリティ名は別々に保持）、`testing/snapshot.rs`はPNG保存と画像差分 | ウィンドウを開かず操作・見た目を検証するとき |
| _(削除済)_ | `src/testing/snapshot_tests.rs`、`src/testing/measurement.rs` は2026-11-19 削除 (orphan)。snapshot 相当のカバレッジは `src/testing.rs` + `tests/*.rs` + `screenshot` テスト経路が担当 | — |
| `src/main.rs` | Todoサンプルアプリ | フレームワークAPIの利用例。コア実装場所ではない |

## 新規トップレベル純粋モジュール（REQ-552..576）

今セッションで追加された `src/*.rs` と `src/widgets/render/*.rs` を、実装されている範囲別にまとめる。いずれも**意思決定ロジックと unit pin は揃っているが、実 OS / GPU / LSP プロトコルの接続は残件**（配線済みと読まないこと）。トップレベルは `src/lib.rs` に `pub mod`、ペイント・アダプタは `src/widgets.rs` の `#[path]` で登録済み。

### (a) 純粋な決定／アルゴリズム層（unit pin 付き）

| モジュール | REQ | 役割 |
| --- | --- | --- |
| `src/grid_named.rs` | 563 | 名前付き行/列トラック、複数トラックにまたがる area、名前割り当てと座標解決 |
| `src/variable_virtual.rs` | 564 | 安定キーの行高キャッシュ、可視範囲計算、アンカー保持 |
| `src/render/dirty_region.rs` | 565 | 旧/新 bounds から dirty 矩形を作り union（変更なしフレームは no-op） |
| `src/layout_direction_bridge.rs` | 557 | RTL の論理→物理 edge、magnetic snap、スクロールバー配置面の決定 |
| `src/caret_scroll.rs` | 573 | 時刻のみで決まるキャレット点滅と安定キーのスクロールアンカー |
| `src/design_tokens.rs`（+ `design_tokens_tests.rs`） | 574 | 名前付き Token と親継承、opacity 以外のプロパティ遷移 |
| `src/locale_negotiation.rs` | 571 | BCP-47 解析、Accept-Language 交渉、カタログ再解決 |
| `src/dsl_runtime_parity.rs` | 560 | `.ame` 宣言（3 修飾子）と ViewTree 上の実行時能力の不一致検査 |
| `src/frame_animation_bridge.rs` | 561 | 呼び出し元の `FrameClock` で NumberRoll / PressScale / ScrollProgress を標本化 |
| `src/net_image_view.rs` | 558 | ローダ状態を Placeholder / Loading / Ready / Failed + retry id へ射影 |
| `src/render/hdr_integration.rs` | 553 | theme の sRGB 色と HDR の線形色・ToneMapper / composite を純粋に結合 |
| `src/visual_regression.rs` | 575 | 安定した `CaseDigest` と許容差付き RGBA8 比較 |
| `src/quality_gate.rs`（+ `quality_gate_tests.rs`） | 576 | fuzz / coverage / bench のしきい値判定 |

### (b) Vello Scene へ描画するペイント・アダプタ

`src/widgets/render/` に置き、ヘッドレス計測ハーネスが実際の Vello シーンをオフスクリーン recording する。宣言の差だけがピクセル差になるため pin が判別的。

| モジュール | REQ | 役割 / 残件 |
| --- | --- | --- |
| `gpu_effect_paint.rs` | 552 | `shader_effect` / `sdf` 宣言を `GpuEffectKind` へ下ろし `Scene` へ描画。実 wgpu/WGSL シェーダや `ViewKind` 接続は未 |
| `reflow_paint.rs` | 554 | `fluid_reflow` の補間位置をテキストの paint-only Y デルタへ。通常の paint walk / アニメ時計への自動接続は未 |
| `shape_effects_paint.rs` | 562 | squircle / alpha mask / inner shadow / path-morph trim を 1 つの Vello paint に合成。`lang::compile` / 実 `ViewKind` 接続は未 |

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
| `src/lsp_features.rs`（+ `lsp_features_more.rs`, `lsp_features_tests.rs`） | 572 | 補完 / rename / 増分同期の意味論のみ。LSP トランスポート接続は未 |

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

- ~~`src/window.rs`~~ — 2026-11 削除確認済み。`src/core/window.rs` が唯一の実装
- _(削除済)_ `src/lang/source.rs` — 2026-11-19 削除 (orphan)
- _(削除済)_ `src/widgets/assets.rs` — 2026-11-19 削除。live path は `virtual_and_assets.rs` + `widgets.rs`
- _(削除済)_ `src/widgets/configuration.rs` — 2026-11-19 削除
- _(削除済)_ `src/widgets/interactions/{accessibility,animation,drag_drop,focus,overlay_focus,scrolling}.rs` — 2026-11-19 削除。配線は `interactions/{interaction_basics.rs, selection.rs}` のみ生き残っている
- _(削除済)_ `src/widgets/text_edit/{cursor,selection,state}.rs` — 2026-11-19 削除。live path は `text_helpers.rs`+`hit_test.rs`+`text_edit.rs`
- _(削除済)_ `src/widgets/inspector.rs`、`src/widgets/inspector/{geometry,metrics,overlay}.rs` — 2026-11-19 削除
- _(削除済)_ `src/widgets/tests/**` — 2026-11-19 孤立テスト群削除（`interactions/{accessibility,animation,drag_drop,focus,overlay_focus,scrolling}.rs`、`layout/{adaptive_grid,scroll,sizing,split_pane,variable_height,virtual_list}.rs`、`assets.rs`、`inspector.rs`、`text_edit.rs`、`rendering_controls.rs` のパターン）。`rendering_controls.rs`＋`layout/text_layout.rs`のみをlive API向けに移植して `tests.rs` が `tests/` を配線し、以前の孤立候補は2026-11-19に撤去。配線対象は現行 `tests/interactions/{interaction_basics.rs,selection.rs}` と `tests/layout/{containers.rs,text_layout.rs}` のみ
- _(削除済)_ `src/testing/snapshot_tests.rs`、`src/testing/measurement.rs` — 2026-11-19 削除
- `src/app/metrics.rs` — 2026-11-13に解消（FrameMetrics拡張としてコンパイル対象へ統合）
- `src/app/window_config.rs` — 2026-11-13に解消（`app/config.rs` へ移植）

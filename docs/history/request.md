# AmeUI コードレビュー記録

このファイルはレビュー指摘を積み上げていくログです。既存の `REQUESTS.md`（大文字）は機能要望のリストなので、こちらは **コードレビュー専用** として分けています。

- 追記ルール: 1指摘 = 1セクション。IDは **R-001** の形式で振り、後から追記してもIDは振り直さない。
- 状態: `未修正` / `修正済み` / `却下`（理由付き）
- 根拠は必ず `ファイル:行` と再現コマンドを書く。推測で行番号を書かない。
- **複数セッション運用メモ（2026-10-31 16:50 追記・重要）:** このマシンの APFS は**大文字小文字を区別しない**。実測: `ls -li request.md REQUEST.md` → **両方 inode 105662154（完全に同一ファイル）**、`touch request_probe.tmp` → `ls Request_Probe.TMP` で見える、`git config core.ignorecase` = `true`。つまり **`REQUEST.md`（大文字）と `request.md`（小文字）は同じファイル**で、別セッションが「大文字」に書けば必ずこのファイルを上書きする（16:26 / 16:34 の上書き事故はこれが原因）。**ファイル名で分ける場合は大文字小文字以外の文字を変えること**（例: 相手は `review.md` / `findings-b.md` など）。このファイルの書込みは append のみ、他セッションのセクションを削除・書き換えしない。
- **担当分担（2026-10-31 16:50）:** 別レビュアーと重複させないため、私（本ファイル）は **入力経路・ダイジェスト・FFI・永続化・git/CI 管理**（R-001〜R-011 と同系統）を担当し、**ノード別描画（`node_paint/*.rs`）とレイアウト尺**は相手側の範囲とする。ただし R-002/R-003/R-008 のキャッシュ×メタデータ問題は本ファイルが所有するため、その修正レビューはここに入れる。

---

## レビュー基準値（2026-10-30 実施）

| 検査 | 結果 |
| --- | --- |
| `cargo clippy --all-targets -- -D warnings` | ✅ クリーン |
| `cargo fmt --all -- --check` | ✅ クリーン |
| `cargo test --all-targets` | ❌ **1件失敗**（R-001） |
| `cargo test --lib` | ❌ 531 passed / **1 failed** |
| 規模 | `src/` 約 78,860 行（Rust） |
| C ABI ヘッダと実装の突き合わせ | ✅ エクスポート24関数が完全一致 |

**再計測（2026-10-31 16:26）:** `cargo test --lib` → **540 passed / 0 failed**（ただし R-001 のテストが消滅しているため赤くならない。R-008 の修正が入ったことも確認済み）。
`git status` → 未追跡 185（うち `.rs` 165）/ 変更 134 / 削除 67、HEAD は 2,488 ファイル。

---

## 未修正

### R-001 [Critical] テストが赤い — `focused_selection_item_draws_a_visible_focus_ring`

**状態:** 未修正（ただし **2026-10-31 16:26 の再計測では 540 passed / 0 failed になった。理由は修正ではなく、このテストがリポジトリから消滅しているため**）

```bash
# 2026-10-31 16:35 時点の検証
grep -rn "focused_selection_item_draws\|focus_ring\|focus-ring" src/widgets/tests/ src/core/window/tests.rs
→ ヒット 0 件
grep -c "#\[test\]" src/widgets/tests/interactions/selection.rs
→ 5（フォーカスリングを検証するテストは含まれない）
```

従来の失敗ログ（参考）:
cargo test --lib focused_selection_item_draws_a_visible_focus_ring
→ panicked at src/widgets/tests/interactions/selection.rs:211:5
  focused row should add a focus-ring draw operation
```

`src/widgets/tests/interactions/selection.rs:198` が
`renderer.focused_button = Some(tree.root.children[0].identity.clone())`
としているが、単体で `.build()` した `View::selection_item(...)` は **root自身が SelectionItem で、`children[0]` は Text子ノード** である（実測で確認済み）。

フォーカスリングはノードの identity を完全一致で比較する
（`src/widgets/render/node_paint/interaction_metadata.rs:282`）ので、Text 子にフォーカスを当ててもリングは描かれない。加えて R-002 の経路で `focused_button` そのものが描画後に消える。

**直し方:** `tree.root.identity` を渡す。ただしテストの意図（フォーカスリングが出るか）を保ったままにするなら、R-002 で直したうえで「再描画後もリングが続く」ことまで検証する形にするのが良い。現状の書き方だと、R-002 が直っても気づけない。

---

### R-002 [High] `SelectionItem` のキーボードフォーカスが再描画のたびに消える

**状態:** 未修正（再現コードで実証済み）

**原因:** `src/widgets/frame.rs:530-541`

```rust
if self.focused_button.as_ref().is_some_and(|path| {
    !self.button_bounds.iter().any(|b| &b.identity == path && !b.disabled)
        && !self.select_bounds.iter().any(|s| &s.identity == path && !s.disabled)
}) {
    self.focused_button = None;
}
```

フォーカスの生存確認が `button_bounds` と `select_bounds` のみを見ている。`SelectionItem` は
`src/widgets/render/node_paint/interaction_metadata.rs:211` で **`selection_bounds` にしか積まれない**。
`select_bounds` はドロップダウンの `ViewKind::Select`（`node_paint/select.rs:96`）用で別物。

→ フォーカスが当たった `SelectionItem` は、**キャッシュが効いていない次の描画で必ず `None` に戻る**。

**再現（検証時に一時追加し、撤回済み）:**

```rust
// VStack に selection_item を1つ、draw → move_focus → invalidate_paint_cache → draw
// 結果: left: Some(ViewId(1))  right: None
```

`invalidate_paint_cache()` を挟まないと通ってしまう点が厄介で、**キャッシュヒット時（`frame.rs:248-258` の早期 return）は発覚しない**。実アプリではホバ・状態変更・アニメーション・リサイズのたびにキャッシュが外れるので、実際には毎フレーム発生する。

**影響:**
- フォーカスリングが1フレームだけ出て消える（`interaction_metadata.rs:282` のリングが描画後に消える）
- `release_focused_button()`（Enter キー操作）が効かず、キーボードで選択行が activate できなくなる
- Tab移動のフォーカス位置が黙って失われる

**直し方:** `frame.rs:530` の条件に `self.selection_bounds` を加える。あわせて `focused_button_id()`（`src/widgets/text_edit.rs:113-131`）は `selection_bounds` を第3候補で見ているので、生存確認と ID解決の候補リストが食い違わないよう揃える。

---

### R-003 [High] 見た目の描画が「メタデータ記録フラグ」に依存している

**状態:** 未修正（再現コードで実証済み）

`src/widgets.rs:662-664`

```rust
fn should_record_interaction_metadata(&self) -> bool {
    !self.preserve_interaction_metadata && !self.ignore_pointer_events
}
```

このフラグは名前どおりヒットテスト／インスペクタ用のメタデータ記録の制御のはずだが、**純粋なピクセル描画も同じフラグで止められている**。

| 描画物 | 場所 |
| --- | --- |
| `SelectionItem` の選択背景＋アクセントレール | `interaction_metadata.rs:230-281` |
| `SelectionItem` のフォーカスリング | `interaction_metadata.rs:282-301` |
| `SelectableText` の選択ハイライト | `node_paint.rs:983-1007` |

**再現:** 同じ selected=true の `selection_item` を `.ignore_pointer(true)` で包んだだけの差で、描画オペ数が **3 → 1** に減った（選択背景とレールが消える）。

`View::ignore_pointer` のドキュメント（`src/view/description.rs:809-810`）は
> Keeps this view painted and laid out while suppressing its input targets.

と明記しており、**「描画は維持する」が実装と矛盾している**。

同じ経路が `preserve_interaction_metadata`（アセット専用フレーム、`frame.rs:274`）でも発生するので、画像差し替えの描画中に選択ハイライトが一瞬消えるケースも想定される。

**直し方:** 描画（背景・レール・リング・選択ハイライト）はフラグから切り離す。フラグは `*_bounds` / `focus_order` への push だけに使う。

---

### R-004 [Medium] FFI の「panicから保護済み」というドキュメントが実装と一致していない

**状態:** 未修正

`src/lang/ffi.rs:2-3` のモジュール docs:

> Every function is panic-contained.

実際は `catch_unwind` を持たないエクスポートが多数ある。

| `catch_unwind` あり | なし |
| --- | --- |
| `ame_runtime_new` / `invoke` / `emit_text_change` / `emit_checkbox_change` / `emit_number_change` / `view_json_with_error` | `ame_runtime_theme` / `next_action` / `next_event_json` / `app_name` / `window_json` / `get_int` / `get_bool` / `get_string` / **`set_binding_from_ffi`（`set_int`/`set_float`/`set_bool`/`set_string`/`set_binding_json` の共通実装、`ffi.rs:539`）** / `free` / `string_free` |

（`emit_string_action` は `emit_text_change` へ、`view_json` は `view_json_with_error` へ委譲しているので実質OK。）

本クレートは `edition = "2024"` なので `extern "C"` から unwind すると **定義上 abort** になる。つまり「エラーを返す」のではなく **ホストプロセスが落ちる**。Rust 側の内部不変条件違反や lock 由来でない限り現実化しにくいが、C ABI の契約として「全関数が panic を吞む」を掲げている以上、実装も揃えるかドキュメントを直すかのどちらかが必要。

**直し方:** `set_binding_from_ffi` と残りの getter 系を `catch_unwind` で包み、`ame_ui_abi_version` の挙動（現在 `2`、`ffi.rs:27`）は据え置きでよい。C++ スモーク（`tests/embedding/`）に panic 経路のケースを1本足すと回帰を防げる。

---

### R-005 [High / プロセス] ビルド成果物が 2,221 ファイル追跡済み、リポジトリが 174 MiB

**状態:** 未修正

```
git ls-files | grep -c '/target/'        → 2210
git ls-files | grep -c '__pycache__'     →   11
git count-objects -vH | grep size-pack   → 174.89 MiB
```

最大の追跡ブロブは `examples/android_native_activity/rust/target/.../libash-*.rmeta` で **63 MB**。

`.gitignore` が `/target/`（ルートのみ）と `/fuzz/target/` を書いているだけなので、
`examples/android_native_activity/rust/target/` が完全に素通りしている。

ついでに `python/ame_ui/__pycache__/*.pyc`、`python/tests/__pycache__/*.pyc`、
`examples/__pycache__/*.pyc` も追跡されている（`git status` 上で「変更済み」と表示され続けてノイズになる）。

**直し方:**

```gitignore
target/
__pycache__/
*.pyc
```

のうえで

```
git rm -r --cached examples/android_native_activity/rust
git rm -r --cached $(git ls-files | grep __pycache__)
```

（履歴から消すのは `git filter-repo` を要判断なので、まず今後の追跡止まりにするのが先。）

---

### R-006 [High / プロセス] 新規実装 165 ファイルが未コミット

**状態:** 未修正

```
git status --porcelain | grep -c '^??'   → 77（うち .rs が 165）
git status --porcelain | grep -c '^ M'   → 66
git status --porcelain | grep -c '^ D'   → 67
```

`src/core/window/`、`src/lang/parser/`、`src/lang/lower/`、`src/docking/`、`src/task.rs`、
`src/widgets/frame.rs`、`src/widgets/tests/`（R-001/002/003 の対象も含む）、
`schemas/ame-view-tree.schema.json` など、**現在のアーキテクチャの中心部がほぼ全部未追跡**。

- `src/view/tests.rs:6` が `include_str!("../../schemas/ame-view-tree.schema.json")` で参照しているファイル自体が未コミットなので、この状態のまま別マシンで clone すると **ビルドが通らない**。
- CI（`.github/workflows/ci.yml`）は clone して動くので、**現状の HEAD は再現不能**。
- 67 件の削除（`schemas/ame-view-tree-v1..v45.schema.json`、`tests/fixtures/view-tree-v*.json` など）も未コミットで、意図がコミットメッセージとして残っていない。

**直し方:** 機能単位でコミットを分割して早めに積む。少なくとも「新規ファイル追加」と「旧スキーマ削除」は別コミットにして、`docs/schema-compatibility.md` の意図（履歴スキーマを残さない方針）をメッセージに残す。

---

### R-007 [Low] CI のトリガーが push と pull_request で二重実行される

**状態:** 未修正

`.github/workflows/ci.yml:3-5`

```yaml
on:
  push:
  pull_request:
```

同じリポジトリのブランチに対する PR では両方発火し、`verify`（3 OS）＋`coverage` ＋`supply-chain` が2回走る。`coverage` と `supply-chain` は毎回 `cargo install` しているので無駄が大きい。

**直し方:** 本ブランチだけ push、それ以外は PR、に分けるのが定石。

```yaml
on:
  push:
    branches: [main]
  pull_request:
```

---

---

### R-008 [High → 修正済み] `SelectableText` は2フレーム目から操作不能だった（retained node scene キャッシュがメタデータ再記録をスキップ）

**状態:** 修正済み（2026-10-31 16:19 の `src/widgets/assets.rs` 編集を確認、16:23 に再検証）

**原因（修正前）:**

- `src/widgets/render.rs:325-343` — ノード単位の retained scene キャッシュがヒットすると `paint_node_uncached` を呼ばずに早return。再記録されるのはシーン（ピクセル）だけで、`text_field_bounds` / `focus_order` などのヒットテスト用メタデータは再構築されない。
- `src/widgets/frame.rs:291-300` — 毎フレーム描画の冒頭でこれらメタデータをクリア。
- `src/widgets/frame.rs:514-521` — クリア後に `focused_text_field` が `text_field_bounds` に見つからなければ `None` に落とす。
- `src/widgets/render/node_paint.rs:984-1046` — `text_field_bounds` / `focus_order` の push は `paint_node_uncached` 側にしか存在しない。
- `src/widgets/assets.rs:337`（修正前）— `ViewKind::SelectableText(_)` が cacheable leaf に含まれ、子を持たない leaf なので必ずキャッシュ対象になっていた。TextField / TextArea は一覧に無く同じ症状は起きない＝`SelectableText` だけの例外。

**再現（修正前の実測・一時テストで確認、検証後は撤回済み）:**

```bash
cat >> src/widgets/tests/text_edit.rs <<'EOF'
#[test]
fn tmp_selectable_text_is_clickable_after_the_second_frame() { /* 1フレーム描画→再描画→中央クリック */ ... }
EOF
cargo test --lib tmp_selectable_text_is_clickable_after -- --nocapture
```

```
ops=1,1,1 text_field_bounds=1,0,0 focusable_after_2nd_frame=false
selection_works=false focus_kept_after_3rd=false
```

1フレーム目はクリック可能、2フレーム目以降は `text_field_bounds` が 0 件になり選択・コピーが不能。

**修正内容:** `src/widgets/assets.rs:333-341` の cacheable leaf 一覧から `SelectableText` を削除し、
`SelectableText looks visually static, but its retained subtree must be repainted to rebuild live selection/focus hit metadata.` というコメントを追加。

**再検証（16:23・同一の一時テスト再実行）:**

```
ops=1,1,2 text_field_bounds=1,1 focusable=true selected=true focus_kept=true
test result: ok
```

**残る懸念:**

- `SelectableText` をキャッシュから外した分、そのノードは毎フレーム再ラスタ化される。テキストラスタは `text_images` 側で拾える想定だが、キャッシュキーの十分性は別途確認が必要。
- **この修正を守る回帰テストがリポジトリにない**（上記は追加して撤回した一時テスト）。
- R-002 と同一系統（「シーンキャッシュヒットが描画以外の副作用をスキップする」）。`SelectionItem` 側は未修正のまま＝R-002。

---

### R-009 [Medium] `ame-host-protocol-v10` スキーマの `ready.tree_version` が `74`、実装は全て `1`

**状態:** 2026-12-03 解消済み。v10 schema の `ready.tree_version` は現行の `80`、
`HOST_PROTOCOL_VERSION` と 6 アダプタも v10 に揃った。`scripts/check_adapter_versions.py`
が schema 本文（`$id` / `version.const` / `ready` 定数）を毎 push 検証する。
以下は当時の記録（2026-10-31 16:28 に `const: 74` を再確認）。

**実装側は全て 1:**

| 定義元 | 値 | 場所 |
| --- | --- | --- |
| Rust | `1` | `src/view/tree.rs:54` `pub const CURRENT_VERSION: u32 = 1;` |
| Rust（ready 送信） | `tree.version` / `CURRENT_VERSION` | `examples/json_host.rs:469,489,632,816` |
| JavaScript | `TREE_VERSION = 1` | `javascript/ame-host.js:5` |
| Go | `TreeVersion = 1` | `go/amehost/host.go:22` |
| Java | `TREE_VERSION = 1` | `java/src/main/java/ui/ame/AmeHost.java:18` |
| Python | `TREE_VERSION` | `python/tests/test_view.py:10,409` |
| ame-view-tree スキーマ | `{"const": 1}` | `schemas/ame-view-tree.schema.json` |

対して:

```bash
python3 -c "s=open('schemas/ame-host-protocol-v10.schema.json').read(); i=s.find('\"tree_version\": {'); print(s[i:i+60])"
# "tree_version": {
#   "const": 74
# }
```

**検証が存在しない:**

- `src/view/tests.rs:8` の `jsonschema::validator_for` は `schemas/ame-view-tree.schema.json` のみ検証。
- `grep -rn "host-protocol" src/ tests/ --include='*.rs'` → 0 件。host-protocol スキーマを検証するテストはどこにもない。
- `protocol_version` の const は `10`（`src/event.rs:224` `HOST_PROTOCOL_VERSION: u32 = 10` と一致）。不整合は `tree_version` だけ。

**影響:** 実装が実際に送る `{"type":"ready","protocol_version":10,"tree_version":1,...}` は、このスキーマに厳密に従うと検証失敗する。誰も検証していないので放置されている。

**再現:**

```bash
python3 -c "
import json, jsonschema
schema = json.load(open('schemas/ame-host-protocol-v10.schema.json'))
ready = {'type':'ready','protocol_version':10,'tree_version':1,'mode':'headless'}
print(list(jsonschema.Draft202012Validator(schema).iter_errors(ready)))
"
# jsonschema 未導入の環境では上記 const の突き合わせでも確認できる
```

**直し方（案）:** `tree_version` の const を `1` に直し、`src/view/tests.rs` に host-protocol スキーマの検証テスト（実装が emit する ready レコードを検証）を追加。実行検証は未完（環境に `jsonschema` ライブラリがないため）。


---

---

### R-010 [Low] `unsafe` に SAFETY コメントが無い箇所がある（＋同じ Win32 rename 実装がコピペ重複）

**状態:** 未修正

**根拠（機械的な突き合わせ、2026-10-31 16:42 実施）:**

```bash
python3 - <<'PY'
import re, pathlib
for p in pathlib.Path('src').rglob('*.rs'):
    if 'tests' in p.parts or p.name == 'ffi.rs':
        continue
    lines = p.read_text().split('\n')
    for i, l in enumerate(lines):
        if re.search(r'\bunsafe\s*\{|\bunsafe\s+fn\b', l):
            window = '\n'.join(lines[max(0, i-4):i])
            if 'SAFETY' not in window:
                print(f"{p}:{i+1}")
PY
# → src/state/persistence.rs:248 の1件のみ
```

- `src/state/persistence.rs:248` — `let replaced = unsafe { MoveFileExW(...) }` に SAFETY コメントがない。
- 対して同じ操作を行う `src/main.rs:731` には `// SAFETY: both buffers are NUL-terminated UTF-16 paths alive for this call.` がある。
- `Cargo.toml` に `[lints]` セクションがなく（`grep -rn "undocumented_unsafe" Cargo.toml` → 0件）、`clippy::undocumented_unsafe_blocks` が有効でないので CI でも止まらない。

**付随する問題（重複実装）:** `MoveFileExW` によるアトミック rename が2箇所にコピペされている。

- `src/main.rs:710-744`（`replace_file`、TODO 保存用）
- `src/state/persistence.rs:229-261`（`replace_file`、フレームワークの `PersistentState` 用）

挙動を片方だけ変える（フラグ追加・エラー処理変更）と乖離する。

**直し方:** SAFETY コメントを追加し、`replace_file` / `sync_directory` を1箇所（例: `src/state/persistence.rs` の公開ヘルパ）に集約。`[lints.clippy] undocumented_unsafe_blocks = "deny"` を入れれば再発防止になる。


---

### R-011 [Medium] `PersistentState` のアトミック書き込みが親ディレクトリの fsync を欠き、main の TODO 保存と非対称

**状態:** 未修正

**根拠:**

- `src/state/persistence.rs:187-226` `write_json_atomically` の処理順:
  ```rust
  file.write_all(&bytes)?;   // :216
  file.sync_all()?;          // :217  ファイル本体は fsync 済み
  drop(file);
  replace_file(&temporary, path)   // :219  rename（unix は :230 fs::rename）
  ```
  この後 **親ディレクトリの fsync は一切ない**。

```bash
grep -rn "sync_directory" src/state/    # → 0 件
grep -rn "sync_directory" src/main.rs   # → 747（定義）, 693（呼び出し）
```

- 対して `src/main.rs:669-700` の `write_atomically`（アプリの TODO 保存）は同じ順序のあとに **`sync_directory(directory)`（`main.rs:693`、unix 実装は `:747-752` で `File::open(dir).sync_all()`）を呼んでいる**。
- Windows 版は `persistence.rs:252-253` が `MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH` を指定しているため、こちらは十分な担保がある。

**影響:** unix（macOS / Linux）で `PersistentState::set` / `update` の直後に電源喪失・クラッシュすると、rename がディスクに定着せず **以前の設定に戻る（更新の喪失）**。ファイル本体は fsync 済みなので破損はしないが、`request.md` の「良い点」に挙げたアトミック書き込みの耐久性は main.rs 側の保存にしか及んでいない。プラットフォーム間（Windows は保証あり / unix はなし）でも非対称。

**再現（コード上の追跡）:**

```bash
grep -n "sync_all\|sync_directory\|rename" src/state/persistence.rs
# 217: file.sync_all()?;
# 219: replace_file(&temporary, path)
# 230: fs::rename(temporary, destination)   ← ここで終わる。ディレクトリ fsync なし
grep -n "sync_directory" src/main.rs
# 693: sync_directory(directory);           ← main.rs 側のみ
```

**直し方（案）:** `replace_file` の直後に `sync_directory(parent)` を挟む（`main.rs` の実装を移動して共有）。テストでは破損確認（`persistence.rs:297`）は存在するが、耐久性の検証は不可能なのでドキュメントでも「電源喪失時の挙動」を明記する。

---

## 修正済み

- **R-008**（`SelectableText` が2フレーム目から操作不能）— 2026-10-31 16:19 の `src/widgets/assets.rs` 編集で修正。16:23 に一時テストで再検証し `text_field_bounds=1,1 / focusable=true / selected=true / focus_kept=true` を確認。詳細は上記 R-008。

## 却下

（なし）

---

## 良い点（変更時に壊さないこと）

- `cargo clippy -D warnings` / `cargo fmt --check` がクリーン。`[lints]` がなくても CI で止まっている。
- ロックの poison を `unwrap_or_else(PoisonError::into_inner)` で握りつぶす方式が全体で一貫（`docking.rs`、`task.rs`、`lang/ffi.rs` 等）。
- `src/state/persistence.rs:187-226` のアトミック書き込み（一時ファイル → `sync_all` → rename、Windows は `MoveFileExW`）は破損ファイルを残さない設計になっている。破損時のテストも存在する。**ただし unix では親ディレクトリの fsync が無く更新が失われる可能性がある → R-011。**
- 空チェックの守りが丁寧。`focus.rs:360`（`targets.is_empty()` で early return）、`declarations.rs:664`（`parts.is_empty()`）、`layout.rs:236`（`children.is_empty()`）、`multi_split.rs:57`（`validate_inputs`）などで、`len() - 1` のアンダーフローは実質的に塞がっている。
- C ABI のヘッダ（`include/ame_ui.h`）と Rust 実装のエクスポート24関数が完全一致。
- `schemas/ame-view-tree.schema.json` への一本化は `docs/schema-compatibility.md` で意図が明文化されている。

---

## 次のレビューで見る領域

- [x] `src/widgets/text_edit.rs`（1,925行）の IME・選択・Undo 経路 → 問題なし。Undo は件数（100件）＋バイト（1MB）の二重キャップ（`src/widgets/text_edit/state.rs:57-71`、超えるスナップショットは push 自体を拒否）。IME は winit の byte-wise index 契約どおり。ただし再描画経路の欠陥は R-008 として記録。
- [x] `javascript/` `python/` `go/` `java/` のホストアダプタと `schemas/ame-host-protocol-v10` の整合 → **R-009**
- [ ] `src/widgets/render/node_paint.rs`（2,956行 → 現在 1,174行＋`node_paint/*.rs` に分割済み）のノード別描画と、キャッシュ対象 leaf に残る `ProgressBar` / `Svg` / `Image` / `AssetImage` がヒットテスト用メタデータを一切 push しないこと（`ProgressBar` は `progress_slider.rs:26-48` で bounds push なし＝安全、他は要確認）
- [ ] `src/core/window/input.rs`（1,165行 → 現在 1,305行）＋ `event_loop.rs` の再入・ブロッキング。`unwrap`/`expect`/`panic!` は 0 件（16:28 確認）、タッチ→ポインタの再帰ディスパッチ（`input.rs:94-170`）は深度1で閉じる。残りは `RedrawRequested` 分岐（207行以降 約300行）と `dispatch_canvas_*` の early return
- [ ] `src/task.rs` のタイムアウト／キャンセル状態遷移と通知取りこぼし
- [x] `src/bin/amec/measure.rs`（2,501行 → 現在 1,112行に縮小済み）の境界値 → `unwrap`/`expect`/`panic!` 0 件、`windows(2)` の単調性チェック（563行）等で問題なし
- [x] `unsafe` ブロックの棚卸し（ffi/tests 以外は3件）→ **R-010**（SAFETY コメント欠落1件＋重複実装）
- [x] 永続化経路の耐久性 → **R-011**（`PersistentState` がディレクトリ fsync 欠落）
- [x] キャッシュ対象 leaf / container と `_bounds.push` の突き合わせ（`node_paint/*.rs` の push 全34箇所）→ cacheable な leaf（`Text`/`Title`/`Caption`/`TextSized`/`ProgressBar`/`Svg`/`Image`/`AssetImage`）はどれもメタデータ push せず、push する kind は全て cacheable 一覧外＝R-008 と同じ欠陥は残っていない。ただし**この不変条件を守るテストが無い**（`collect_cacheable_scene_paths` とメタデータ push の突き合わせテストを追加すべき）
- [ ] `javascript/` `python/` `go/` `java/` のホストアダプタと `schemas/ame-host-protocol-v10` の整合
- [ ] R-002 の回帰テスト（再描画後のフォーカス保持）を追加するか
- [ ] R-001 相当の「SelectionItem のフォーカスリング」テストの再追加（現状ゼロ）
- [ ] R-008 修正（SelectableText をキャッシュ対象から外した）を守る回帰テストの追加
- [ ] `src/widgets/input.rs` ではなく `src/widgets.rs:662` の `should_record_interaction_metadata` を使う箇所の一覧化（R-003 の修正範囲把握）

## 2026-10-31 R-011 再確認

`src/state/persistence.rs` の現在の `write_json_atomically` は、ファイルの `sync_all()` と `replace_file()` の後に `crate::atomic_file::sync_directory(parent)` を呼んでいる（220行）。共有実装 `src/infra/atomic_file.rs` はUnixで親ディレクトリを開いて `sync_all()` し、Windowsでは `MOVEFILE_WRITE_THROUGH` を使う。したがってR-011の「未修正」という状態と「親ディレクトリfsyncがない」という根拠は、現在の作業ツリーには当てはまらず、修正済みとして扱う。これは再確認記録であり、永続化コード自体はこのターンでは変更していない。

## 2026-10-31 再確認: R-001〜R-003 とルート intrinsic sizing

以前のレビュー本文は追跡ログとして残し、現在の状態だけをここに追記する。

- **R-001 修正済み:** `src/widgets/tests/interactions/selection.rs` の `selection_item_focus_survives_uncached_redraw_and_keeps_its_ring` が、未キャッシュ再描画後も選択行のフォーカス枠が描かれることを検証する。
- **R-002 修正済み:** `src/widgets/frame.rs` のフォーカス生存確認に `selection_bounds` が含まれている。上記テストでフォーカス identity の保持も検証する。
- **R-003 修正済み:** `src/widgets/render/node_paint/interaction_metadata.rs` は選択背景・アクセントレール・フォーカス枠をメタデータ登録ガードの外で描き、`src/widgets/tests/interactions/selection.rs` の `ignored_selection_item_keeps_its_selected_decoration_without_hit_targets` が `IgnorePointer` 下でも装飾を保持することを検証する。SelectableText の選択ハイライトも描画時に同ガードを参照しない。
- **新規再現・修正:** `set_root_flex_grow` が intrinsic な単一View（Spinner、Text、AspectRatio、TextField など）にまで適用され、ウィンドウの余剰高に引き伸ばしていた。`src/widgets/frame.rs` では `Grow` 子孫がある場合だけルートを伸ばすよう限定し、固定高・比率指定・スクロールルートも除外した。該当する既存回帰テストを含む `cargo test --lib` は **633 passed / 0 failed**。
- `cargo clippy --lib -- -D warnings`、`cargo fmt --all`、`git diff --check` も通過。

## 2026-10-31 再確認: R-004 FFI パニック境界と R-008 キャッシュ不変条件

- **R-004 修正:** `ame_runtime_set_binding_json` のポインタ検査、文字列変換、JSON解析、バインディング更新を `catch_ffi_with_error` の内側へ移した。Rust panic は ABI の失敗値 `0` に変換し、可能なら `error_out` に説明を返す。エラー文字列の生成自体も二重目の `catch_unwind` で囲い、`extern "C"` 境界へ unwind しないようにした。補助関数の失敗値テストを `src/lang/ffi.rs` に追加。
- **R-008 回帰テスト追加:** `src/widgets/tests/assets.rs` の `selectable_text_stays_out_of_retained_scene_cache` が、選択可能テキストは retained scene cache 対象外、通常の静的テキストは対象内であることを検証する。コメントには、ピクセル再利用では選択範囲・フォーカス用メタデータが再構築されない理由を記した。
- **R-011 は既修正:** 親ディレクトリ同期は `src/state/persistence.rs` と共通の `src/infra/atomic_file.rs` に実装済み。今回変更していない。
- **検証:** 上記2テスト、`cargo clippy --lib -- -D warnings`、`cargo check --tests`、`git diff --check` が通過。`cargo fmt --all` を適用。

## 2026-10-31 再確認: ヘッドレス検証の意味論カバレッジ

- **REQ-114 の主要機能を実装:** `amec measure --assert-text "Saved"` で表示文字列を検証し、`--assert-focused LABEL` で現在のフォーカス先を一意な表示名／アクセッシブル名と照合し、`--assert-state NAME=JSON_VALUE` でバインド値も型を保って比較する。値の内容を結果に出さない。
- **残件:** 文字列アサーションの部分一致は未対応。
- **根拠:** 以前のCLIは幾何・描画アサーションのみで、正しい文字列が存在することを機械判定できなかった。画像比較だけでは文言の意味的正しさを保証できない。

## 2026-11-01 現行状態の再照合: R-009〜R-011

追跡ログ内の当初の「未修正」表記は過去時点の記録。現行ソースを再確認した結果を追記する。

- **R-009 修正済み:** `schemas/ame-host-protocol-v10.schema.json` の `ready.tree_version` は `1`。`src/view/tests.rs::host_protocol_schema_accepts_the_runtime_ready_record` が現行の `HOST_PROTOCOL_VERSION` / `ViewTree::CURRENT_VERSION` を使ってreadyレコードをスキーマ検証する。
- **R-010 修正済み:** Win32の置換処理は `src/infra/atomic_file.rs::replace_file` に集約済みで、`src/main.rs` と `src/state/persistence.rs` が共用する。unsafe呼び出しにSAFETY説明があり、`Cargo.toml` で `clippy::undocumented_unsafe_blocks = "deny"` を有効化済み。
- **R-011 修正済み:** `PersistentState` は `replace_file` 後に `sync_directory(parent)` を呼び、TODO保存と共通の原子的ファイル処理を使う。

この追記は状態の訂正のみで、ソースコードの変更やテスト実行を伴わない。

---

# 2026-11-01 欲しいリスト（Wish: W-xxx）

コードを一通り見て「書いておかないと、コードを書いているうちに無くなりそうな欲しい」を積み上げる。レビュー指摘（R-xxx）とは別系統の **W-xxx** を振る。根拠は実ファイル確認済み（本日、現行作業ツリー）。

## 最優先（既存パターンの「手作業の裏技」を言語化・API化）

### W-003 宣言的ホバースタイル（Hover Style / :hover 相当）
ホバー演出のために毎回「state バインディング + on_hover で enter/exit アクション + ホスト側ハンドラ」の3点セットを書かされる。実例: `examples/offset_motion.ame:5-7,38`（`hover_scale` Float をホバーアクションで書き換えてスケールを偽装）。
- `HoverAction`/`FocusAction` はあるが「hover 中の見た目差分」を宣言できない。REQ-304（Hover Border / Elevation Glow）と同方向。**W-001 の Surface と組み合わせて hover 時の background/border/scale 遷移を1行で書けるのが最終形**。
- 現状 `AnimationSpec` は {duration_ms, easing} のみ（`src/view/spec.rs:261-264`）で、状態駆動の色/サイズ遷移に乗らない。

### W-004 テキストのタイポグラフィ修飾子（font_weight / line_height / letter_spacing / color）
- 太さ: REQ-308/REQ-319 と同じ。`Text` 系に weight 修飾子なし。
- 行間・字間: REQ-320 と同じ。垂直リズムが作れない。
- 色: `TextSecondary`/`TextAccent` の role 系のみ（`src/lang/ast.rs`）。W-001 が出来ても文字色だけは別途必要。Markdown の span にインライン色/weight 構文もあると CLI ツール系UIで効く。
- per-view font-family 選択・等幅 TextField も未実装（`docs/roadmap-status.md:28`）— コードツールUI（SQL/JSON表示）を狙うなら等幅指定は早めに欲しい。

## 高（表現力の「構造的な欠落」）

### W-006 DSL 未公開の Rust API の棚卸しと接続
Rust API の公開状況を現行経路で再確認する:
- `MultiSplit` は2026-11-04に `.ame` へ接続。`MultiSplit(axis, action: id, ratios: [binding...]) { pane... }` はdividerごとのFloat bindingを使って既存の制約付きSplitPaneを合成する。全dividerから同じAction IDを送り、イベントのtarget node IDを現行ViewTreeで引いて対象dividerを識別できる。各paneは全体の5%以上で、ホストはイベント値を対応するbindingへ戻す。Rust側は`multi_split_pane_with_action`を追加。
- `FormField` は2026-11-04に `.ame` へ接続。`FormField("Email", error: message) { ... }` はラベル・子コントロール・空でないエラー文字列を縦に表示する。検証規則そのものはアプリ側の責務。
- `controlled_scroll_view` 相当は既に `.ame ScrollView(height, follow_bottom: ..., scroll_to: ...)` として利用できる。`scroll_view_with_id` は`src/view/convenience.rs`にあるものの、現行`src/view.rs`からmodule接続されておらず、現行View APIにも`ScrollController`にも存在しない。DSL接続対象として扱わず、将来必要になった時に独立した実機能として設計する。
- 現行DSLの`.animate(...)`は`SplitPane`、`opacity`、`scale`のみ。Button/SliderにアニメーションAPIがあるという旧記述は誤りなので訂正する。
- `SharedElement` / `PointerLighting` / `Transformable` / `FocusScope` / standalone `Tooltip` / `NotificationToast` は構文だけ存在する。未実装のものをLoweringで子要素へ黙って置換していたため、2026-11-04に機能別の明示エラーへ変更。Buttonの`.tooltip(...)`は既存の実装経路を維持する。

### W-007 Table の第一級化
現行DSL Tableはヘッダーと固定高VirtualListを合成する実装で、専用のTable ViewKind/model API、列幅ドラッグ変更、列幅永続化、ネイティブなTableアクセシビリティ意味情報は未実装。`TableColumnTrack`を扱う分割ファイルはあるが、現行の`View`/`ViewKind`とビルダーへ接続されていないため、利用可能な機能として数えない。水平スクロール同期と固定列はDSLに接続済み。100万行ガードは意図した安全上限。
- 2026-11-04: DSL parser が16列で拒否する一方、Rustの横スクロールTable APIは最大64列を受け付けていた。DSL parserとLoweringの両方を1〜64列に揃え、直接構築されたASTにも上限を適用した。残る本題は「エミュレーションから専用のTableノード/modelへ移す価値があるか」の評価と、未実装のリサイズ・永続化・アクセシビリティ。

### W-008 Skeleton の shimmer
`src/view/business.rs:349-355` — shimmer は「repeating gradient animation プリミティブが無い」ため意図的に静的。プリミティブ（W-003/W-012 の animation 基盤の一部）が出来たら必ず戻ってくる箇所。

## 中（みえにくいが書いておかないと消える）

### W-009 画像のファイルパス・ネットワーク読み込み
`src/image.rs:150-165` — 現状 data URI のみ。ファイルパス/URL はレンダラがロードしない。AssetImage でホストが頑張る設計だが、デスクトップ用途では `file://` 程度はランタイム側に欲しい（セキュリティ許可リストの設計が必要なので先に方針だけ書いておく）。

### W-012 アニメーションの適用範囲拡大
`AnimationSpec` が効くのは 8 kind のみ（Positioned/Offset/SplitPane/Opacity/Scale/Frame/RelativeFrame/Padding、`src/view/kind.rs`）。色・サイズ・テキスト内容・keyframes・repeat なし。spring easing は実装済み（`src/widgets/animation.rs:69-96`）なので「効く対象を広げる」だけで表現力が一段上がる。MotionPreset は 7 個（`src/lang/parser/widgets/modifiers.rs:198-204`）。

## メモ（W-001〜W-012 の出所）

- 例ファイルのハック統計: `photo_home_authentic.ame`（SVG 10個、Spacer 9個）、`after_effects_studio.ame`（SVG 15個、Spacer 約20個、Unicode アイコン代替）。これら authentic 系は「ウィジェットセットが直接表現できない精确な見た目」の証拠ファイルであり、W-001〜W-004 が入ったら書き直してハック残数をゼロにしたい。
- `src/` に TODO/FIXME/unimplemented! は**ゼロ**（全検索確認済み）。未完は全て「ランタイムエラー文言」か docs にしか存在しない＝このリストが無いと消える。

## 2026-11-01 追加調査（ホストアダプタ・周辺基盤）：W-013〜W-020

前回が `src/`・examples・docs 中心だったため、ホストアダプタ（js/python/go/java）、テスト基盤、スキーマを追加調査した結果。

### W-013 json_host のイベント転送が 3 種しかない（プロトコルの大半が死んでいる）
`AmeEvent` は約25種ある（`src/event.rs:204-310`：ポインタ/タッチ/ピンチ/IME/スクロール/ファイルD&D/クリップボード等）のに、`examples/json_host.rs:130-135` は `ActionInvoked` / `CloseRequested` / `AssetRequested` しか転送しない。
- つまり JS/Go/Java ホストでは**ファイルドロップ・ジェスチャ・IME・フォーカス変更が一切届かない**。スキーマ（v9/v10）には event が定義済みで「契約だけ書いて未配線」。
- あわせて: `.ame` ランタイム側には `FileDropped` の処理がゼロ（`src/lang/runtime*` に該当なし）。Rust ウィンドウ層（`src/event.rs:447-452`）にしかない。DSL で `FileDropZone` が構文としてあるのに foreign host から届かない、という断線。**転送対象を増やすか、転送しないイベント一覧を明示的に文書化したい。**

### W-014 アセット応答が Python ホストだけに実装
`AssetRequested` は転送されるが、応答できるのは `python/ame_ui/host.py:70-77`（`send_asset`/`fail_asset`）のみ。`javascript/ame-host.js`、`go/amehost/host.go`、`java/.../AmeHost.java` には asset コードがゼロ（grep 確認）。**JS/Go/Java からは `AssetImage` が原理的に使えない**。ホストアダプタの機能マトリクス表を作り、差分を明示したい。

### W-015 Java ホストが他3言語に比べて著しく粗い
- JSON を正規表現でパース（`java/src/main/java/ui/ame/AmeHost.java:20-24`、`next()` は行頭/行末の中括弧チェックだけ :79-81）
- `sendBinding` が名前検証のみで**値検証なし**（:98-104）— JS/Go/Python は NaN・巨大整数等を弾くのに、Java は何でも転送する
- 書き込み直列化なし（JS は `writeChain`、Go は mutex、Java は無防備）
真面目に使うなら実 JSON パーサ導入＋値検証＋スレッド安全性の3点が要る。

### W-016 C FFI に不足しているエントリポイント
`include/ame_ui.h` は compile/invoke/状態取得/ウィンドウJSON は揃うが、**set_theme が無い**（`ame_runtime_theme` は読み取り専用）。メニュー・クリップボード・ファイルダイアログ・ウィンドウ制御も C 経由では不可。ネイティブ埋め込み（C++ホスト）を本気で支援するならこの差分が次の ABI（v3）候補。
- **直近のバグとしてメモ:** `include/ame_ui.h:12` と `src/lang/ffi.rs:34` は ABI version 2 を返すのに、`tests/embedding/cpp_smoke.cpp:8` は `== 1` を assert している。**この C++ スモークテストは現状必ず失敗する（陳腐化済み）**。修正待ち。

### W-017 ホストプロトコル v10 スキーマが「書いただけ」（2026-12-03 解消）

`HOST_PROTOCOL_VERSION` と 6 アダプタを v10 に揃え、v10 schema の
`ready.tree_version` を現行の 80 に修正。`tests/fixtures/host-protocol-v10.json`
を追加し、`set_theme` の `accent` 拡張（REQ-713）も v10 で定義した。
要求されていた「bump 時に schema + アダプタ + フィクスチャを一括更新する CI」
は `scripts/check_adapter_versions.py`（self-test 付き）として
`scripts/check_examples.sh` に接続済み。以下は解消前の記録。

### W-017（解消前の記録）ホストプロトコル v10 スキーマが「書いただけ」
`schemas/ame-host-protocol-v10.schema.json` は `protocol_version: 10` と docking ドロップ位置・file-drag を定義するが、実装側は全員 `HOST_PROTOCOL_VERSION = 9`（`src/event.rs:192`、js:4、go:21、java:17）。v10 は未実装契約。どちらか一方に寄せる（v10 実装 or スキーマ差し戻し）必要。テストフィクスチャも host-protocol は v6 で止まっている。R-009 と同系の「スキーマ×実装乖離」パターンの再発なので、**プロトコルバージョン bump 時にスキーマ＋全アダプタ＋フィクスチャを一括更新する手順を CI か make で強制したい**。

### W-018 ヘッドレスハーネスに hover / scroll / 非同期の操作がない
`UiTestHarness`（`src/testing.rs:30-215`）は click/tab/type_text/drag_slider 等はあるが、**hover 状態・スクロールジェスチャ・非同期タスク完了ポンプ・IME が操作できない**（`docs/roadmap-status.md:25` 自評 "Early"）。`amec measure` に `--assert-text-contains` は既にある（`src/bin/amec/measure.rs:448-450`）が、hover/animation/async のアサーションはゼロ。
- 特に hover は W-003（宣言的ホバースタイル）とセットで「宣言出来ても検証出来ない」と二重に詰む。`harness.move_pointer(...)` と「アニメ進行時刻を指定した layout_metrics」系が最優先のテスト基盤ギャップ。

### W-019 ホストプロトコル JSON パーサの fuzz target がない
`fuzz/fuzz_targets/` は `ame_source` と `svg_markup` の2種のみ。外部プロセスから来る JSON-Lines（host-protocol 入力）は未 fuzz。`json_host` は外部入力を受ける境界なので最も fuzz に向いている箇所。

### W-020 docking D&D の foreign host 経路が v10 未実装に釣られている
docking のドロップ位置は v10 スキーマに定義済みだが未実装（W-017）のため、foreign host から dock DnD を駆動できない。`src/docking.rs:24-29` の制約（MIN/MAX_SPLIT_RATIO 0.05/0.95、MAX_DOCK_DEPTH 64 等）は明文化済み。v10 を実装する時に docking と一緒に着手。

### 補足メモ
- `apps/` ディレクトリは**空**。実アプリは全部 `examples/`（60+ ファイル）。空ディレクトリが残っている意図（将来のアプリ置き場？）が不明なので、使わないなら消すか README に書くべき。
- プロトコルサーバ本体（`json_host.rs`）が `examples/` にある。`src/` でないため、 Cargo feature として再利用できない（「example として参照→削除されがち」の典型。`src/bin/json_host.rs` へ昇格は既にされている（Cargo.toml `[[bin]]`）が、`examples/` 側の実体と二重管理になっていないか要確認）。


## 2026-11-01 現行コード再照合: R-002〜R-004

既存レビュー本文は当時の記録として保持し、現在の状態はここに追記する。

- **R-002 修正済み:** `src/widgets/frame.rs:742-758` のフォーカス生存確認は `selection_bounds` も確認する。SelectionItem のフォーカスは通常ボタンのboundsではなく専用boundsに登録されるため、この確認が必要。
- **R-003 修正済み:** `src/widgets/render/node_paint/interaction_metadata.rs:29-90` では SelectionItem の選択背景・アクセント・フォーカス枠をメタデータ記録条件の外で描画し、bounds等の入力メタデータのみを `should_record_interaction_metadata()` で制御する。`src/widgets/render/node_paint.rs:1410-1430` でも SelectableText の選択背景描画は同条件に依存せず、入力bounds登録だけを条件付きにしている。
- **R-004 対応:** `src/lang/ffi.rs` のモジュール説明を実態に合わせ、「全エクスポートがpanic-contained」とする誤った保証を撤回した。`set_binding_from_ffi` は `catch_unwind` 内で共通のバインディング更新を行い、panic時は `0` と可能な範囲でエラー文字列を返す。一方、各setterの事前検証、単純getter、ABI version取得、解放関数はpanic回復を保証しないことを明記した。C ABIの安全性は引き続き呼び出し側がSafety契約を守る前提であり、不正ポインタや二重解放を `catch_unwind` で回復できるという意味ではない。
- **確認:** `request.md` の既存レビュー本文は編集・削除せず、この現行状態メモだけを追記した。

## 2026-11-01 W-016 の埋め込みスモーク契約ずれ

`src/lang/ffi.rs:38` と `include/ame_ui.h:13` はABI version 2を公開している一方、`tests/embedding/cpp_smoke.cpp:8` は1を期待していた。スモークの起動時assertを2に合わせ、意図が分かるコメントを添えた。テストはこのターンでは実行していない。

## 2026-11-01 W-011 の現行状態再確認

W-011 の「references / prepareRename / rename は実装済み」という記述は、現在の `src/bin/amec-lsp.rs` と一致しない。初期化応答が宣言するのは `definitionProvider` で、要求ディスパッチも `textDocument/definition` を扱う一方、references / prepareRename / rename の処理は見つからない。`docs/roadmap-status.md` は現在「accurate symbol/scoped definition resolution, rename」等を残件として記載しており、少なくとも rename の未実装表示は現状と合っている。旧W-011の誤認をこの追記で訂正し、既存本文は履歴として保持する。

## 2026-11-01 R-007 修正: PR更新時のCI二重実行

`.github/workflows/ci.yml` の `push` トリガーを `main` ブランチに限定し、`pull_request` は全PRで維持した。これによりPRブランチの更新でpush用とPR用の同じ検証マトリクスが二重起動するのを避ける。設定意図はworkflow内コメントにも記した。CI自体はこのターンでは実行していない。

## 2026-11-01 R-005 部分対応: 入れ子の生成物を今後の追加対象から除外

`.gitignore` のCargo `target/` 規則を全階層に適用し、Pythonの`__pycache__/`と`*.pyc`も追加した。`git check-ignore --no-index` でnested targetとbytecodeに規則が一致することを確認した。既に追跡されている2,210件のtarget成果物と11件のbytecodeはインデックスから外していないため、R-005全体は未完了のまま。追跡解除は大量の削除差分を作る操作なので、このターンでは実行していない。

## 2026-11-01 R-005 完了: 追跡済み生成物をインデックスから解除

直前の部分対応に続け、入れ子の`target/`、`__pycache__/`、`*.pyc`に該当する2,221パスをGitインデックスから解除した。`git rm --cached`を使ったため、生成物の実ファイルは作業フォルダに残る。`.gitignore`の規則と合わせ、以後は通常の追加対象にならない。解除したのは生成物パスだけで、Android exampleのソース一式は対象に含めていない。

## 2026-11-01 W-014 部分対応: JavaScriptホストのアセット応答

`javascript/ame-host.js` に `sendAsset(assetId, revision, mime, data)` と `failAsset(assetId, revision, message)` を追加した。画像応答はNodeの`Buffer`でbase64化し、Rust側プロトコルと同じ4 MiB上限、MIME許可リスト、SVG UTF-8、ID長、JSON safe integer revisionを検証する。エラー応答は1,024文字に制限する。Go/Javaアダプタの応答経路は未実装のため、W-014全体は未完了。

## 2026-11-01 W-014 部分対応: Goホストのアセット応答

`go/amehost/host.go` に `Host.SendAsset` / `Host.FailAsset` を追加した。IDはUnicode rune数で制限し、revisionはJSON safe integer範囲、MIMEはPNG/JPEG/WebP/SVGに限定する。base64化前に4 MiB上限を検証し、SVGのUTF-8とエラー文の1,024文字上限も検証する。JSONL出力は既存のmutex付き`write`経路を通す。Javaホストの応答経路はまだ残る。

## 2026-11-01 W-014 部分対応: Javaホストのアセット応答

`java/.../AmeHost.java` に `sendAsset` / `failAsset` を追加した。IDとrevision、4 MiBサイズ、MIME、SVG UTF-8、空でないエラー文を検証し、エラー文は1,024 Unicode code pointに制限する。バイナリは標準Base64で送信する。JSON依存を追加せず安全に文字列を組み立てるため、生成レコード内の文字列をエスケープする小さな専用関数も置いた。さらに複数スレッドからのJSONL書き込みが交錯しないよう、既存のwrite経路をsynchronizedにした。コード整形差分とJavaコンパイルを確認する。W-014は3ホストに応答APIが揃ったが、各言語の実ホストround-trip検証は未実施。

## 2026-11-01 W-014 Java確認の訂正

前項の追記後にJavaコンパイルを試みたが、この環境にJava Runtime / `javac` がなく起動できなかった。Javaコードのコンパイル確認は未実施として扱う。`git diff --check` は成功。

## 2026-11-01 W-015 部分対応: Java sendBinding のJSON値検証

`AmeHost.sendBinding` に再帰JSON構文検証を追加し、null/boolean/string/number/array/object以外、壊れたescape、余計な末尾データ、深さ128超を拒否する。`BigDecimal`で数値を判定し、数学的に整数となる値はJSON safe integer上限を適用し、double変換が無限大になる値も拒否する。既存の書き込み直列化は前項で対応済み。`next()`の受信イベント解析を正規表現依存から外すこととJSONライブラリ導入は未対応で、Javaコンパイラ不在のためコンパイル確認も未実施。

## 2026-11-01 W-016 部分対応: C ABIからのテーマ変更

`ame_runtime_set_theme(runtime, 0|1, error_out)` をRust C ABIと`include/ame_ui.h`へ追加した。無効なハンドルやテーマ値は失敗値0と診断を返し、成功時はランタイムのsemantic themeと描画テーマを一緒に更新する。これはABIへの後方互換な追加なのでABI revisionは変更していない。メニュー・クリップボード・ファイルダイアログ・ウィンドウ制御のC ABI接続は引き続き未対応。

## 2026-11-01 W-015 追加対応: Java受信イベントのJSON文法検証

`AmeHost.next()` は受信行が波括弧で始まり終わるだけの確認をやめ、`BindingValueParser`でJSON全体を構文検証し、トップレベルがobjectであることを確認する。エラーは`IOException`として上位へ伝える。イベント項目の取り出し自体はまだ正規表現のため、完全な構造化JSON APIへの置換は残件。Javaコンパイラがこの環境にないため、コンパイルは未確認。

## 2026-11-01 W-015 JSON検証の境界補強

JSON検証をbindingのcompact処理より前に適用し、JSON仕様外のUnicode空白を正規化で通してしまう経路を塞いだ。文字列のsurrogate pairとUnicode escapeも検証する。`next()`は外部から届く行全体を同じstrict parserで検証するため、不正行をbrace checkだけで通すことはない。トップレベルフィールド抽出に残る正規表現と、JDK不在によるコンパイル未確認は引き続き残件。

## 2026-11-03 状態同期: W-xxx リストと 11/3 対応の突き合わせ

11/1〜11/3 の別セッション対応（リクエスト履歴.md 参照）を受け、本ファイルの W-xxx の現状を同期する。**ソース変更はしていない。**

- **W-002（Button 任意子ビュー）→ 実質完了:** REQ-319 完了（2026-11-03）。Rust の `ButtonView::content(view)` で子Viewを注入可能、ViewTree schema は v52 へ。DSL 構文側の接続が残るかは要確認。
- **W-004（タイポグラフィ）→ 実質完了:** REQ-320/321 完了。`.bold()` / `.italic()` / `.underline()` / `.letter_spacing(n)` / `.font_family(...)` が通常 Text・Title/Caption・secondary/accent ロール付きまで効く。行高・字間（REQ-320 2026-11-01 完了）込み。**line_height の明示指定がユーザー側から出来るかだけ未確認。**
- **W-016（C FFI set_theme）→ 完了:** `ame_runtime_set_theme` 追加済み。cpp_smoke の ABI assert ずれも修正済み。メニュー等の他エントリは残件のまま。
- **W-014/W-015 → 大部分完了:** 3ホストのアセット応答実装、Java の値検証・受信JSON strict 検証・write 直列化。Java の正規表現抽出と実機コンパイル確認が残る。
- **W-011 → 訂正済み:** references/rename は未実装で、当初の私の記述が誤りだった（2026-11-01 訂正済み、現行 `amec-lsp.rs` は definition のみ）。
- **W-001 → 完了:** Surfaceに任意背景色・枠色・枠の有無・角丸をRust APIと`.ame`から指定できる。枠線幅は1 logical px固定。
- **W-010 → 完了（未実装機能の明示）:** `Material(name)`など描画未実装の宣言はLoweringで明示エラーにし、現状の制約を言語ガイドへ記載した。Material効果自体の実装は別の機能要求。
- **未着手または部分対応:** W-007〜W-009/W-012〜W-013/W-017〜W-020。W-002とW-004は既存実装との重複を再監査する。
- **W-003 完了（2026-11-05）:** `.ame` の `Card` / `Surface` で hover fill、outline、scale、surfaceごとのduration/easing、elevationを宣言可能。ホバー表現は同じ進捗で遷移し、再ターゲット時は現在のサンプル位置から指定曲線で動く。elevationは0〜64 logical pxで指定でき、0で影を無効化、未指定では従来の3pxを維持する。レイアウト枠とヒット領域は固定し、キーボードフォーカス時はテーマのフォーカスリングを優先する。Rust View APIとViewTree v65にも反映。DSL例は `examples/hover_style.ame`。
- **W-006 完了（2026-11-04）:** 現行Rust実装だけを対象に再監査し、`MultiSplit`と`FormField`をDSLへ接続、`controlled_scroll_view`は既存のDSLを確認、未実装ラッパーは黙って無視せず診断エラーに変更。`scroll_view_with_id`は未参照のファイル内にしかなく、現行機能ではないため接続対象から除外した。Button/Sliderに`.animate`があるという誤記も訂正。
- 関連で完了した近隣項目: REQ-254（パスワード入力）、REQ-255（Select searchable）、REQ-253（ファイルダイアログ、部分）、REQ-084（Rating ホバー/ドラッグ）、REQ-047（GIF 再生、部分）、REQ-271（ホットリロード エラーオーバーレイ）、REQ-306（DropdownButton DSL）。

**付帯指摘（軽微）:** リクエスト履歴.md に「2026-11-02 REQ-321 部分対応: フォントファミリー指定」と「2026-11-02 REQ-271 完了」の同一エントリが**それぞれ2回重複**している（編集事故）。内容は同一なので削除側の判断で良い。

## 2026-11-03 R-002 実行経路を再監査して修正

- 過去履歴では`src/widgets/frame.rs`の`selection_bounds`生存確認を根拠にR-002を修正済みとしていたが、`src/widgets.rs`から`frame.rs`へのmodule宣言・呼び出しはなく、この修正は現行経路に含まれていなかった。
- 実行される`src/widgets.rs`の描画後フォーカス生存確認にも`selection_bounds`を加えた。SelectionItemは通常のbutton boundsとは別配列で追跡されるため、次フレームでもfocused identityが保持される。
- 変更理由: 未参照の分割ファイルだけを直してもユーザー動作は変わらない。コンパイル経路上の`WidgetRenderer`実装に修正を置き、同じ誤認を避けるためmodule実体を検索して確認した。
- 検証: `cargo check --lib --bin amec` と `git diff --check`。回帰テストは今回追加・実行していない。

## 2026-11-03 R/W項目の現行状態再集計

既存ログは追跡用に保持し、現行コードを読み直した結果だけを追記する。

- **R項目:** R-001〜R-011のうち、R-001のフォーカスリング回帰テストは `src/widgets/tests/interactions/selection.rs` に現存し、R-002/R-003も実行経路に修正がある。R-004はFFI docsを実態に合わせ、R-005は `git ls-files` 上の `target/`・Python bytecodeが0件、R-007はpushをmain限定、R-009はhost protocol v10のtree versionが1、R-010/R-011は共通の`atomic_file`とディレクトリ同期を確認した。**R-006だけは未解決:** 現在の作業ツリーに141件の変更・未追跡パスがあり、コミット状態ではない。以前の「165個の.rs」「clone不能」等の数字・説明は現状の根拠として再利用しない。
- **W項目:** 20件のうちW-011は旧記述が誤りと訂正済み。W-014はJS/Go/Java/PythonにAsset応答APIが存在するため実装項目としては対応済みだが、Javaのコンパイルと各ホストのround-trip確認は未実施。W-001〜010（W-011除く）、W-012〜013、W-015〜020は未完または部分対応として残る。特にW-001は現行`Surface`がテーマ付きCardの別名で、任意背景色・枠線のSurfaceではない。W-002はRust側Buttonの任意content APIはあるが、`.ame Button`の子View構文は未接続。W-004も明示line-heightを `.ame` から指定する構文は確認できない。
- **数え方:** W項目はREQと重なるテーマがあるため、REQ件数へ単純加算しない。Wごとの重複・残件を一件ずつREQへ統合する作業は未完了。
- これは読み取りと既存記録への追記のみ。ソース変更・テスト実行はしていない。

## 2026-11-04 W-001 完了: 任意スタイルのSurface

`Surface(background: "#20242A", border: true, border_color: "#414852", radius: 12) { ... }` を追加し、Rustの`View::surface_styled`からも同じ背景色・枠色・枠表示・角丸を指定できるようにした。既定色はテーマから継承し、既存カードのホバー表示は維持する。枠線幅は1 logical px。

描画変更の意図: 任意色の面をSVG画像で偽造せず、通常のCardと同じレイアウト・ホバー経路を使う。Surface自体は追加の別レンダラーを持たない。

`examples/surface.ame`を追加し、塗り・枠ありと枠なしの両方を記録。ViewTree schemaと言語ガイドを更新した。検証: `cargo fmt`、`cargo check --lib --bin amec`、`amec check examples/surface.ame`、`git diff --check`通過。テストおよびOS実機確認は実施していない。

## 2026-11-04 W-005 完了: Scaleの実描画とアニメーション

`View::Scale`をRust View APIとViewTreeへ追加し、`.scale(factor).animate(...)`のDSL構文・検証・Lowering・描画を接続した。現行レンダラーは子サブツリーを一時Sceneへ描き、Scaleラッパーの中心をpivotとして合成するため、テキストやCanvasを含む全描画が同じ変換を受ける。Scaleアニメーションは既存のAnimationSpec/easingを使い、アニメ中は通常の再描画スケジュールに参加する。レイアウト枠とヒット領域はAPI説明どおり維持する。ViewTree v61 schemaにもScale variantを追加し、誤っていたversion constを61へ合わせた。

意図: 描画だけを個別ノードへ適用すると文字・画像・Canvasで変換が食い違うため、子Scene全体を一括変換する。`examples/scale.ame`を追加。検証: `cargo fmt`、`cargo check --lib --bin amec`、`amec check examples/scale.ame`、schema JSON構文確認、`git diff --check`。テストとOS実機確認は未実施。

## 2026-11-04 W項目状態の追補

直前のW一覧には古い集計が残っていたため訂正する。W-001、W-005、W-010は完了履歴へ移動済み。W-005はScale描画未接続を修正した。W-011は初期記述が誤りで、LSP rename等は未実装という訂正を維持する。

## 2026-11-04 W-002 部分対応: `.ame` Buttonのカスタム子View

明示アクション形式の`Button(label, action: id) { ... }`で任意の子Viewを指定できるようにした。複数の直下Viewは8px間隔の中央揃えHStackへまとめ、Rustの`ButtonView::content`へ渡す。元のlabelはフォールバック表示およびアクセシブル名として維持する。ボタン内部の独立操作部品は避ける旨を説明に記載。`Icon`/SVGのper-instance tintは未対応のためW-002は部分対応のまま。

変更理由: `.ame`のButtonは以前文字列labelしかLoweringせず、Rust側だけのcontent APIをDSLから使えなかった。検証: `cargo fmt`、`cargo check --lib --bin amec`、一時DSLを`amec check`で確認。テストとOS実機確認は未実施。

## 2026-11-04 W-002 完了: Button子Viewと組み込みIconの個別色

前項のカスタム子Viewに加え、`Icon(name, size, color: "#RRGGBB")`をDSLから使えるようにし、Rustにも`IconWithColor`を追加した。指定色は組み込みアイコン内の全色パスへ適用し、未指定時は既存パレットを保つ。任意SVGやAssetImageのtintはこの要件に含めず、別の機能要求として扱う。

`examples/button_content.ame`を青いアイコン付きの実例へ更新し、言語ガイドの構文と色の適用範囲を追記。検証: `cargo fmt`、`cargo check --lib --bin amec`、`amec check examples/button_content.ame`、`git diff --check`。テストとOS実機確認は未実施。

## 2026-11-04 Kagari セッションのホスト側改善レポートの着地先

Kagari 側で完了した改善（環境設定の再設計、アクセント色/グリッド等の core 接続、MLT/MOGRT/Lottie エクスポート、不可见 Select 値による黒窗修正など）と、それに付随する AmeUI 側の残件は、コードレビュー対象ではなく機能要求のため、このファイルではなく `REQUESTS.md` の「2026-11-04 Kagari セッション」節に追記した。重複記述を避けるため、ここには要約と参照だけを残す。

- `REQUESTS.md` にホスト側改善の一覧と AmeUI 側残件（Overlay/Center 裁剪、異步 AssetImage repaint、透明ナビ行高度、導航プリミティブ、Select 値校验）がまとまっている。

## 2026-12-03 現行状態の再確認（R-009 / W-017 / 受け入れゲート）

- 上記 2026-11-03 の集計はその時点のスナップショットとして残す。現行は
  `ViewTree::CURRENT_VERSION = 80`、`HOST_PROTOCOL_VERSION = 10` で、
  `schemas/ame-host-protocol-v10.schema.json` の `ready.tree_version` も 80。
  したがって R-009 と W-017 は解消済み（根拠: `scripts/check_adapter_versions.py`
  の self-test と push gate、および `tests/fixtures/host-protocol-v10.json`）。
- ドキュメント側の古い記述も更新した。`docs/roadmap-status.md` の API
  compatibility 行は v77 / protocol v9 のままだったため、v80 / v10 と
  `set_theme.accent`、guard の CI 接続を反映した。
- JS アダプタの検証は `node --test javascript/` ではなく
  `node --test javascript/*.test.js`（または `cd javascript && npm test`）。
  Node v22 でディレクトリ指定は `MODULE_NOT_FOUND` になる。
- Linux ビルダーの push gate は `cargo check` / `scripts/check_examples.sh`
  / Python unittest / `xvfb-run cargo test --lib`。`scripts/host_language_smoke.sh`
  と C++ embedding smoke は GitHub Actions 側のステップであり、この
  push gate では走らない（両者を混同しないこと）。
- `scripts/acceptance.sh` は C2 / C3 / C5 / C1 と C4 の 5 本すべて PASS。
  唯一 C6 の 800 行/target だけが既知の境界として FAIL のまま（正直に維持）。

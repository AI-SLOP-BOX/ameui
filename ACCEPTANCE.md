# AmeUI 受け入れ基準（"完全に完璧" の定義）

感覚ではなく、以下をすべて機械的に満たしたときだけ「常用して困らない」と呼ぶ。
`scripts/acceptance.sh` がこの一覧を実行する。

| ID | 基準 | 検証手段 | 合格条件 |
|---|---|---|---|
| C1 | CI が緑 | Linux CI ログ | `UNIT TEST OK` かつ `done` |
| C2 | 全ローカルテストが緑 | `cargo test --lib` / `measurement` / `codegen_cli` / `cli_e2e` / `req547_cli` | すべて `0 failed` |
| C3 | examples ゲートが緑 | `scripts/check_examples.sh` | `amec check` / `measure` / wasm / `cargo test --examples` すべて PASS |
| C4 | 旗艦画面の実ピクセル E2E が緑 | `tools/*_e2e.py` 5 本 | `FILER` / `FILER_ACTIONS` / `VISUAL` / `STANDARD_VISUAL` / `CONTROL_CENTER_MAC` すべて PASS |
| C5 | dead capability が無い | `tests/acceptance_dead_capability.rs` | 宣言した全機能がテスト・example・CLI のいずれかから到達可能 |
| C6 | 800 行制約 | `wc -l` 走査 | 全 `.rs` が 800 行以下 |
| C7 | 環境先回り | `scripts/preflight.sh` | 全ビルド/CI エントリポイントで先に実行され、容量・SSH・CI 異常を検知/是正する |

## 既知の境界（正直に明示）

- **Vello 0.11 の atlas zero-copy** は API 上存在しない。REQ-541 は `Rgba16Float` を
  `CanvasContext::composite_hdr_texture` から直接 wgpu ターゲットへ合成する経路で満たし、
  atlas に対する zero-copy 要求は `CanvasTexturePlan::Unsupported` として理由付きで拒否する。
- **ランチャー** は利用者から明示的に削除を指示されたため存在しない。Raycast 風パレットを
  復活させて「Spotlight より良い」と主張することはしない。

新しい要望が `リクエスト.md` に追記されたら、この表に受け入れ基準を追加し、
`リクエスト履歴.md` に完了記録を残してから C1〜C7 を再実行する。

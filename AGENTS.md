# Ultra Feedback Suppressor

ハウリングを検出し、その周波数だけを自動でカットするオーディオプラグイン（VST3、AU）。Rustのフレームワーク volund で作る。

- 設計と決定事項：`docs/DESIGN.md`。仕様を変えるときは、先にここを直す。
- volundの書き方：`volund docs guide --lang ja`

## 直す場所

| ファイル | 中身 |
| --- | --- |
| `volund.toml` | 製品の情報、パラメータ、画面の配置 |
| `src/detect.rs` | 検出器とノッチの状態遷移。検出条件は `TUNING` |
| `src/judge.rs`・`src/judge.bin` | AI判定と、学習した重み。学習は `training/`、手順は `docs/DESIGN.md` 5.5 |
| `src/shape.rs`・`src/solve.rs`・`src/bank.rs` | Strength、GR分配（NNLS）、EQバンク |
| `src/rehearse.rs` | ハウリング取り。固定ノッチの追加、深さ、終わる条件 |
| `src/engine.rs` | 上の部品をつなぐ。volundに依存しない |
| `src/parts.rs`・`src/telemetry.rs` | 画面の部品と、画面へ送る値 |
| `src/language.rs` | 画面の言語（英語と日本語）と、その保存 |
| `src/tests.rs` | DSPのテスト。閉ループのハウリング試験を含む |

`volund.lock` と `Cargo.lock` は手で直さず、コミットする。`build/` はコミットしない。

## 決まり

- どの周波数も持ち上げない。レイテンシーは0サンプル。
- オーディオスレッド（`control`・`process`・`reset`）でメモリ確保、ロック、ファイル操作をしない。
- `unsafe` を使わない。
- `src/judge.bin` と `tests/judge.bin` は `training/fit.py` が書く。手で直さない。
- 検出条件を変えたら、話し声での誤検出と、閉ループでの抑制の両方を測り直し、`docs/DESIGN.md` 5.3と6章の数値を更新する。
- 警告色は、人がchフェーダーを下げる必要があるときだけに使う。
- 画面・ドキュメントは、PAとミキシングの用語で統一する。
- 公開する説明は英語を基本にし、日本語に切り替えて読めるようにする。`README.md`（日本語は `README.ja.md`）、`docs/RELEASE.md`（日本語は折りたたみ）、`docs/INSTALL.txt`（英語の下に日本語）。同じ内容にそろえる。
- `plugin.id`、`maker.code`、パラメータの `id`・範囲は、公開したら変えない。

## 進め方

1. volundを入れる：`cargo install --locked --git https://github.com/kajisho5/volund --rev <build.ymlのVOLUND>`。Rustのバージョンも `build.yml` に合わせる。
2. `volund check` → `volund forge` → `cargo test --release` → `volund temper --quick` の順に通す。
3. リリースは `volund.toml` の `version` を上げてmainに入れる。CIがWindows・macOSの検査を通したあとに作る。
4. 正式リリースのときは、`volund temper` のあとに `volund temper --record` を実行し、`tests/states/` をコミットする。

macOS版の署名と公証は、runway の共通ワークフロー `mac-notarize` を `build.yml` から呼ぶ。鍵はrunwayの `repos.txt` から配られる。ビルドと検査は、volund専用の共通ワークフローがないため `build.yml` に書いてある。

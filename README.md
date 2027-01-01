# Ultra Feedback Suppressor

ハウリングを検出し、その周波数だけを自動でカットするプラグイン（VST3、AU）。YAMAHA DM3、DM7、QL1などの卓から、パソコンのVST3ホストを通して、マイクのチャンネルにインサートして使う。

![画面](docs/design/screen.png)

- レイテンシー0サンプル、mono／stereo、22.05〜192 kHz
- ノッチは同時に16か所、最大GRは−30 dB。どの周波数もブーストしない
- GRが上限に達するか、ノッチを使い切ると、警告色でchフェーダーを下げるよう表示する

**試用バージョン。** 話し声のマイク向けに調整してある。歌や楽器の持続音は、ハウリングと間違えてカットすることがある。卓の実機、DAW、実際の音響での動作は未確認なので、本番の前に必ず試すこと。

| 操作 | 内容 |
| --- | --- |
| Strength | 抑制の強さ。下げるほどノッチが浅くなり、0 %でカットしない |
| Mute | 出力を止める。検出は続ける |
| Bypass | 原音をそのまま通す |

ダウンロードは[リリース](https://github.com/kajisho5/ultra-feedback-Suppressor/releases)、入れ方は [`docs/INSTALL.txt`](docs/INSTALL.txt)、設計は [`docs/DESIGN.md`](docs/DESIGN.md)。

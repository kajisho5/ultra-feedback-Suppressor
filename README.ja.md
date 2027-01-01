# Ultra Feedback Suppressor

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/logo/logo-dark.svg">
  <img src="docs/logo/logo.svg" width="400" alt="Ultra Feedback Suppressor logo">
</picture>

[English](README.md) / 日本語

ハウリングを検出し、その周波数だけを自動でカットするプラグイン（VST3、AU）。YAMAHA DM3、DM7、QL1などの卓から、パソコンのVST3ホストを通して、マイクのチャンネルにインサートして使う。

![画面](docs/design/screen.png)

- レイテンシー0サンプル、mono／stereo、22.05〜192 kHz
- ノッチは同時に16か所、最大GRは−30 dB。どの周波数もブーストしない
- 一度止めた周波数が鳴り直すと、ノッチを長く保つ（2秒、8秒、32秒）
- 小さなAIがハウリングと歌・楽器を聞き分け、歌や楽器を深くカットしにくくする。インターネット接続は使わない
- ハウリング取り：リハでchフェーダーを上げながら鳴った周波数を見つけ、浅いノッチを最大8本固定する。本番で鳴る回数が減る
- GRが上限に達するか、ノッチを使い切ると、警告色でchフェーダーを下げるよう表示する

**試用バージョン。** 話し声のマイク向けに調整してある。歌や楽器では、持続音に浅いカット（−6 dBまで）が入り、2秒以上伸ばした音などは深くカットすることがある。DAWはLinux版のREAPERでだけ確かめた。卓の実機と実際の音響での動作は未確認なので、本番の前に必ず試すこと。

| 操作 | 内容 |
| --- | --- |
| Strength | 抑制の強さ。下げるほどノッチが浅くなり、0 %でカットしない |
| Mute | 出力を止める。検出は続ける |
| Bypass | 原音をそのまま通す |
| Ring Out（ハウリング取り） | 長押しで始め、もう一度の長押しで終える。使い方は下 |
| Clear All（全消去） | 長押しで、固定ノッチを全部消す |
| English / 日本語 | 状態と警告の文の言語を切り替える。設定は、そのパソコンで開く全部の画面に効く |

## ハウリング取り

1. マイクを本番の位置に置き、しゃべらずに「Ring Out」を長押しする。
2. chフェーダーをゆっくり上げる。鳴った周波数が自動で止まり、固定ノッチになる。
3. 8本が入るか、もう一度長押しすると終わる。
4. 画面の指示どおり、chフェーダーを6 dB下げる。

固定ノッチは、ホストのプロジェクトに保存される。マイクの位置が変わると効果が落ちるので、リハをやり直す。効果はシミュレーションでだけ確かめてあり、数値は [`docs/DESIGN.md`](docs/DESIGN.md) の4.11章にある。

ダウンロードは[リリース](https://github.com/kajisho5/ultra-feedback-Suppressor/releases)、入れ方は [`docs/INSTALL.txt`](docs/INSTALL.txt)、設計は [`docs/DESIGN.md`](docs/DESIGN.md)。

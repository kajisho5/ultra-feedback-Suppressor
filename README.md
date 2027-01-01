# Ultra Feedback Suppressor

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/logo/logo-dark.svg">
  <img src="docs/logo/logo.svg" width="400" alt="Ultra Feedback Suppressor logo">
</picture>

[English](#english) / [日本語](#日本語)

![Screenshot / 画面](docs/design/screen.png)

## English

A plugin (VST3, AU) that detects acoustic feedback and automatically cuts only that frequency. Insert it on a microphone channel of a console such as the YAMAHA DM3, DM7 or QL1, through a VST3 host on a computer.

- Zero samples of latency, mono / stereo, 22.05–192 kHz
- Up to 16 notches at once, with up to −30 dB of gain reduction. It never boosts any frequency
- If a frequency rings again after it was stopped, the notch is held longer (2, 8, then 32 seconds)
- A small AI model tells feedback from singing and instruments, so they are less likely to be cut deeply. No internet connection is used
- Ring-out (ハウリング取り): raise the channel fader during soundcheck, and the plugin finds the frequencies that ring and sets up to 8 shallow fixed notches. Feedback then occurs less often during the show
- When gain reduction reaches its limit or all notches are in use, a warning color tells you to lower the channel fader

**This is a trial version.** It is tuned for speech microphones. On singing and instruments, sustained notes get shallow cuts (down to −6 dB), and notes held for more than 2 seconds may be cut deeply. The only DAW tested so far is REAPER on Linux. It has not been tested with a real console or in a real room, so always try it before a show. Some of the on-screen text is in Japanese only.

| Control | What it does |
| --- | --- |
| Strength | Amount of suppression. Lower values make the notches shallower, and 0 % makes no cuts |
| Mute | Silences the output. Detection keeps running |
| Bypass | Passes the original sound through |
| ハウリング取り (Ring-out) | Press and hold to start, press and hold again to stop. See below |
| 全消去 (Clear all) | Press and hold to remove all fixed notches |

### Ring-out

1. Place the microphone where it will be used. Without speaking into it, press and hold ハウリング取り.
2. Raise the channel fader slowly. Each frequency that rings is stopped automatically and becomes a fixed notch.
3. It ends when all 8 notches are set, or when you press and hold the button again.
4. Lower the channel fader by 6 dB, as shown on the screen.

Fixed notches are saved in the host's project. They work less well if the microphone moves, so run the ring-out again when it does. The effect has been confirmed in simulation only. The figures are in section 4.11 of [`docs/DESIGN.md`](docs/DESIGN.md) (Japanese).

Download it from [Releases](https://github.com/kajisho5/ultra-feedback-Suppressor/releases). See [`docs/INSTALL.txt`](docs/INSTALL.txt) for installation and [`docs/DESIGN.md`](docs/DESIGN.md) for the design (both in Japanese).

## 日本語

ハウリングを検出し、その周波数だけを自動でカットするプラグイン（VST3、AU）。YAMAHA DM3、DM7、QL1などの卓から、パソコンのVST3ホストを通して、マイクのチャンネルにインサートして使う。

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
| ハウリング取り | 長押しで始め、もう一度の長押しで終える。使い方は下 |
| 全消去 | 長押しで、固定ノッチを全部消す |

### ハウリング取り

1. マイクを本番の位置に置き、しゃべらずに「ハウリング取り」を長押しする。
2. chフェーダーをゆっくり上げる。鳴った周波数が自動で止まり、固定ノッチになる。
3. 8本が入るか、もう一度長押しすると終わる。
4. 画面の指示どおり、chフェーダーを6 dB下げる。

固定ノッチは、ホストのプロジェクトに保存される。マイクの位置が変わると効果が落ちるので、リハをやり直す。効果はシミュレーションでだけ確かめてあり、数値は [`docs/DESIGN.md`](docs/DESIGN.md) の4.11章にある。

ダウンロードは[リリース](https://github.com/kajisho5/ultra-feedback-Suppressor/releases)、入れ方は [`docs/INSTALL.txt`](docs/INSTALL.txt)、設計は [`docs/DESIGN.md`](docs/DESIGN.md)。

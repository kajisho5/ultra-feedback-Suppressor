The sixth trial version. The screen is now in English, and you can switch it to Japanese. Sound processing is the same as in v0.4.0.

- **Language switch:** press "English / 日本語" at the upper right. It changes the status and warning messages in every instance on the computer, and the setting is kept for the next time. Button names stay in English
- **Renamed buttons:** ハウリング取り is now Ring Out, and 全消去 is now Clear All. They work as before

Changes made in v0.4.0 (if you are updating from v0.3.0 or earlier):

- **Feedback returns less often:** when the same frequency rings again, the notch is held longer: 2, 8, then 32 seconds. With the gain 9 dB above the point where feedback would normally start, the number of stable rooms in a 160-room simulation rose from 95 (v0.3.0) to 136
- **Voices are thinned less:** low-frequency notches are narrower. The notch at 150 Hz went from about 1.8 octaves wide to about 1.0 octave
- Existing projects open as they are

Before you use it:

- **For speech microphones.** Singing and instruments still get shallow cuts, and notes held for more than 2 seconds may be cut deeply
- When running many instances at 96 kHz, set the buffer to 128 samples or more
- A notch at a frequency that rang repeatedly can remain for up to about 35 seconds after you lower the channel fader
- **Intended as an insert on microphone channels of the YAMAHA DM3, DM7 and QL1.** Connection steps are in `README.txt`
- **Not tested:** real consoles, VST Rack, and real feedback with a microphone and loudspeakers. All results come from simulation. Always try it before a show
- The macOS version is signed and notarized by Apple. The Windows version is not signed

<details>
<summary>日本語</summary>

6回目の試用バージョン。画面の文が英語になり、日本語に切り替えられる。音の処理は、v0.4.0と同じ。

- **言語の切り替え：** 右上の「English / 日本語」を押す。状態と警告の文が、そのパソコンで開く全部の画面で切り替わり、次に開いたときも同じ言語になる。ボタンの名前は英語のまま
- **ボタン名の変更：** 「ハウリング取り」はRing Out、「全消去」はClear Allになった。使い方は同じ

v0.4.0で変わった点（v0.3.0以前から入れ替えるとき）：

- **鳴り直しが減った：** 同じ周波数が鳴り直すと、ノッチを2秒、8秒、32秒と長く保つ。通常なら鳴り始めるゲインから9 dB上げたとき、シミュレーションの160室中、安定した部屋がv0.3.0の95室から136室に増えた
- **声が痩せにくくなった：** 低域のノッチを狭くした。150 Hzのノッチの幅は、約1.8オクターブから約1.0オクターブになった
- これまでのプロジェクトはそのまま開ける

使うときの注意：

- **話し声のマイク向け。** 歌や楽器にも浅いカットは入り、2秒以上伸ばした音などは深くカットすることがある
- 96 kHzでたくさん並べるときは、バッファを128サンプル以上にする
- 何度も鳴った周波数のノッチは、chフェーダーを下げたあとも最長で約35秒残る
- **YAMAHA DM3、DM7、QL1の、マイクのチャンネルへのインサートを想定。** つなぎ方は `README.txt`
- **未確認：** 卓の実機、VST Rack、マイク・スピーカーでの実際のハウリング。効果はすべてシミュレーションで確かめた。本番の前に必ず試すこと
- macOS版は、Appleの署名と公証を済ませてある。Windows版は署名していない

</details>

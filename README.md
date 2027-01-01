# Ultra Feedback Suppressor

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/logo/logo-dark.svg">
  <img src="docs/logo/logo.svg" width="400" alt="Ultra Feedback Suppressor logo">
</picture>

English / [日本語](README.ja.md)

A plugin (VST3, AU) that detects acoustic feedback and automatically cuts only that frequency. Insert it on a microphone channel of a console such as the YAMAHA DM3, DM7 or QL1, through a VST3 host on a computer.

![Screenshot](docs/design/screen.png)

- Zero samples of latency, mono / stereo, 22.05–192 kHz
- Up to 16 notches at once, with up to −30 dB of gain reduction. It never boosts any frequency
- If a frequency rings again after it was stopped, the notch is held longer (2, 8, then 32 seconds)
- A small AI model tells feedback from singing and instruments, so they are less likely to be cut deeply. No internet connection is used
- Ring Out: raise the channel fader during soundcheck, and the plugin finds the frequencies that ring and sets up to 8 shallow fixed notches. Feedback then occurs less often during the show
- When gain reduction reaches its limit or all notches are in use, a warning color tells you to lower the channel fader

**This is a trial version.** It is tuned for speech microphones. On singing and instruments, sustained notes get shallow cuts (down to −6 dB), and notes held for more than 2 seconds may be cut deeply. The only DAW tested so far is REAPER on Linux. It has not been tested with a real console or in a real room, so always try it before a show.

| Control | What it does |
| --- | --- |
| Strength | Amount of suppression. Lower values make the notches shallower, and 0 % makes no cuts |
| Mute | Silences the output. Detection keeps running |
| Bypass | Passes the original sound through |
| Ring Out | Press and hold to start, press and hold again to stop. See below |
| Clear All | Press and hold to remove all fixed notches |
| English / 日本語 | Switches the language of the status and warning messages. The setting is shared by every instance on the computer |

## Ring Out

1. Place the microphone where it will be used. Without speaking into it, press and hold Ring Out.
2. Raise the channel fader slowly. Each frequency that rings is stopped automatically and becomes a fixed notch.
3. It ends when all 8 notches are set, or when you press and hold the button again.
4. Lower the channel fader by 6 dB, as shown on the screen.

Fixed notches are saved in the host's project. They work less well if the microphone moves, so run the ring-out again when it does. The effect has been confirmed in simulation only. The figures are in section 4.11 of [`docs/DESIGN.md`](docs/DESIGN.md) (Japanese).

Download it from [Releases](https://github.com/kajisho5/ultra-feedback-Suppressor/releases). See [`docs/INSTALL.txt`](docs/INSTALL.txt) for installation and [`docs/DESIGN.md`](docs/DESIGN.md) for the design (Japanese).

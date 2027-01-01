//! ハウリングの検出と、ノッチの状態遷移（docs/DESIGN.md 4.3、4.4）

use crate::judge::{FACTS, Judge, Past, SPAN};
use crate::layout::gap_after;
use crate::shape::{FLOOR_DB, before_strength, strength};

/// 同時に入れられるノッチの数
pub const MOST: usize = 16;
/// 同時に追えるピークの数
const TRACKS: usize = 48;
/// これより低い周波数は調べない。電源ハム（50、60 Hz）を避ける
const LOWEST: f32 = 70.0;

/// 電源ハムの倍音とみなす範囲（Hz）と、上限の周波数
const HUM: (f32, f32) = (2.5, 620.0);
/// ハムの倍音の周波数でも、これより大きければハムとみなさない（dBFS）
const HUM_LOUD: f32 = -20.0;
/// ハムの倍音の周波数では、これだけ育ったものだけに新しいノッチを入れる（dB）
const HUM_GROWN: f32 = 6.0;
/// 育ったかどうかは、窓が音で埋まったあとの、この時間から測る（秒）
const SETTLED: f32 = 0.05;
/// 自動ノッチがこれより深くなったら、鳴ったとみなす（dB）
const RANG: f32 = -3.0;
/// ハウリング取りの間の、ホールド（秒）とリリース（dB/s）。固定ノッチだけで足りるかを早く確かめるため、すぐに戻す
const QUICK: (f32, f32) = (0.3, 60.0);
/// 空きノッチがなかったことを、画面に出し続ける時間（秒）
const FULL: f32 = 0.5;

/// 判定がハウリングと出るまでの、カットの下限（dB）。Strengthを掛けたあとの、実際に掛かる深さ
const SHALLOW: f32 = -6.0;
/// これより大きければハウリングと判定する
pub const HOWL: f32 = 3.0;
/// 深くカットしたあとで、これより小さい判定が `DOUBTS` 回続いたら、ループの外の音とみなして戻す
pub const OUTSIDE: f32 = 2.0;
const DOUBTS: u8 = 3;
/// 何ホップごとに判定するか
const EVERY: u8 = 4;
/// 1ホップの間に判定する数の上限
pub const ASKS: usize = 4;
/// この時間のうちにハウリングと判定されなければ、ループの外の音とみなす（秒）
const TRIAL: f32 = 0.12;
/// 深くカットしたあとも、この時間までは判定を続ける（秒）
const WATCH: f32 = 1.0;
/// 判定によらず深くカットする、始まりからの育ち方（dB）と、レベル（dBFS）
const GROWN: f32 = 6.0;
const LOUD: f32 = -6.0;
/// ループの外の音とみなしても、これだけ鳴り続けたら、判定によらず深くカットする（秒）。
/// 頭打ちになった強いハウリングは、浅いカットでは下がらず、外の音と見分けられない
const AGAIN: f32 = 2.0;
/// ループの外の音からノッチを外す速さ（dB/s）
const LEAVE: f32 = 100.0;
/// 戻る途中でも、浅いカットのこの倍数より深ければ、ハウリングの鳴り直しとみなす
const KEPT: f32 = 1.5;

/// 同じハウリングとみなす、周波数の差（ビン）
const NEAR: f32 = 1.5;
/// 鳴り直した周波数は、ホールドを毎回この倍数だけ長くする
const LONGER: f32 = 4.0;
/// ホールドの上限（秒）
const LONGEST: f32 = 32.0;
/// ノッチを戻し始めてからこの時間のうちに鳴ったら、鳴り直しとみなす（秒）
const REMEMBER: f32 = 30.0;
/// 検出器のGRがこれより深くなったら、鳴った回数に数える（dB）
const DEEP: f32 = -10.0;

/// 50、60 Hzの整数倍か
fn on_hum(hz: f32) -> bool {
    hz < HUM.1 && [50.0, 60.0].iter().any(|base| (hz - (hz / base).round() * base).abs() < HUM.0)
}

/// 検出条件とノッチの動き。値の決め方は docs/DESIGN.md 4.3
#[derive(Clone, Copy, Debug)]
pub struct Tuning {
    pub quiet_db: f32,
    pub prominent_db: f32,
    /// ピーク位置の揺れの上限（ビン）
    pub steady_bins: f32,
    /// 揺れの上限（周波数に対する比）。低域ではこちらが効く
    pub steady_part: f32,
    pub sustain: f32,
    pub sustain_tonal: f32,
    pub sustain_growing: f32,
    pub growing: f32, // dB/s
    pub fading: f32,  // dB/s
    pub harmonic_db: f32,
    pub attack: f32,  // dB/s
    pub release: f32, // dB/s
    pub hold: f32,
    pub limit_after: f32,
}

pub const TUNING: Tuning = Tuning {
    quiet_db: -60.0,
    prominent_db: 15.0,
    steady_bins: 0.15,
    steady_part: 0.004,
    sustain: 0.120,
    sustain_tonal: 0.300,
    sustain_growing: 0.060,
    growing: 40.0,
    fading: -5.0,
    harmonic_db: 30.0,
    attack: 600.0,
    release: 10.0,
    hold: 2.0,
    limit_after: 0.2,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// 空き。GRは0
    #[default]
    Idle,
    Attack,
    Hold,
    Release,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// ハウリングの条件が成り立っている
    Howling,
    /// 成り立っていない
    Calm,
    /// 成り立っていないまま、ホールド時間が過ぎた
    Waited,
    /// GRが0に戻った
    Empty,
}

/// 状態と出来事の全マス
pub const fn next(phase: Phase, event: Event) -> Phase {
    match (phase, event) {
        (Phase::Idle, Event::Howling) => Phase::Attack,
        (Phase::Idle, Event::Calm) => Phase::Idle,
        (Phase::Idle, Event::Waited) => Phase::Idle,
        (Phase::Idle, Event::Empty) => Phase::Idle,
        (Phase::Attack, Event::Howling) => Phase::Attack,
        (Phase::Attack, Event::Calm) => Phase::Hold,
        (Phase::Attack, Event::Waited) => Phase::Hold,
        (Phase::Attack, Event::Empty) => Phase::Attack,
        (Phase::Hold, Event::Howling) => Phase::Attack,
        (Phase::Hold, Event::Calm) => Phase::Hold,
        (Phase::Hold, Event::Waited) => Phase::Release,
        (Phase::Hold, Event::Empty) => Phase::Idle,
        (Phase::Release, Event::Howling) => Phase::Attack,
        (Phase::Release, Event::Calm) => Phase::Release,
        (Phase::Release, Event::Waited) => Phase::Release,
        (Phase::Release, Event::Empty) => Phase::Idle,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Verdict {
    /// 浅くカットして、反応を見ている
    #[default]
    Trying,
    Howl,
    /// ループの外の音。歌や楽器
    Outside,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Notch {
    pub hz: f32,
    /// 0以下
    pub gr_db: f32,
    /// GRの下限に達しても、まだハウリングしている
    pub limit: bool,
    phase: Phase,
    waited: f32, // ハウリングが止まってからの時間（秒）
    stuck: f32,  // 下限のまま続いた時間（秒）
    verdict: Verdict,
    tried: f32,         // 判定を始めてからの時間（秒）
    begun: f32,         // 判定を始めたときのレベル
    wait: u8,           // 次の判定までのホップ数
    doubts: u8,         // 続けて外の音と出た回数
    ask: Option<usize>, // 判定を待っているピークの番号
    past: [f32; SPAN],  // 実際に掛かったGR。古い順
    proved: bool,        // 判定か、音量の育ち方で、ハウリングと確かめた
    longer: Option<f32>, // 今回のホールド（秒）。深くカットするまではNone
}

/// 止めたことのある周波数
#[derive(Clone, Copy, Debug, Default)]
struct Rang {
    hz: f32,
    hold: f32, // 前回のホールド（秒）
    left: f32, // 鳴り直しとみなす残り時間（秒）
}

/// 続いているピーク1つ
#[derive(Clone, Copy, Debug, Default)]
struct Track {
    used: bool,
    bin: f32,
    level: f32,
    first: f32,  // 追い始めのレベル
    slope: f32,  // dB/s
    wander: f32, // 揺れの2乗平均（ビン）
    age: f32,    // 続いた時間（秒）
    lost: f32,   // 見えなくなってからの時間（秒）
    tonal: f32,  // 倍音を伴っていた割合。0〜1
    outside: Option<f32>, // ループの外の音とみなしたときのレベル
    since: f32,  // 外の音とみなしてからの時間（秒）
    endless: bool, // 外の音とみなしたあとも鳴り続けたので、ハウリングとして扱う
}

#[derive(Clone, Copy, Default)]
struct Peak {
    bin: f32,
    level: f32,
    tonal: bool,
}

pub struct Detector {
    pub notches: [Notch; MOST],
    tuning: Tuning,
    tracks: [Track; TRACKS],
    bin_hz: f32,
    seconds: f32, // 1ホップの長さ
    lobe: usize,  // 窓のメインローブの片側（ビン）
    sums: Vec<f32>,
    peaks: Vec<Peak>,
    ends: (usize, usize),
    judge: Judge,
    past: Past,
    shallow: (f32, f32), // Strengthと、浅いカットになる検出器のGR
    rang: [Rang; MOST],
    full: f32, // 空きノッチがなかったことを知らせる残り時間（秒）
}

impl Detector {
    /// `size` はFFT長、`window` は窓長
    pub fn new(rate: f32, size: usize, window: usize, hop: usize) -> Self {
        let bin_hz = rate / size as f32;
        let last = ((0.45 * rate).min(20000.0) / bin_hz) as usize;
        Detector {
            notches: Default::default(),
            tuning: TUNING,
            tracks: [Track::default(); TRACKS],
            bin_hz,
            seconds: hop as f32 / rate,
            lobe: (2 * size).div_ceil(window) + 1,
            sums: vec![0.0; size / 2 + 1],
            peaks: Vec::with_capacity(size / 4),
            ends: (((LOWEST / bin_hz) as usize).max(2), last.min(size / 2 - 3)),
            judge: Judge::new(),
            past: Past::new(bin_hz, size / 2 + 1),
            shallow: (0.0, FLOOR_DB),
            rang: [Rang::default(); MOST],
            full: 0.0,
        }
    }

    pub fn clear(&mut self) {
        self.notches = Default::default();
        self.tracks.fill(Track::default());
        self.past.clear();
        self.rang.fill(Rang::default());
        self.full = 0.0;
    }

    /// 空きノッチがなく、止められないハウリングがある
    pub fn full(&self) -> bool {
        self.full > 0.0
    }

    /// `i` 番目のビンが、周囲の平均（±約1/2 oct）よりどれだけ高いか
    fn prominence(&self, db: &[f32], i: usize) -> f32 {
        let last = self.sums.len() - 1;
        let reach = ((i as f32 * 0.35) as usize).max(self.lobe + 6);
        let (a, b) = (i.saturating_sub(reach).max(1), (i + reach).min(last));
        let (c, d) = (i.saturating_sub(self.lobe).max(a), (i + self.lobe).min(b));
        let around = self.sums[c] - self.sums[a] + self.sums[b] - self.sums[d];
        db[i] - around / (c - a + b - d).max(1) as f32
    }

    /// `db` は0〜ナイキストの、ビンごとのレベル（dBFS）。
    /// `muted` の間はループが切れているので、ハウリングは起きず、止まったかどうかも分からない。ノッチをそのまま保つ。
    /// `quick` はハウリング取りの間か。歌や楽器はないはずなので、判定せずにカットする。`amount` はStrength（%）。
    /// `known` は、固定ノッチが効いている周波数か。リハで鳴ったと分かっていて、浅いカットを重ねても音量が変わらないので、判定しない
    pub fn hop(&mut self, db: &[f32], muted: bool, quick: bool, amount: f32, known: impl Fn(f32) -> bool) {
        let (hold, release) = if quick { QUICK } else { (self.tuning.hold, self.tuning.release) };
        let tuning = Tuning { hold, release, ..self.tuning };
        // sums[i] は db[0..i] の和
        let mut sum = 0.0;
        for (to, x) in self.sums.iter_mut().zip(db) {
            *to = sum;
            sum += x.max(-110.0);
        }
        self.past.push(db, &self.sums);
        if self.shallow.0 != amount {
            self.shallow = (amount, before_strength(SHALLOW, amount));
        }
        let shallow = self.shallow.1;
        // Strengthが低く、いちばん深くしても浅いカットにしかならないときも判定しない
        let sure = |hz: f32| quick || shallow <= FLOOR_DB || known(hz);
        self.find(db);
        self.track();
        if !muted {
            self.forget(sure);
        }
        for notch in &mut self.notches {
            notch.past.rotate_left(1);
            notch.past[SPAN - 1] = strength(notch.gr_db, amount);
            notch.ask = None;
        }
        if muted {
            self.notches.iter_mut().for_each(|notch| (notch.limit, notch.stuck) = (false, 0.0));
            self.full = 0.0;
            return;
        }
        self.rang.iter_mut().for_each(|rang| rang.left = (rang.left - self.seconds).max(0.0));
        let mut howls = [None; TRACKS];
        for (howl, track) in howls.iter_mut().zip(&self.tracks) {
            *howl = (track.outside.is_none() && self.howling(track)).then_some(track.bin * self.bin_hz);
        }
        let near = self.bin_hz * NEAR;
        for notch in &mut self.notches {
            // 低域のノッチは狭いので、効いている幅の中だけを同じハウリングとみなす
            let reach = near.min(gap_after(f64::from(notch.hz)) as f32);
            let mut who = None;
            for (j, howl) in howls.iter_mut().enumerate() {
                if notch.phase != Phase::Idle && howl.is_some_and(|hz| (hz - notch.hz).abs() < reach) {
                    who = Some(j);
                    *howl = None;
                }
            }
            let sure = sure(notch.hz);
            if quick || notch.phase == Phase::Release {
                notch.longer = None;
            } else if notch.longer.is_some() {
                // 鳴り直しとみなす時間は、戻し始めてから数える
                self.rang.iter_mut().filter(|one| one.left > 0.0 && (one.hz - notch.hz).abs() < near).for_each(|one| one.left = REMEMBER);
            } else if (notch.proved || known(notch.hz)) && notch.verdict == Verdict::Howl && notch.gr_db < DEEP {
                notch.longer = Some(again(&mut self.rang, notch.hz, near, tuning.hold));
            }
            notch.go(who.is_some(), sure, shallow, self.seconds, &tuning);
            if let (Some(j), false) = (who, sure) {
                notch.test(&mut self.tracks[j], self.seconds);
                notch.ask = notch.due().then_some(j);
            }
        }
        self.full = (self.full - self.seconds).max(0.0);
        for (hz, track) in howls.into_iter().zip(&self.tracks) {
            let Some(hz) = hz.filter(|hz| !(on_hum(*hz) && track.level < HUM_LOUD && track.level < track.first + HUM_GROWN)) else { continue };
            // 空きがなければ、いちばん戻りかけているノッチか、止まってからいちばん長いノッチを使い回す
            let idle = self.notches.iter().enumerate().filter(|(_, n)| matches!(n.phase, Phase::Idle | Phase::Release)).max_by(|a, b| a.1.gr_db.total_cmp(&b.1.gr_db));
            let calm = || self.notches.iter().enumerate().filter(|(_, n)| n.phase == Phase::Hold && n.waited >= tuning.hold).max_by(|a, b| a.1.waited.total_cmp(&b.1.waited));
            let Some(free) = idle.or_else(calm).map(|(i, _)| i) else {
                self.full = FULL;
                break;
            };
            self.notches[free] = Notch { hz, ..Notch::default() };
            self.notches[free].go(true, sure(hz), shallow, self.seconds, &tuning);
        }
    }

    /// 判定を待つノッチを1つ判定する。`hop()` のあと、次の `hop()` までに `ASKS` 回呼ぶ
    pub fn judge(&mut self) {
        let Some(notch) = self.notches.iter_mut().find(|notch| notch.ask.is_some()) else { return };
        let Some(track) = notch.ask.take().map(|j| &mut self.tracks[j]) else { return };
        let facts: [f32; FACTS] = [
            track.age.min(1.0),
            (track.slope / 100.0).clamp(-1.0, 3.0),
            track.tonal,
            track.wander.max(0.0).sqrt() * 5.0,
            notch.tried.min(0.5) * 2.0,
            track.bin.log2() / 8.0,
            (track.level / 40.0).max(-2.0),
        ];
        let score = self.judge.score(&self.past.patch(track.bin, &notch.past), &facts);
        notch.wait = EVERY;
        notch.hear(score, self.shallow.1, track);
        if notch.verdict == Verdict::Outside {
            // 歌や楽器だったので、次に鳴っても長くは保たない
            let (hz, near) = (notch.hz, self.bin_hz * NEAR);
            self.rang.iter_mut().filter(|one| (one.hz - hz).abs() < near).for_each(|one| one.left = 0.0);
        }
    }

    /// 外の音とみなしたピークが、育つか大きくなったらもう一度調べ、鳴り続けたらハウリングとして扱う
    fn forget(&mut self, sure: impl Fn(f32) -> bool) {
        for track in &mut self.tracks {
            let Some(level) = track.outside else { continue };
            track.since += self.seconds;
            // 弱まった音は、弱まったレベルから育ち方を測る
            let level = level.min(track.level.max(level - 20.0 * self.seconds));
            track.endless = track.since > AGAIN;
            let calm = track.level <= level + GROWN && track.level <= LOUD;
            track.outside = (calm && !track.endless && !sure(track.bin * self.bin_hz)).then_some(level);
        }
    }

    fn howling(&self, track: &Track) -> bool {
        let t = &self.tuning;
        let sustain = if track.tonal > 0.3 {
            t.sustain_tonal
        } else if track.slope > t.growing {
            t.sustain_growing
        } else {
            t.sustain
        };
        let steady = (t.steady_part * track.bin).clamp(0.03, t.steady_bins);
        track.used && track.lost == 0.0 && track.age >= sustain && track.wander < steady * steady && track.slope > t.fading
    }

    fn find(&mut self, db: &[f32]) {
        self.peaks.clear();
        let (from, to) = self.ends;
        for i in from..to {
            let now = db[i];
            if now < self.tuning.quiet_db || now <= db[i - 1] || now < db[i + 1] || now < db[i - 2] || now < db[i + 2] || self.prominence(db, i) < self.tuning.prominent_db {
                continue;
            }
            let (a, b) = (db[i - 1], db[i + 1]);
            let shift = (0.5 * (a - b) / (a - 2.0 * now + b).min(-1.0e-6)).clamp(-0.5, 0.5);
            let bin = i as f32 + shift;
            if bin * self.bin_hz < LOWEST {
                continue;
            }
            let level = now - 0.25 * (a - b) * shift;
            let near = |ratio: f32| {
                let k = (bin * ratio).round() as usize;
                k >= from && k < to && (k - 1..=k + 1).any(|k| db[k] > level - self.tuning.harmonic_db && db[k] >= db[k - 1] && db[k] >= db[k + 1] && self.prominence(db, k) > 8.0)
            };
            let tonal = near(2.0) || near(3.0) || near(0.5) || near(1.0 / 3.0);
            self.peaks.push(Peak { bin, level, tonal });
        }
        // 倍音列の途中のピーク：600 Hz以内に、同じくらい強いピークがある
        let reach = 600.0 / self.bin_hz;
        for i in 0..self.peaks.len() {
            let one = self.peaks[i];
            let beside = |j: usize| self.peaks.get(j).is_some_and(|other| (other.bin - one.bin).abs() < reach && other.level > one.level - 20.0);
            if beside(i + 1) || (i > 0 && beside(i - 1)) {
                self.peaks[i].tonal = true;
            }
        }
    }

    fn track(&mut self) {
        let seconds = self.seconds;
        let quick = (seconds / 0.03).min(1.0);
        for track in self.tracks.iter_mut().filter(|track| track.used) {
            let off = |peak: &Peak| (peak.bin - track.bin).abs();
            let found = (0..self.peaks.len()).filter(|j| off(&self.peaks[*j]) < 1.0).min_by(|a, b| off(&self.peaks[*a]).total_cmp(&off(&self.peaks[*b])));
            let Some(j) = found else {
                track.lost += seconds;
                track.used = track.lost < 0.012;
                continue;
            };
            let peak = self.peaks.swap_remove(j);
            let off = peak.bin - track.bin;
            track.age += seconds;
            track.lost = 0.0;
            track.wander += (off * off - track.wander) * quick;
            track.slope += ((peak.level - track.level) / seconds - track.slope) * quick;
            track.tonal += (f32::from(u8::from(peak.tonal)) - track.tonal) * quick;
            track.level = peak.level;
            if track.age < SETTLED {
                track.first = peak.level;
            }
            track.bin += off * (seconds / 0.05).min(1.0);
        }
        // 残ったピークは、強い順に新しく追う
        for track in self.tracks.iter_mut().filter(|track| !track.used) {
            let Some(at) = (0..self.peaks.len()).max_by(|a, b| self.peaks[*a].level.total_cmp(&self.peaks[*b].level)) else { break };
            let peak = self.peaks.swap_remove(at);
            *track = Track { used: true, bin: peak.bin, level: peak.level, first: peak.level, tonal: f32::from(u8::from(peak.tonal)), ..Track::default() };
        }
    }
}

/// `hz` が鳴ったことを控え、今回のホールド（秒）を返す。鳴り直しなら、前回より長くする
fn again(rang: &mut [Rang; MOST], hz: f32, near: f32, hold: f32) -> f32 {
    let known = rang.iter().position(|one| one.left > 0.0 && (one.hz - hz).abs() < near);
    let hold = known.map_or(hold, |i| (rang[i].hold * LONGER).min(LONGEST));
    let oldest = (0..MOST).min_by(|a, b| rang[*a].left.total_cmp(&rang[*b].left)).unwrap_or(0);
    rang[known.unwrap_or(oldest)] = Rang { hz, hold, left: REMEMBER };
    hold
}

impl Notch {
    /// 鳴っているか。戻る途中で鳴り直したときも数えられるように、リリース中は鳴っていないとみなす
    pub fn rings(&self) -> bool {
        self.gr_db <= RANG && self.phase != Phase::Release
    }

    /// 判定を受けて、深くカットするか、外すかを決める。大きすぎる音は、外の音と出ても外さない
    fn hear(&mut self, score: f32, shallow: f32, track: &mut Track) {
        self.doubts = if score < OUTSIDE { self.doubts.saturating_add(1) } else { 0 };
        if score > HOWL || track.endless {
            self.proved |= score > HOWL;
            self.believe();
        } else if self.verdict == Verdict::Howl && self.doubts >= DOUBTS && self.gr_db < 2.0 * shallow && track.level <= LOUD {
            self.leave(track);
        }
    }

    /// ハウリングとみなす。外の音という判定は、深くカットしたあとの分だけを数える
    fn believe(&mut self) {
        (self.verdict, self.doubts) = (Verdict::Howl, 0);
    }

    fn leave(&mut self, track: &mut Track) {
        self.verdict = Verdict::Outside;
        (self.limit, self.proved) = (false, false);
        (track.outside, track.since) = (Some(track.level), 0.0);
    }

    /// 次の判定をするか
    fn due(&mut self) -> bool {
        self.wait = self.wait.saturating_sub(1);
        self.wait == 0 && self.verdict != Verdict::Outside && (self.verdict == Verdict::Trying || self.tried < WATCH)
    }

    /// 判定によらない条件を確かめる
    fn test(&mut self, track: &mut Track, seconds: f32) {
        if self.tried == 0.0 {
            self.begun = track.level;
        }
        self.tried += seconds;
        if self.verdict != Verdict::Trying {
            return;
        }
        let grown = track.level > self.begun + GROWN || track.level > LOUD;
        if grown || track.endless {
            self.proved |= grown;
            self.believe();
        } else if self.tried > TRIAL {
            self.leave(track);
        }
    }

    /// `sure` は判定せずにカットするか。`shallow` は判定が出るまでの下限
    fn go(&mut self, howling: bool, sure: bool, shallow: f32, seconds: f32, t: &Tuning) {
        let outside = self.verdict == Verdict::Outside;
        let (hold, release) = if outside { (0.0, LEAVE) } else { (self.longer.unwrap_or(t.hold), t.release) };
        if howling && self.phase == Phase::Release {
            // 戻る途中で、また条件が成り立った
            self.verdict = if !outside && self.gr_db < KEPT * shallow { Verdict::Howl } else { Verdict::Trying };
            (self.tried, self.wait, self.doubts) = (0.0, 0, 0);
        } else if howling && self.waited > TRIAL && self.verdict == Verdict::Trying {
            // ホールドの間に、また鳴り始めた。前の続きではなく、初めから調べる
            (self.tried, self.wait, self.doubts) = (0.0, 0, 0);
        }
        if sure {
            self.verdict = Verdict::Howl;
        }
        self.waited = if howling { 0.0 } else { self.waited + seconds };
        let event = if howling {
            Event::Howling
        } else if self.phase == Phase::Release && self.gr_db >= 0.0 {
            Event::Empty
        } else if self.waited >= hold {
            Event::Waited
        } else {
            Event::Calm
        };
        self.phase = next(self.phase, event);
        match self.phase {
            Phase::Attack => self.gr_db = (self.gr_db - t.attack * seconds).max(if self.verdict == Verdict::Howl { FLOOR_DB } else { shallow.min(self.gr_db) }),
            Phase::Release => self.gr_db = (self.gr_db + release * seconds).min(0.0),
            Phase::Idle | Phase::Hold => {}
        }
        self.stuck = if howling && self.gr_db <= FLOOR_DB { self.stuck + seconds } else { 0.0 };
        self.limit = self.stuck >= t.limit_after;
    }
}

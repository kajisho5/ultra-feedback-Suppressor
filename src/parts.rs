//! 画面の部品：ロゴ、縦線のアナライザー、重ねて描くEQカーブ、Strength、Output、Mute、言語の切り替え（docs/DESIGN.md 7章）

use crate::bank::{warp, power};
use crate::detect::MOST;
use crate::fft::{Fft, hann, pair_power};
use crate::language::{self, Seen, pick};
use crate::layout::Layout;
use crate::rehearse::{FIXED, Fixed, Stage};
use crate::shape::spread;
use crate::solve::Solver;
use crate::telemetry::{Notch, Word};
use volund::draw::*;

const WIDE: f32 = 720.0;
const HIGH: f32 = 344.0;
/// グラフの左右と上下の端
const PLOT: Area = Area { x0: 28.0, y0: 52.0, x1: 692.0, y1: 314.0 };
/// 縦線の数と間隔
const BARS: usize = 332;
const PITCH: f32 = 2.0;

fn x_of(hz: f32) -> f32 {
    PLOT.x0 + 1.5 + (hz / 20.0).log10() / 3.0 * (BARS - 1) as f32 * PITCH
}
fn hz_of(bar: f32) -> f32 {
    20.0 * 1000.0_f32.powf(bar / (BARS - 1) as f32)
}

// ---- ロゴ

/// ロゴの棒。左端、上端、下端。docs/logo/mark-small.svg と同じ
const LOGO: [[f32; 3]; 6] = [[0.0, 11.0, 16.0], [3.0, 6.0, 16.0], [6.0, 0.0, 4.0], [6.0, 9.0, 16.0], [9.0, 6.0, 16.0], [12.0, 11.0, 16.0]];

struct Logo;

pub fn mark(_: &[Knob]) -> Box<dyn Piece> {
    Box::new(Logo)
}

impl Piece for Logo {
    fn size(&self) -> (f32, f32) {
        (14.0, 16.0)
    }
    fn draw(&self, to: &mut Sheet) {
        for [x, top, bottom] in LOGO {
            to.block(Area { x0: x, y0: top, x1: x + 2.0, y1: bottom }, INK);
        }
    }
}

// ---- アナライザー

/// 48 kHzでのFFT長。長いほど低域が細かく、短いほど動きが速い
const SIZES: [usize; 3] = [8192, 4096, 2048];
/// 隣のFFTへ切り替わる周波数
const CROSS: [f32; 2] = [250.0, 1200.0];
const RANGE: f32 = 78.0;
const SLOPE: f32 = 3.0; // dB/oct
const RISE: f32 = 0.020;
const FALL: f32 = 0.140;
const BLUR: [f32; 5] = [0.06, 0.24, 0.4, 0.24, 0.06];

struct Scope {
    fft: Fft,
    window: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    db: Vec<f32>,
}

impl Scope {
    fn new(size: usize) -> Self {
        Scope { fft: Fft::new(size), window: hann(size), re: vec![0.0; size], im: vec![0.0; size], db: vec![-160.0; size / 2 + 1] }
    }
    fn measure(&mut self, ring: &[Vec<f32>; 2], place: usize) {
        let (size, all) = (self.window.len(), ring[0].len());
        for (to, ring) in [&mut self.re, &mut self.im].into_iter().zip(ring) {
            for (i, (to, w)) in to.iter_mut().zip(&self.window).enumerate() {
                *to = ring[(place + all - size + i) % all] * w;
            }
        }
        self.fft.forward(&mut self.re, &mut self.im);
        let scale = (4.0 / size as f32).powi(2);
        for (k, db) in self.db.iter_mut().enumerate() {
            let [l, r] = pair_power(&self.re, &self.im, k);
            *db = 10.0 * (l.max(r) * scale + 1.0e-16).log10();
        }
    }
    /// `from`〜`to` Hzの最大値。その間にビンがなければ、前後のビンから補間する
    fn read(&self, from: f32, to: f32, rate: f32) -> f32 {
        let per = self.window.len() as f32 / rate;
        let last = self.db.len() - 1;
        let (a, b) = ((from * per).ceil() as usize, (to * per).floor() as usize);
        if a < b && a <= last {
            return self.db[a..=b.min(last)].iter().fold(f32::MIN, |most, x| most.max(*x));
        }
        let place = (from * to).sqrt() * per;
        let (k, t) = (place as usize, place.fract());
        let [p, q, r, s] = [k.saturating_sub(1), k, k + 1, k + 2].map(|k| self.db[k.min(last)]);
        q + 0.5 * t * (r - p + t * (2.0 * p - 5.0 * q + 4.0 * r - s + t * (3.0 * (q - r) + s - p)))
    }
}

#[derive(Default)]
struct Analyzer {
    rate: f32,
    scopes: Vec<Scope>,
    rings: [[Vec<f32>; 2]; 2], // [入力, 出力][左右]
    place: usize,
    fresh: bool,
    idle: f32, // 音が届かなくなってからの時間（秒）
    seen: [Vec<f32>; 2],
}

pub fn analyzer(_: &[Knob]) -> Box<dyn Piece> {
    Box::new(Analyzer { seen: [vec![-RANGE; BARS], vec![-RANGE; BARS]], ..Analyzer::default() })
}

impl Analyzer {
    fn goal(&mut self, side: usize) -> Vec<f32> {
        for scope in &mut self.scopes {
            scope.measure(&self.rings[side], self.place);
        }
        let raw: Vec<f32> = (0..BARS).map(|i| {
            let (from, mid, to) = (hz_of(i as f32 - 0.5), hz_of(i as f32), hz_of(i as f32 + 0.5));
            if to >= self.rate * 0.5 {
                return -RANGE;
            }
            // 境目の前後1/2 octで混ぜる
            let mixes = CROSS.map(|hz| ((mid / hz).log2() + 0.5).clamp(0.0, 1.0));
            let parts = [1.0 - mixes[0], mixes[0] * (1.0 - mixes[1]), mixes[0] * mixes[1]];
            let db: f32 = self.scopes.iter().zip(parts).filter(|(_, part)| *part > 0.0).map(|(scope, part)| part * scope.read(from, to, self.rate)).sum();
            (db + SLOPE * (mid / 1000.0).log2()).clamp(-RANGE, 0.0)
        }).collect();
        (0..BARS).map(|i| BLUR.iter().enumerate().map(|(k, w)| w * raw[(i + k).saturating_sub(2).min(BARS - 1)]).sum()).collect()
    }
}

impl Piece for Analyzer {
    fn size(&self) -> (f32, f32) {
        (WIDE, HIGH)
    }

    fn weigh(&mut self, change: &Change) {
        if self.rate != change.after.rate {
            self.rate = change.after.rate;
            let times = ((self.rate / 48000.0).round() as usize).max(1).next_power_of_two();
            self.scopes = SIZES.map(|size| Scope::new(size * times)).into();
            self.rings = std::array::from_fn(|_| std::array::from_fn(|_| vec![0.0; SIZES[0] * times]));
            self.place = 0;
        }
        let size = self.rings[0][0].len();
        let count = change.after.left.len();
        for (rings, sound) in self.rings.iter_mut().zip([&change.before, &change.after]) {
            for (ring, sound) in rings.iter_mut().zip([sound.left, sound.right]) {
                for (i, x) in sound.iter().enumerate() {
                    ring[(self.place + i) % size] = *x;
                }
            }
        }
        self.place = (self.place + count) % size;
        self.fresh |= count > 0;
    }

    fn step(&mut self, seconds: f32) -> bool {
        self.idle = if self.fresh { 0.0 } else { self.idle + seconds };
        self.fresh = false;
        // 音が止まったら、線を下まで戻す
        let goals = if self.rate > 0.0 && self.idle < 0.1 { [self.goal(0), self.goal(1)] } else { [vec![-RANGE; BARS], vec![-RANGE; BARS]] };
        let mut moving = false;
        for (seen, goal) in self.seen.iter_mut().zip(&goals) {
            for (seen, goal) in seen.iter_mut().zip(goal) {
                let by = goal - *seen;
                if by.abs() > 0.05 {
                    *seen += by * (1.0 - (-seconds / if by > 0.0 { RISE } else { FALL }).exp());
                    moving = true;
                } else {
                    *seen = *goal;
                }
            }
        }
        moving
    }

    fn draw(&self, to: &mut Sheet) {
        let y_of = |db: f32| PLOT.y1 - (db + RANGE) / RANGE * (PLOT.y1 - PLOT.y0 - 6.0);
        to.plate(PLOT, INK, |plate| {
            for (i, (before, after)) in self.seen[0].iter().zip(&self.seen[1]).enumerate() {
                let x = PLOT.x0 + 1.5 + i as f32 * PITCH;
                let (top, mid) = (y_of(*before), y_of(*after));
                if mid - top > 0.4 {
                    plate.line(at(x, top), at(x, mid), 1.0, 0.36);
                }
                if PLOT.y1 - mid > 0.3 {
                    plate.line(at(x, mid), at(x, PLOT.y1), 1.0, 0.26 + 0.5 * ((after + 70.0) / 55.0).clamp(0.0, 1.0));
                }
            }
        });
        to.line(at(PLOT.x0, PLOT.y1), at(PLOT.x1, PLOT.y1), THIN, FAINT);
        for (hz, name) in [(50.0, "50"), (100.0, "100"), (200.0, "200"), (500.0, "500"), (1000.0, "1k"), (2000.0, "2k"), (5000.0, "5k"), (10000.0, "10k")] {
            to.line(at(x_of(hz), PLOT.y1), at(x_of(hz), PLOT.y1 + 5.0), THIN, FAINT);
            to.text(name, at(x_of(hz), PLOT.y1 + 19.0), MARKS, FAINT, Side::Middle);
        }
    }

    fn reset(&mut self) {
        self.seen.iter_mut().for_each(|seen| seen.fill(-RANGE));
    }
}

// ---- EQカーブ

/// 縦線1本につきいくつの点で描くか
const FINE: usize = 4;
const POINTS: usize = (BARS - 1) * FINE + 1;
/// 同じノッチの値がこれより長く続いたら、処理が止まっている（Bypassか無音）とみなす。
/// 値はバッファごとにまとめて届くので、大きなバッファ（44.1 kHzの8192サンプルで0.19秒）より長くする
const STALE: f32 = 0.3;

struct Curve {
    rate: f32,
    tools: Option<(Layout, Solver)>,
    notches: [Notch; MOST],
    full: bool, // 空きノッチがない
    fixed: [Fixed; FIXED],
    stage: Stage,
    last: f32,
    quiet: f32, // 値が変わらなくなってからの時間（秒）
    seen: Vec<f32>, // 描いているベルの深さ
    line: Vec<f32>, // 描く点ごとのdB
    warps: Vec<f64>, // 描く点ごとの、周波数の座標
    words: Seen,
}

pub fn curve(_: &[Knob]) -> Box<dyn Piece> {
    Box::new(Curve { rate: 0.0, tools: None, notches: Default::default(), full: false, fixed: Default::default(), stage: Stage::Idle, last: f32::NAN, quiet: 0.0, seen: Vec::new(), line: vec![0.0; POINTS], warps: Vec::new(), words: Seen::default() })
}

impl Curve {
    fn shown(&self) -> impl Iterator<Item = &Notch> {
        self.notches.iter().filter(|notch| notch.active)
    }
    fn limit(&self) -> Option<&Notch> {
        self.shown().filter(|notch| notch.limit).min_by(|a, b| a.gr_db.total_cmp(&b.gr_db))
    }
    /// 人がchフェーダーを下げる必要がある
    fn alarm(&self) -> bool {
        self.limit().is_some() || self.crowded() || self.stage == Stage::Done
    }
    /// 空きノッチがない
    fn crowded(&self) -> bool {
        self.full || self.shown().count() == MOST
    }
    fn status(&self) -> String {
        match (self.limit(), self.shown().count()) {
            (Some(notch), _) => {
                let hz = name(notch.hz);
                pick(format!("{hz} at GR limit.  Lower the ch fader"), format!("{hz} がGR上限に到達　chフェーダーを下げてください"))
            }
            (None, _) if self.crowded() => pick(format!("All {MOST} notches in use.  Lower the ch fader"), format!("ノッチ{MOST}か所をすべて使用中　chフェーダーを下げてください")),
            (None, _) if self.stage == Stage::Done => {
                let count = self.fixed.iter().filter(|fixed| fixed.gr_db < 0.0).count();
                let many = if count == 1 { "" } else { "es" };
                pick(format!("{count} fixed notch{many} set.  Lower the ch fader by 6 dB"), format!("固定ノッチ{count}本が入りました　chフェーダーを6 dB下げてください"))
            }
            (None, _) if self.stage == Stage::Running => pick("Ringing out.  Raise the ch fader slowly", "ハウリング取り中　chフェーダーをゆっくり上げてください").into(),
            (None, 0) => pick("No feedback detected", "ハウリング未検出").into(),
            (None, count) => pick(format!("Suppressing {count} {}", if count == 1 { "frequency" } else { "frequencies" }), format!("{count} か所を抑制中")),
        }
    }
}

fn name(hz: f32) -> String {
    if hz >= 1000.0 { format!("{:.2} kHz", hz / 1000.0) } else { format!("{hz:.0} Hz") }
}
fn y_of(db: f32) -> f32 {
    PLOT.y0 + 18.0 - db / 36.0 * (PLOT.y1 - PLOT.y0 - 18.0)
}

impl Piece for Curve {
    fn size(&self) -> (f32, f32) {
        (WIDE, HIGH)
    }

    fn hear(&mut self, sound: &Sound) {
        let rate = sound.rate * crate::bank::CELL as f32;
        if self.rate != rate {
            self.rate = rate;
            let layout = Layout::new(f64::from(rate));
            self.seen = vec![0.0; layout.len()];
            self.line.fill(0.0);
            (self.notches, self.full, self.fixed, self.stage) = Default::default();
            self.warps = (0..POINTS).map(|i| warp(hz_of(i as f32 / FINE as f32).min(rate * 0.499), rate)).collect();
            self.tools = Some((layout.clone(), Solver::new(&layout, f64::from(rate))));
        }
        for word in sound.left {
            // 処理が止まっている間（Bypassなど）は、NaNが届く
            if !word.is_nan() && *word != self.last {
                self.last = *word;
                self.quiet = 0.0;
                match Word::unpack(*word) {
                    Word::Notch(slot, notch) => self.notches[slot] = notch,
                    Word::Full(full) => self.full = full,
                    Word::Fixed(slot, fixed) => self.fixed[slot] = fixed,
                    Word::Stage(stage) => self.stage = stage,
                }
            }
        }
    }

    fn step(&mut self, seconds: f32) -> bool {
        let turned = self.words.turned();
        self.quiet += seconds;
        if self.quiet > STALE {
            (self.notches, self.full, self.fixed, self.stage) = Default::default();
        }
        let Some((layout, solver)) = &mut self.tools else { return turned };
        let mut goal = vec![0.0; layout.len()];
        for notch in self.notches.iter().filter(|notch| notch.gr_db < 0.0) {
            spread(layout, notch.hz, notch.gr_db, &mut goal);
        }
        for fixed in self.fixed.iter().filter(|fixed| fixed.gr_db < 0.0) {
            spread(layout, fixed.hz, fixed.gr_db, &mut goal);
        }
        solver.solve(&goal);
        let mut moving = false;
        for (seen, goal) in self.seen.iter_mut().zip(&solver.y) {
            let by = goal - *seen;
            if by.abs() > 0.02 {
                *seen += by * (1.0 - (-seconds / 0.025).exp());
                moving = true;
            } else {
                *seen = *goal;
            }
        }
        if moving {
            // ベルごとの倍率を掛け合わせ、dBに直すのは1点につき1回だけ
            let mut all = [1.0; POINTS];
            for (k, seen) in self.seen.iter().enumerate().filter(|(_, seen)| **seen < 0.0) {
                let (mid, bell) = (warp(layout.hz[k], self.rate), power(layout.q[k], *seen));
                all.iter_mut().zip(&self.warps).for_each(|(all, at)| *all *= bell(at / mid));
            }
            self.line.iter_mut().zip(all).for_each(|(db, all)| *db = (10.0 * all.log10()) as f32);
        }
        moving || turned || self.quiet <= STALE
    }

    fn draw(&self, to: &mut Sheet) {
        let tone = match self.shown().count() {
            _ if self.alarm() => ALARM,
            0 if self.stage == Stage::Idle => SOFT,
            _ => INK,
        };
        to.fitted(&self.status(), at(PLOT.x0, 18.0), NAME, tone, Side::Left, PLOT.x1 - PLOT.x0 - TONGUES.0 - 16.0);
        for db in [0.0, -10.0, -20.0, -30.0] {
            to.text(&minus(db), at(PLOT.x1 + 6.0, y_of(db) + 4.0), MARKS, FAINT, Side::Left);
        }
        let points = |from: usize, end: usize| (from..end).map(|i| at(PLOT.x0 + 1.5 + i as f32 * PITCH / FINE as f32, y_of(self.line[i].max(-36.0))));
        to.path(points(0, POINTS), 6.5, GROUND);
        to.path(points(0, POINTS), 2.8, INK);
        for notch in self.shown().filter(|notch| notch.limit) {
            let mid = ((x_of(notch.hz) - PLOT.x0 - 1.5) / PITCH * FINE as f32) as usize;
            to.path(points(mid.saturating_sub(14), (mid + 14).min(POINTS)), 2.8, ALARM);
        }
        for fixed in self.fixed.iter().filter(|fixed| fixed.gr_db < 0.0) {
            let (x, y) = (x_of(fixed.hz), y_of(0.0) - 4.0);
            to.fill([at(x - 4.5, y - 7.0), at(x + 4.5, y - 7.0), at(x, y)], INK);
        }
        // 深い順に、重ならない所だけラベルを出す
        let mut shown: Vec<&Notch> = self.shown().collect();
        shown.sort_by(|a, b| b.limit.cmp(&a.limit).then(a.gr_db.total_cmp(&b.gr_db)));
        let mut taken: Vec<f32> = Vec::new();
        for notch in shown {
            let x = x_of(notch.hz).clamp(PLOT.x0 + 28.0, PLOT.x1 - 28.0);
            if taken.iter().any(|other| (other - x).abs() < 62.0) {
                continue;
            }
            taken.push(x);
            to.text(&name(notch.hz), at(x, PLOT.y0 - 17.0), NAME, if notch.limit { ALARM } else { INK }, Side::Middle);
            to.text(&format!("{} dB", minus(notch.gr_db)), at(x, PLOT.y0 - 3.0), UNIT, if notch.limit { ALARM } else { SOFT }, Side::Middle);
        }
    }

    fn says(&self) -> String {
        self.status()
    }
}

fn minus(db: f32) -> String {
    let whole = db.abs().round();
    if whole == 0.0 { "0".into() } else { format!("−{whole}") }
}

// ---- 言語の切り替え

/// 押せる範囲。右端をグラフにそろえる
const TONGUES: (f32, f32) = (96.0, 22.0);
/// 「/」の位置。左を押すと英語、右を押すと日本語になる
const SLASH: f32 = TONGUES.0 - 44.0;

#[derive(Default)]
struct Tongues {
    words: Seen,
}

pub fn language(_: &[Knob]) -> Box<dyn Piece> {
    language::recall();
    Box::new(Tongues::default())
}

impl Piece for Tongues {
    fn size(&self) -> (f32, f32) {
        TONGUES
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    /// 押した所で離したときに切り替わる
    fn touch(&mut self, touch: &Touch) {
        let side = |p: Point| Area::of(0.0, 0.0, TONGUES.0, TONGUES.1).has(p).then_some(p.x > SLASH);
        if let (Phase::Up, Some(japanese)) = (touch.phase, side(touch.at))
            && side(touch.from) == Some(japanese)
            && japanese != language::is_japanese()
        {
            language::choose(japanese);
        }
    }
    fn step(&mut self, _: f32) -> bool {
        self.words.turned()
    }
    fn draw(&self, to: &mut Sheet) {
        to.text("English", at(SLASH - 8.0, 16.0), UNIT, pick(INK, FAINT), Side::Right);
        to.text("/", at(SLASH, 16.0), UNIT, FAINT, Side::Middle);
        to.text("日本語", at(TONGUES.0, 16.0), UNIT, pick(FAINT, INK), Side::Right);
    }
    fn says(&self) -> String {
        pick("Language: English", "言語：日本語").into()
    }
}

// ---- Strength

/// 下段の部品の幅
const ROW: f32 = 440.0;

struct Slider {
    knob: Knob,
    goal: f32,
    seen: Spring,
    last: f32, // 前に指があった所
}

pub fn strength(knobs: &[Knob]) -> Box<dyn Piece> {
    let at = knobs[0].default();
    Box::new(Slider { knob: knobs[0], goal: at, seen: Spring::new(at), last: 0.0 })
}

impl Piece for Slider {
    fn size(&self) -> (f32, f32) {
        (ROW, 48.0)
    }
    fn grabs(&self, _: Point) -> bool {
        true
    }
    /// 押しただけでは動かず、引いた分だけ動く。本番中に触れても値が飛ばない
    fn touch(&mut self, touch: &Touch) {
        match touch.phase {
            Phase::Down => self.last = touch.at.x,
            Phase::Move => {
                let by = (touch.at.x - self.last) / ROW * if touch.fine { 0.125 } else { 1.0 };
                (self.goal, self.last) = ((self.goal + by).clamp(0.0, 1.0), touch.at.x);
            }
            Phase::Wheel => self.goal = (self.goal + (touch.turn.x - touch.turn.y) * if touch.fine { 0.001 } else { 0.01 }).clamp(0.0, 1.0),
            _ => {}
        }
    }
    fn key(&mut self, key: Key, fine: bool) -> bool {
        let by = if fine { 0.001 } else { 0.01 };
        self.goal = match key {
            Key::Right | Key::Up => self.goal + by,
            Key::Left | Key::Down => self.goal - by,
            Key::Home => 0.0,
            Key::End => 1.0,
            _ => return false,
        }.clamp(0.0, 1.0);
        true
    }
    fn set(&mut self, values: &[f32]) {
        self.goal = values[0];
    }
    fn values(&self) -> &[f32] {
        std::slice::from_ref(&self.goal)
    }
    fn step(&mut self, seconds: f32) -> bool {
        self.seen.go(self.goal, 0.03, 0.0005, seconds)
    }
    fn draw(&self, to: &mut Sheet) {
        let y = 34.0;
        to.text(self.knob.name(), at(0.0, y - 14.0), NAME, INK, Side::Left);
        to.text(&format!("{:.0}", self.knob.value(self.goal)), at(ROW - 18.0, y - 15.0), VALUE, INK, Side::Right);
        to.text("%", at(ROW, y - 15.0), UNIT, SOFT, Side::Right);
        let x = (self.seen.at * ROW).clamp(1.5, ROW - 1.5);
        to.line(at(0.0, y), at(ROW, y), THIN, FAINT);
        to.line(at(0.0, y), at(x, y), BOLD, INK);
        to.line(at(x, y - 11.0), at(x, y + 11.0), 3.0, INK);
    }
    fn says(&self) -> String {
        format!("{} {}", self.knob.name(), self.knob.text(self.goal))
    }
}

// ---- Output

const LOWEST: f32 = -60.0;
const HIGHEST: f32 = 6.0;

struct Meter {
    fresh: [f32; 2], // まだ描いていない音のピーク
    now: [f32; 2],   // dB
    top: f32,
    since: f32, // 最大値が出てからの時間（秒）
}

/// 左右のピークメーター。数字は直近2秒の最大値
pub fn output(_: &[Knob]) -> Box<dyn Piece> {
    Box::new(Meter { fresh: [0.0; 2], now: [LOWEST; 2], top: LOWEST, since: 0.0 })
}

impl Piece for Meter {
    fn size(&self) -> (f32, f32) {
        (ROW, 52.0)
    }
    fn hear(&mut self, sound: &Sound) {
        for (fresh, side) in self.fresh.iter_mut().zip([sound.left, sound.right]) {
            *fresh = side.iter().fold(*fresh, |most, x| most.max(x.abs()));
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        let before = (self.now, self.top);
        for (now, fresh) in self.now.iter_mut().zip(&mut self.fresh) {
            let db = 20.0 * std::mem::take(fresh).max(1.0e-6).log10();
            *now = db.max(*now - 24.0 * seconds).max(LOWEST);
        }
        self.since += seconds;
        let most = self.now[0].max(self.now[1]);
        if most >= self.top || self.since > 2.0 {
            (self.top, self.since) = (most, 0.0);
        }
        (self.now, self.top) != before || self.top > LOWEST
    }
    fn draw(&self, to: &mut Sheet) {
        let x_of = |db: f32| ((db - LOWEST) / (HIGHEST - LOWEST)).clamp(0.0, 1.0) * ROW;
        let top = if self.top > LOWEST { format!("{}{:.1} dB", if self.top <= -0.05 { "−" } else { "" }, self.top.abs()) } else { "−∞ dB".into() };
        to.text("Output", at(0.0, 13.0), NAME, INK, Side::Left);
        to.text(&top, at(ROW, 13.0), NAME, INK, Side::Right);
        for (i, now) in self.now.iter().enumerate() {
            let y = 26.0 + 8.0 * i as f32;
            to.line(at(0.0, y), at(ROW, y), THIN, FAINT);
            if *now > LOWEST {
                to.line(at(0.0, y), at(x_of(*now), y), 5.0, INK);
            }
        }
        for db in [-36.0, -18.0, -6.0, 0.0] {
            to.text(&minus(db), at(x_of(db), 49.0), MARKS, FAINT, Side::Middle);
        }
    }
    fn reset(&mut self) {
        (self.top, self.since) = (LOWEST, 0.0);
    }
    fn says(&self) -> String {
        format!("Output {:.1} dB", self.top)
    }
}

// ---- Mute

/// `mute_button` と同じ大きさ。はみ出した所を二度押しすると、初期値（Off）に戻ってしまう
const PAD: (f32, f32) = (188.0, 72.0);

/// Muteの状態を見せる板。押す所は、この上にぴったり重ねた `mute_button`
struct Plate {
    knob: Knob,
    on: f32,
    quiet: f32, // 処理が止まってからの時間（秒）
    seen: Spring,
    words: Seen,
}

pub fn mute(knobs: &[Knob]) -> Box<dyn Piece> {
    Box::new(Plate { knob: knobs[0], on: 0.0, quiet: 0.0, seen: Spring::new(0.0), words: Seen::default() })
}

impl Plate {
    /// 処理が止まっている間はボタンがすぐに効かないので、そのことも書く
    fn state(&self) -> String {
        format!("{}{}", self.knob.text(self.on), if self.quiet > STALE { pick("  Not processing", "　処理停止中") } else { "" })
    }
}

impl Piece for Plate {
    fn size(&self) -> (f32, f32) {
        PAD
    }
    /// キーボードからは、処理が止まっていてもEnterで切り替わる
    fn key(&mut self, key: Key, _: bool) -> bool {
        let enter = key == Key::Enter;
        if enter {
            self.on = 1.0 - self.on;
        }
        enter
    }
    fn set(&mut self, values: &[f32]) {
        self.on = values[0].round();
    }
    fn values(&self) -> &[f32] {
        std::slice::from_ref(&self.on)
    }
    fn hear(&mut self, sound: &Sound) {
        if sound.left.iter().any(|word| !word.is_nan()) {
            self.quiet = 0.0;
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        let running = self.quiet <= STALE;
        self.quiet += seconds;
        self.seen.go(self.on, 0.02, 0.002, seconds) | self.words.turned() | running
    }
    fn draw(&self, to: &mut Sheet) {
        let on = self.seen.at.clamp(0.0, 1.0);
        if on > 0.0 {
            to.block(Area::of(0.0, 0.0, PAD.0, PAD.1), INK.times(0.35 * on));
        }
        to.text(&self.state(), at(PAD.0 * 0.5, 63.0), UNIT, if self.on > 0.5 { INK } else { SOFT }, Side::Middle);
    }
    fn says(&self) -> String {
        format!("{} {}", self.knob.name(), self.state())
    }
}

// ---- ハウリング取り

/// 固定ノッチの一覧。卓のEQへ書き写せるように、周波数と深さを数字で出す
#[derive(Default)]
struct List {
    fixed: [Fixed; FIXED],
    fresh: bool, // まだ描いていない変化がある
    words: Seen,
}

pub fn fixed(_: &[Knob]) -> Box<dyn Piece> {
    Box::new(List::default())
}

impl List {
    fn used(&self) -> impl Iterator<Item = &Fixed> {
        self.fixed.iter().filter(|fixed| fixed.gr_db < 0.0)
    }
}

fn brief(hz: f32) -> String {
    if hz >= 1000.0 { format!("{:.2}k", hz / 1000.0) } else { format!("{hz:.0}") }
}

impl Piece for List {
    fn size(&self) -> (f32, f32) {
        (ROW, 66.0)
    }
    /// 処理が止まっている間も、最後に届いた一覧を見せ続ける
    fn hear(&mut self, sound: &Sound) {
        for word in sound.left.iter().filter(|word| !word.is_nan()) {
            if let Word::Fixed(slot, fixed) = Word::unpack(*word) {
                self.fresh |= self.fixed[slot] != fixed;
                self.fixed[slot] = fixed;
            }
        }
    }
    fn step(&mut self, _: f32) -> bool {
        std::mem::take(&mut self.fresh) | self.words.turned()
    }
    fn draw(&self, to: &mut Sheet) {
        to.text(pick("Fixed Notches", "固定ノッチ"), at(0.0, 16.0), NAME, INK, Side::Left);
        to.text(&format!("{} / {FIXED}", self.used().count()), at(ROW, 16.0), NAME, INK, Side::Right);
        let mut sorted: Vec<&Fixed> = self.used().collect();
        sorted.sort_by(|a, b| a.hz.total_cmp(&b.hz));
        let pitch = (ROW + 8.0) / FIXED as f32;
        for i in 0..FIXED {
            let x = pitch * i as f32;
            let one = sorted.get(i);
            to.line(at(x, 28.0), at(x + pitch - 8.0, 28.0), if one.is_some() { 3.0 } else { THIN }, if one.is_some() { INK } else { FAINT });
            if let Some(fixed) = one {
                to.text(&brief(fixed.hz), at(x, 46.0), NAME, INK, Side::Left);
                to.text(&format!("{} dB", minus(fixed.gr_db)), at(x, 62.0), UNIT, SOFT, Side::Left);
            }
        }
    }
    fn says(&self) -> String {
        let all: Vec<String> = self.used().map(|fixed| format!("{} {} dB", name(fixed.hz), minus(fixed.gr_db))).collect();
        pick(format!("Fixed Notches {}: {}", all.len(), all.join(", ")), format!("固定ノッチ {}本 {}", all.len(), all.join("、")))
    }
}

/// `rehearse` ボタンの大きさ
const KEY: (f32, f32) = (188.0, 36.0);

/// ハウリング取りの状態と、ボタンの押し方を見せる板。押す所は、この上に重ねた `rehearse` と `erase`
struct Board {
    running: bool,
    quiet: f32, // 処理が止まってからの時間（秒）
    words: Seen,
}

pub fn rehearse(_: &[Knob]) -> Box<dyn Piece> {
    Box::new(Board { running: false, quiet: 0.0, words: Seen::default() })
}

impl Board {
    fn state(&self) -> &'static str {
        match (self.quiet > STALE, self.running) {
            (true, _) => pick("Not processing", "処理停止中"),
            (_, true) => pick("Running.  Hold to stop", "実行中　長押しで終了"),
            _ => pick("Hold to start", "ハウリング取り　長押しで開始"),
        }
    }
}

impl Piece for Board {
    fn size(&self) -> (f32, f32) {
        (KEY.0, 112.0)
    }
    fn hear(&mut self, sound: &Sound) {
        for word in sound.left.iter().filter(|word| !word.is_nan()) {
            self.quiet = 0.0;
            if let Word::Stage(stage) = Word::unpack(*word) {
                self.running = stage == Stage::Running;
            }
        }
    }
    fn step(&mut self, seconds: f32) -> bool {
        let live = self.quiet <= STALE;
        self.quiet += seconds;
        self.words.turned() | live
    }
    fn draw(&self, to: &mut Sheet) {
        if self.running {
            to.block(Area::of(0.0, 0.0, KEY.0, KEY.1), INK.times(0.35));
        }
        to.text(self.state(), at(KEY.0 * 0.5, 50.0), UNIT, if self.running { INK } else { SOFT }, Side::Middle);
        to.text(pick("Hold to clear fixed notches", "長押しで固定ノッチを消す"), at(KEY.0 * 0.5, 108.0), UNIT, SOFT, Side::Middle);
    }
    fn says(&self) -> String {
        format!("Ring Out {}", self.state())
    }
}

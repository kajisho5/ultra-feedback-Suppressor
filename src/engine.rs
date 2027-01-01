//! 検出からEQまでをつなぐ。volundには依存しない（docs/DESIGN.md 4.1）

use crate::bank::{Bank, CELL};
use crate::detect::{ASKS, Detector, MOST, Notch};
use crate::fft::{Fft, hann, pair_power};
use crate::layout::Layout;
use crate::rehearse::{Rehearsal, Stage};
use crate::shape::{depth, spread, strength};
use crate::solve::{SWEEPS, Solver};

pub struct Engine {
    layout: Layout,
    bank: Bank,
    detector: Detector,
    pub rehearsal: Rehearsal,
    solver: Solver,
    fft: Fft,
    window: Vec<f32>,
    ring: [Vec<f32>; 2],
    re: Vec<f32>,
    im: Vec<f32>,
    db: Vec<f32>,
    goal: Vec<f32>,
    from: Vec<f32>, // ホップの初めのベルの深さ
    to: Vec<f32>,   // ホップの終わりのベルの深さ
    hop: usize,
    seconds: f32, // 1ホップの長さ
    place: usize, // ringの次に書く所
    count: usize, // ホップの中で何サンプル進んだか
    step: usize,  // 分析を何段まで済ませたか
    spent: usize, // 済ませた段の重さの合計
}

/// パワーをdBに直す処理を、何段に分けるか
const SLICES: usize = 4;

/// 固定ノッチがこれより深く効いている周波数は、判定せずにカットする（dB）
const KNOWN_DB: f32 = -2.0;

/// この段で、前のホップで見つけた候補を1つ判定するか。軽いFFTの段に1つずつ足す
fn judges(step: usize) -> bool {
    step % 2 == 1 && step < 2 * ASKS
}

/// ホップ長。どれも32の倍数で、約4 ms
fn hop_of(rate: f64) -> usize {
    let cells = (rate * 0.004 / CELL as f64).round().max(1.0) as usize;
    CELL * cells
}

impl Engine {
    pub fn new(rate: f64) -> Self {
        let (layout, hop) = (Layout::new(rate), hop_of(rate));
        let window = hop * 8;
        let size = window.next_power_of_two();
        Engine {
            bank: Bank::new(&layout, rate),
            detector: Detector::new(rate as f32, size, window, hop),
            rehearsal: Rehearsal::default(),
            solver: Solver::new(&layout, rate),
            fft: Fft::new(size),
            window: hann(window),
            ring: [vec![0.0; window], vec![0.0; window]],
            re: vec![0.0; size],
            im: vec![0.0; size],
            db: vec![-120.0; size / 2 + 1],
            goal: vec![0.0; layout.len()],
            from: vec![0.0; layout.len()],
            to: vec![0.0; layout.len()],
            layout,
            hop,
            seconds: hop as f32 / rate as f32,
            place: 0,
            count: 0,
            step: 0,
            spent: 0,
        }
    }

    pub fn notches(&self) -> &[Notch; MOST] {
        &self.detector.notches
    }

    /// 空きノッチがなく、止められないハウリングがある
    pub fn full(&self) -> bool {
        self.detector.full()
    }

    /// 自動ノッチに掛けるStrength。ハウリング取りの間と、終わってchフェーダーを下げてもらう間は、必ず止められるように100 %とする
    pub fn amount(&self, strength: f32) -> f32 {
        if self.rehearsal.stage() == Stage::Idle { strength } else { 100.0 }
    }

    /// ハウリング取りを始める、または終える
    pub fn rehearse(&mut self) {
        self.rehearsal.toggle(&self.detector.notches);
    }

    /// 始めの状態に戻す。固定ノッチは残し、初めの音から効かせる
    pub fn clear(&mut self) {
        self.bank.clear();
        self.detector.clear();
        self.solver.clear();
        self.rehearsal.stop();
        self.aim(0.0);
        self.solver.solve(&self.goal);
        self.from.copy_from_slice(&self.solver.y);
        self.to.copy_from_slice(&self.solver.y);
        self.ring.iter_mut().for_each(|ring| ring.fill(0.0));
        (self.place, self.count, self.step, self.spent) = (0, 0, 0, 0);
    }

    /// `sound` は1chか2ch。長さは自由。`amount` はStrength（%）、`muted` は後段で音を止めているか
    pub fn process(&mut self, sound: &mut [&mut [f32]], amount: f32, muted: bool) {
        let all = sound.first().map_or(0, |one| one.len());
        let mut done = 0;
        while done < all {
            if self.count.is_multiple_of(CELL) {
                let part = (self.count + CELL) as f32 / self.hop as f32;
                self.bank.aim(self.from.iter().zip(&self.to).map(|(a, b)| if part >= 1.0 { *b } else { a + (b - a) * part }));
            }
            let n = (all - done).min(CELL - self.count % CELL);
            for i in 0..n {
                for (c, ring) in self.ring.iter_mut().enumerate() {
                    ring[self.place] = sound.get(c).map_or(0.0, |one| one[done + i]);
                }
                self.place = (self.place + 1) % self.window.len();
            }
            match sound {
                [one] => self.bank.process(&mut [&mut one[done..done + n]]),
                [left, right, ..] => self.bank.process(&mut [&mut left[done..done + n], &mut right[done..done + n]]),
                [] => {}
            }
            done += n;
            self.count += n;
            if self.count.is_multiple_of(CELL) {
                self.work(amount, muted);
            }
            if self.count == self.hop {
                self.count = 0;
                self.step = 0;
                self.spent = 0;
                self.from.copy_from_slice(&self.to);
                self.to.copy_from_slice(&self.solver.y);
            }
        }
    }

    /// 自動ノッチと固定ノッチを重ねて、`goal` を作る。Strengthは自動ノッチだけに掛ける
    fn aim(&mut self, amount: f32) {
        self.goal.fill(0.0);
        for notch in self.detector.notches.iter().filter(|notch| notch.gr_db < 0.0) {
            spread(&self.layout, notch.hz, strength(notch.gr_db, amount), &mut self.goal);
        }
        for fixed in self.rehearsal.used() {
            spread(&self.layout, fixed.hz, fixed.gr_db, &mut self.goal);
        }
    }

    /// 分析の1段の重さ。実測した計算時間の比（docs/DESIGN.md 4.2）
    fn cost(&self, step: usize) -> usize {
        let fft = self.fft.stages();
        match step {
            0 => 24,
            step if step <= fft => 5 + 8 * usize::from(judges(step)),
            step if step <= fft + SLICES => 12,
            step if step == fft + SLICES + 1 => 24,
            _ => 19,
        }
    }

    /// 1ホップぶんの分析を、ホップの中の全セルへ、重さが均等になるように分けて進める。
    /// 何台も並べたとき、全台の重い計算が同じ瞬間に重なって音切れするのを防ぐ
    fn work(&mut self, amount: f32, muted: bool) {
        let steps = self.fft.stages() + SLICES + SWEEPS + 2;
        let all: usize = (0..steps).map(|step| self.cost(step)).sum();
        let until = (all * self.count).div_ceil(self.hop);
        while self.spent < until {
            let step = self.step;
            self.step += 1;
            self.spent += self.cost(step);
            if judges(step) {
                self.detector.judge();
            }
            if !self.analyze(step, amount, muted) {
                self.clear();
                return;
            }
        }
    }

    /// 分析の1段。NaNや無限大が届いていたら `false`
    fn analyze(&mut self, step: usize, amount: f32, muted: bool) -> bool {
        if step == 0 {
            self.load();
            return true;
        }
        let (step, stages) = (step - 1, self.fft.stages());
        if step < stages {
            self.fft.stage(step, &mut self.re, &mut self.im);
            return true;
        }
        let step = step - stages;
        if step < SLICES {
            return self.measure(step);
        }
        match step - SLICES {
            0 => {
                let amount = self.amount(amount);
                let fixed = self.rehearsal.fixed;
                let known = |hz| fixed.iter().any(|one| depth(&self.layout, one.hz, one.gr_db, hz) < KNOWN_DB);
                self.detector.hop(&self.db, muted, self.rehearsal.running(), amount, known);
                self.rehearsal.hop(&self.detector.notches, muted, self.seconds);
                self.aim(amount);
                self.solver.start(&self.goal);
            }
            SWEEPS.. => {
                self.solver.sweep();
                self.solver.finish();
            }
            _ => self.solver.sweep(),
        }
        true
    }

    /// 直近の音に窓を掛けて、FFTの入力の順に並べる
    fn load(&mut self) {
        let (new, old) = (self.place, self.window.len() - self.place);
        for i in 0..self.re.len() {
            let to = self.fft.place(i);
            let from = if i < old { new + i } else { i - old };
            let w = self.window.get(i).copied().unwrap_or(0.0);
            self.re[to] = self.ring[0].get(from).map_or(0.0, |x| x * w);
            self.im[to] = self.ring[1].get(from).map_or(0.0, |x| x * w);
        }
    }

    /// スペクトルの `slice` 番目の部分をdBに直す。フィルターの中に残る前に捨てられるよう、NaNや無限大を見つけたら `false`
    fn measure(&mut self, slice: usize) -> bool {
        // フルスケールのサイン波が0 dBになる係数
        let scale = (4.0 / self.window.len() as f32).powi(2);
        let long = self.db.len().div_ceil(SLICES);
        let from = slice * long;
        let mut sound = true;
        for (k, db) in self.db.iter_mut().enumerate().skip(from).take(long) {
            let [l, r] = pair_power(&self.re, &self.im, k);
            *db = 10.0 * ((l + r) * scale + 1.0e-12).log10();
            sound &= db.is_finite();
        }
        sound
    }
}

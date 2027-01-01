//! 検出からEQまでをつなぐ。volundには依存しない（docs/DESIGN.md 4.1）

use crate::bank::{Bank, CELL};
use crate::detect::{Detector, MOST, Notch};
use crate::fft::{Fft, hann, pair_power};
use crate::layout::Layout;
use crate::shape::{spread, strength};
use crate::solve::Solver;

pub struct Engine {
    layout: Layout,
    bank: Bank,
    detector: Detector,
    solver: Solver,
    fft: Fft,
    window: Vec<f32>,
    ring: [Vec<f32>; 2],
    re: Vec<f32>,
    im: Vec<f32>,
    db: Vec<f32>,
    goal: Vec<f32>,
    from: Vec<f32>, // ホップの初めのベルの深さ
    hop: usize,
    place: usize, // ringの次に書く所
    count: usize, // ホップの中で何サンプル進んだか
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
            solver: Solver::new(&layout, rate),
            fft: Fft::new(size),
            window: hann(window),
            ring: [vec![0.0; window], vec![0.0; window]],
            re: vec![0.0; size],
            im: vec![0.0; size],
            db: vec![-120.0; size / 2 + 1],
            goal: vec![0.0; layout.len()],
            from: vec![0.0; layout.len()],
            layout,
            hop,
            place: 0,
            count: 0,
        }
    }

    pub fn notches(&self) -> &[Notch; MOST] {
        &self.detector.notches
    }

    /// 空きノッチがなく、止められないハウリングがある
    pub fn full(&self) -> bool {
        self.detector.full()
    }

    /// 始めの状態に戻す
    pub fn clear(&mut self) {
        self.bank.clear();
        self.detector.clear();
        self.solver.clear();
        self.from.fill(0.0);
        self.ring.iter_mut().for_each(|ring| ring.fill(0.0));
        (self.place, self.count) = (0, 0);
    }

    /// `sound` は1chか2ch。長さは自由。`amount` はStrength（%）、`muted` は後段で音を止めているか
    pub fn process(&mut self, sound: &mut [&mut [f32]], amount: f32, muted: bool) {
        let all = sound.first().map_or(0, |one| one.len());
        let mut done = 0;
        while done < all {
            if self.count.is_multiple_of(CELL) {
                let part = (self.count + CELL) as f32 / self.hop as f32;
                let (from, to) = (&self.from, &self.solver.y);
                self.bank.aim(from.iter().zip(to).map(|(a, b)| if part >= 1.0 { *b } else { a + (b - a) * part }));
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
            if self.count == self.hop {
                self.count = 0;
                self.listen(amount, muted);
            }
        }
    }

    fn listen(&mut self, amount: f32, muted: bool) {
        let n = self.window.len();
        for (to, ring) in [&mut self.re, &mut self.im].into_iter().zip(&self.ring) {
            let (new, old) = ring.split_at(self.place);
            for ((to, x), w) in to.iter_mut().zip(old.iter().chain(new)).zip(&self.window) {
                *to = x * w;
            }
            to[n..].fill(0.0);
        }
        self.fft.forward(&mut self.re, &mut self.im);
        // フルスケールのサイン波が0 dBになる係数
        let scale = (4.0 / n as f32).powi(2);
        for (k, db) in self.db.iter_mut().enumerate() {
            let [l, r] = pair_power(&self.re, &self.im, k);
            *db = 10.0 * ((l + r) * scale + 1.0e-12).log10();
        }
        // NaNや無限大が届いたら、フィルターの中に残る前に捨てる
        if !self.db.iter().all(|db| db.is_finite()) {
            self.clear();
            return;
        }
        self.detector.hop(&self.db, muted);
        self.goal.fill(0.0);
        for notch in self.detector.notches.iter().filter(|notch| notch.gr_db < 0.0) {
            spread(&self.layout, notch.hz, strength(notch.gr_db, amount), &mut self.goal);
        }
        self.from.copy_from_slice(&self.solver.y);
        self.solver.solve(&self.goal);
    }
}

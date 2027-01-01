//! 目標のGRを、重なり合うベルの深さに分ける。カットだけで解く非負最小二乗（docs/DESIGN.md 4.6）

use crate::bank::bell_db;
use crate::layout::Layout;

const PROBE: f32 = -12.0;
const CALM: f32 = 0.02;
const DEEPEST: f32 = -36.0;
pub const SWEEPS: usize = 8;
/// 目標のあるバンドの、この本数隣までを動かす
const REACH: usize = 3;

pub struct Solver {
    n: usize,
    shape: Vec<f32>, // [ベル][中心周波数]。ベル1本の応答を PROBE で割ったもの
    pub y: Vec<f32>,
    rest: Vec<f32>, // 重み付きの残差
    weight: Vec<f32>,
    busy: Vec<bool>,
    goal: Vec<f32>, // 前に解いた目標
    done: bool,     // その目標で、もう動かない
    most: f32,      // 直前の反復で、いちばん大きく動いた量
}

impl Solver {
    pub fn new(layout: &Layout, rate: f64) -> Self {
        let n = layout.len();
        let shape = (0..n * n).map(|at| bell_db(layout.hz[at / n], layout.q[at / n], PROBE, layout.hz[at % n], rate as f32) / PROBE).collect();
        Solver { n, shape, y: vec![0.0; n], rest: vec![0.0; n], weight: vec![1.0; n], busy: vec![false; n], goal: vec![0.0; n], done: true, most: 0.0 }
    }

    /// 始めの状態に戻す
    pub fn clear(&mut self) {
        self.y.fill(0.0);
        self.goal.fill(0.0);
        self.done = true;
    }

    /// `goal` は0以下のdB。答えは `y`
    pub fn solve(&mut self, goal: &[f32]) {
        self.start(goal);
        (0..SWEEPS).for_each(|_| self.sweep());
        self.finish();
    }

    /// 解き始める。このあと `sweep()` を `SWEEPS` 回、最後に `finish()` を呼ぶ
    pub fn start(&mut self, goal: &[f32]) {
        if self.done && self.goal == goal {
            return;
        }
        self.done = false;
        self.goal.copy_from_slice(goal);
        let n = self.n;
        for i in 0..n {
            let near = i.saturating_sub(REACH)..(i + REACH + 1).min(n);
            self.busy[i] = self.y[i] < 0.0 || goal[near].iter().any(|t| *t < 0.0);
            self.weight[i] = (1.0 - 4.0 * goal[i] / 30.0).powi(2);
            self.rest[i] = -goal[i];
        }
        for i in (0..n).filter(|i| self.y[*i] < 0.0) {
            let y = self.y[i];
            self.rest.iter_mut().zip(&self.shape[i * n..]).for_each(|(r, h)| *r += h * y);
        }
    }

    pub fn sweep(&mut self) {
        if self.done {
            return;
        }
        let n = self.n;
        self.most = 0.0;
        for i in 0..n {
            if !self.busy[i] {
                continue;
            }
            let row = &self.shape[i * n..(i + 1) * n];
            let (mut slope, mut bend) = (CALM * self.y[i], CALM);
            for ((h, r), w) in row.iter().zip(&self.rest).zip(&self.weight) {
                slope += w * h * r;
                bend += w * h * h;
            }
            let to = (self.y[i] - slope / bend).clamp(DEEPEST, 0.0);
            let by = to - self.y[i];
            self.most = self.most.max(by.abs());
            if by != 0.0 {
                self.y[i] = to;
                self.rest.iter_mut().zip(row).for_each(|(r, h)| *r += h * by);
            }
        }
    }

    pub fn finish(&mut self) {
        if self.done {
            return;
        }
        self.done = self.most < 0.001;
        // 戻りきる手前の、聞こえない深さは0にする
        self.y.iter_mut().filter(|y| **y > -0.001).for_each(|y| *y = 0.0);
    }
}

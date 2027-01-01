//! カット専用のTPT/ZDFピーキングEQバンク。直列のベルを4本ずつ、1サンプルずらして同時に計算する

use crate::layout::{Layout, MOST};
use std::f64::consts::PI;

/// 係数を計算し直す間隔。間は線形補間する
pub const CELL: usize = 32;
const LANES: usize = 4;
type Four = [f32; LANES];

/// ベル1本の係数（a1、a2、a3、m1）
pub fn bell(g: f32, q: f32, db: f32) -> [f32; 4] {
    let gain = 10.0_f32.powf(db * 0.05);
    let k = 1.0 / (gain.sqrt() * q);
    let a1 = 1.0 / (1.0 + g * (g + k));
    [a1, g * a1, g * g * a1, (gain - 1.0) * k]
}

/// 双一次変換したあとの、周波数の座標
pub fn warp(hz: f32, rate: f32) -> f64 {
    (PI * f64::from(hz) / f64::from(rate)).tan()
}

/// ベル1本のパワーの倍率。中心の座標に対する比を渡す
pub fn power(q: f32, db: f32) -> impl Fn(f64) -> f64 {
    let gain = 10.0_f64.powf(f64::from(db) * 0.05);
    let k = 1.0 / (gain.sqrt() * f64::from(q));
    move |x| {
        let (real, side) = ((1.0 - x * x).powi(2), (k * x).powi(2));
        (real + side * gain * gain) / (real + side)
    }
}

/// `at` HzでのベルのゲインをdBで返す
pub fn bell_db(hz: f32, q: f32, db: f32, at: f32, rate: f32) -> f32 {
    (10.0 * power(q, db)(warp(at, rate) / warp(hz, rate)).log10()) as f32
}

#[derive(Clone, Copy, Default)]
struct Group {
    now: [Four; 4],
    step: [Four; 4],
    state: [[Four; 2]; 2], // チャンネルごとの ic1 と ic2
    awake: bool, // 0 dBでないベルがある、または動いている途中
}

pub struct Bank {
    groups: Vec<Group>,
    g: Vec<f32>,
    q: Vec<f32>,
    db: Vec<f32>,
}

impl Bank {
    pub fn new(layout: &Layout, rate: f64) -> Self {
        let mut bank = Bank {
            groups: vec![Group::default(); MOST / LANES],
            g: layout.hz.iter().map(|f| (PI * f64::from(*f) / rate).tan() as f32).collect(),
            q: layout.q.clone(),
            db: vec![0.0; layout.len()],
        };
        bank.clear();
        bank
    }

    /// 全部のベルを0 dBにして、音の履歴を消す
    pub fn clear(&mut self) {
        self.db.fill(0.0);
        for (i, (g, q)) in self.g.iter().zip(&self.q).enumerate() {
            let c = bell(*g, *q, 0.0);
            (0..4).for_each(|j| self.groups[i / LANES].now[j][i % LANES] = c[j]);
        }
        for group in &mut self.groups {
            (group.step, group.state, group.awake) = Default::default();
        }
    }

    /// 次の `CELL` サンプルで `db` へ動かす
    pub fn aim(&mut self, db: impl Iterator<Item = f32>) {
        for (i, to) in db.enumerate().take(self.db.len()) {
            let (group, lane) = (&mut self.groups[i / LANES], i % LANES);
            if to == self.db[i] {
                // 補間の端数を残さない。動いていなければ何も変わらない
                if group.step.iter().any(|step| step[lane] != 0.0) {
                    let goal = bell(self.g[i], self.q[i], to);
                    (0..4).for_each(|j| (group.now[j][lane], group.step[j][lane]) = (goal[j], 0.0));
                }
                continue;
            }
            let (from, goal) = (bell(self.g[i], self.q[i], self.db[i]), bell(self.g[i], self.q[i], to));
            for j in 0..4 {
                (group.now[j][lane], group.step[j][lane]) = (from[j], (goal[j] - from[j]) / CELL as f32);
            }
            self.db[i] = to;
        }
        // 4本とも0 dBなら出力は入力と同じなので、計算を省く。次に下げ始めるときは履歴なしから始める
        for (group, db) in self.groups.iter_mut().zip(self.db.chunks(LANES)) {
            let awake = db.iter().any(|db| *db < 0.0) || group.step.iter().flatten().any(|step| *step != 0.0);
            if group.awake && !awake {
                group.state = Default::default();
            }
            group.awake = awake;
        }
    }

    /// 係数の進みは全チャンネルで同じなので、まとめて渡す。長さは `CELL` 以下
    pub fn process(&mut self, sound: &mut [&mut [f32]]) {
        let n = sound.first().map_or(0, |one| one.len());
        for group in self.groups.iter_mut().filter(|group| group.awake) {
            for (channel, sound) in sound.iter_mut().enumerate().take(2) {
                group.run(channel, sound);
            }
            for (now, step) in group.now.iter_mut().zip(&group.step) {
                (0..LANES).for_each(|k| now[k] += step[k] * n as f32);
            }
        }
    }
}

impl Group {
    #[inline]
    fn run(&mut self, channel: usize, sound: &mut [f32]) {
        let n = sound.len();
        let [mut s1, mut s2] = self.state[channel];
        // 列kは、kサンプル遅れて同じ音を受け取る
        let mut c = self.now;
        for (c, step) in c.iter_mut().zip(&self.step) {
            (0..LANES).for_each(|k| c[k] -= step[k] * k as f32);
        }
        let mut pipe = [0.0; LANES]; // 各列の出力
        for t in 0..n + LANES - 1 {
            let x = [if t < n { sound[t] } else { 0.0 }, pipe[0], pipe[1], pipe[2]];
            let (mut n1, mut n2) = (s1, s2);
            for k in 0..LANES {
                let v3 = x[k] - s2[k];
                let v1 = c[0][k] * s1[k] + c[1][k] * v3;
                let v2 = s2[k] + c[1][k] * s1[k] + c[2][k] * v3;
                n1[k] = 2.0 * v1 - s1[k];
                n2[k] = 2.0 * v2 - s2[k];
                pipe[k] = x[k] + c[3][k] * v1;
            }
            if t >= LANES - 1 && t < n {
                (s1, s2) = (n1, n2);
            } else {
                // 音が入っている列だけ進める
                for k in 0..LANES {
                    if t >= k && t - k < n {
                        (s1[k], s2[k]) = (n1[k], n2[k]);
                    }
                }
            }
            if t >= LANES - 1 {
                sound[t - (LANES - 1)] = pipe[LANES - 1];
            }
            for (c, step) in c.iter_mut().zip(&self.step) {
                (0..LANES).for_each(|k| c[k] += step[k]);
            }
        }
        self.state[channel] = [s1, s2];
    }
}

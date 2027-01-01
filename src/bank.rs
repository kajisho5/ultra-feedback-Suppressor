//! カット専用のTPT/ZDFピーキングEQバンク。働いているベルだけを集め、直列の8本ずつを、1サンプルずらして同時に計算する

use crate::layout::Layout;
use std::f64::consts::PI;

/// 係数を計算し直す間隔。間は線形補間する
pub const CELL: usize = 32;
/// 同時に計算するベルの数
const WIDE: usize = 8;
/// 列ごとに並べた値
type Row = [f32; WIDE];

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
struct Bell {
    now: [f32; 4],
    step: [f32; 4],
    state: [[f32; 2]; 2], // チャンネルごとの ic1 と ic2
    db: f32,
    awake: bool, // 0 dBでない、または動いている途中
}

pub struct Bank {
    bells: Vec<Bell>,
    g: Vec<f32>,
    q: Vec<f32>,
}

impl Bank {
    pub fn new(layout: &Layout, rate: f64) -> Self {
        let mut bank = Bank {
            bells: vec![Bell::default(); layout.len()],
            g: layout.hz.iter().map(|f| (PI * f64::from(*f) / rate).tan() as f32).collect(),
            q: layout.q.clone(),
        };
        bank.clear();
        bank
    }

    /// 全部のベルを0 dBにして、音の履歴を消す
    pub fn clear(&mut self) {
        for (one, (g, q)) in self.bells.iter_mut().zip(self.g.iter().zip(&self.q)) {
            *one = Bell { now: bell(*g, *q, 0.0), ..Bell::default() };
        }
    }

    /// 次の `CELL` サンプルで `db` へ動かす
    pub fn aim(&mut self, db: impl Iterator<Item = f32>) {
        for ((one, to), (g, q)) in self.bells.iter_mut().zip(db).zip(self.g.iter().zip(&self.q)) {
            if to != one.db {
                let goal = bell(*g, *q, to);
                one.now = bell(*g, *q, one.db);
                one.step = std::array::from_fn(|j| (goal[j] - one.now[j]) / CELL as f32);
                (one.db, one.awake) = (to, true);
            } else if one.awake {
                // 補間の端数を残さない
                (one.now, one.step) = (bell(*g, *q, to), [0.0; 4]);
                // 0 dBなら出力は入力と同じなので、計算を省く。次に下げ始めるときは履歴なしから始める
                if to == 0.0 {
                    (one.state, one.awake) = Default::default();
                }
            }
        }
    }

    /// 係数の進みは全チャンネルで同じなので、まとめて渡す。長さは `CELL` 以下
    pub fn process(&mut self, sound: &mut [&mut [f32]]) {
        let (mut picks, mut count) = ([0; WIDE], 0);
        for i in 0..self.bells.len() {
            if self.bells[i].awake {
                picks[count] = i;
                count += 1;
            }
            if count == WIDE {
                self.run(&picks, sound);
                count = 0;
            }
        }
        if count > 0 {
            self.run(&picks[..count], sound);
        }
    }

    /// 選んだベルを、番号順の直列として計算する。余った列は、入力をそのまま通す
    fn run(&mut self, picks: &[usize], sound: &mut [&mut [f32]]) {
        let n = sound.first().map_or(0, |one| one.len());
        let (mut now, mut step) = ([[0.0; WIDE]; 4], [[0.0; WIDE]; 4]);
        for (k, i) in picks.iter().enumerate() {
            (0..4).for_each(|j| (now[j][k], step[j][k]) = (self.bells[*i].now[j], self.bells[*i].step[j]));
        }
        let still = step.iter().flatten().all(|step| *step == 0.0);
        for (channel, sound) in sound.iter_mut().enumerate().take(2) {
            let mut state = [[0.0; WIDE]; 2];
            for (k, i) in picks.iter().enumerate() {
                (0..2).for_each(|j| state[j][k] = self.bells[*i].state[channel][j]);
            }
            if still {
                pass::<false>(&now, &step, &mut state, sound);
            } else {
                pass::<true>(&now, &step, &mut state, sound);
            }
            for (k, i) in picks.iter().enumerate() {
                (0..2).for_each(|j| self.bells[*i].state[channel][j] = state[j][k]);
            }
        }
        for i in picks {
            let one = &mut self.bells[*i];
            (0..4).for_each(|j| one.now[j] += one.step[j] * n as f32);
        }
    }
}

/// 1チャンネルぶん。列kは、kサンプル遅れて同じ音を受け取る。`MOVE` は係数が動いている途中か。
/// 呼び出し元に展開されるとSIMD化されず、2倍遅くなるので、別の関数のままにする
#[inline(never)]
fn pass<const MOVE: bool>(now: &[Row; 4], step: &[Row; 4], state: &mut [Row; 2], sound: &mut [f32]) {
    let n = sound.len();
    let [mut s1, mut s2] = *state;
    let mut c = *now;
    for (c, step) in c.iter_mut().zip(step) {
        (0..WIDE).for_each(|k| c[k] -= step[k] * k as f32);
    }
    let mut pipe = [0.0; WIDE]; // 各列の出力
    for t in 0..n + WIDE - 1 {
        let mut x = [if t < n { sound[t] } else { 0.0 }; WIDE];
        x[1..].copy_from_slice(&pipe[..WIDE - 1]);
        let (mut n1, mut n2) = (s1, s2);
        for k in 0..WIDE {
            let v3 = x[k] - s2[k];
            let v1 = c[0][k] * s1[k] + c[1][k] * v3;
            let v2 = s2[k] + c[1][k] * s1[k] + c[2][k] * v3;
            n1[k] = 2.0 * v1 - s1[k];
            n2[k] = 2.0 * v2 - s2[k];
            pipe[k] = x[k] + c[3][k] * v1;
        }
        if t >= WIDE - 1 && t < n {
            (s1, s2) = (n1, n2);
        } else {
            // 音が入っている列だけ進める
            for k in 0..WIDE {
                if t >= k && t - k < n {
                    (s1[k], s2[k]) = (n1[k], n2[k]);
                }
            }
        }
        if t >= WIDE - 1 {
            sound[t - (WIDE - 1)] = pipe[WIDE - 1];
        }
        if MOVE {
            for (c, step) in c.iter_mut().zip(step) {
                (0..WIDE).for_each(|k| c[k] += step[k]);
            }
        }
    }
    *state = [s1, s2];
}

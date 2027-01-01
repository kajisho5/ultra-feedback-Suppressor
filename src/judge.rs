//! 候補がハウリングか、歌や楽器かを判定する小さなニューラルネット（docs/DESIGN.md 5章）
//!
//! 浅くカットしたときに入力の音量がどう変わるかも見る。ハウリングはループを通るので下がり、歌や楽器は変わらない。

/// 見るフレームの数。約128 ms
pub const SPAN: usize = 32;
/// 1フレームから取り出す値の数
const ROWS: usize = 18;
/// フレームによらない入力の数
pub const FACTS: usize = 7;
/// 見る周波数の上限（Hz）
const TOP: f32 = 20500.0;

const KERNEL: usize = 5;
const FIRST: usize = 12;
const SECOND: usize = 12;
const DENSE: usize = 16;
const LONG: usize = (SPAN - KERNEL) / 2 + 1;
const SHORT: usize = (LONG - KERNEL) / 2 + 1;
const FLAT: usize = SECOND * SHORT + FACTS;
const WEIGHTS: usize = (ROWS * KERNEL + 1) * FIRST + (FIRST * KERNEL + 1) * SECOND + (FLAT + 1) * DENSE + DENSE + 1;

/// PyTorchで学習した重み。f32、リトルエンディアン
static LEARNED: &[u8; WEIGHTS * 4] = include_bytes!("judge.bin");

pub type Patch = [[f32; SPAN]; ROWS];

/// 重み。メモリは作るときだけ確保する
pub struct Judge {
    first: Vec<f32>,
    second: Vec<f32>,
    dense: Vec<f32>,
    last: Vec<f32>,
}

/// `rest` の先頭から `n` 個を切り出す
fn cut(rest: &mut Vec<f32>, n: usize) -> Vec<f32> {
    let tail = rest.split_off(n);
    std::mem::replace(rest, tail)
}

/// 畳み込み（幅5、2つおき）とReLU。`w` は重み、続けてバイアス
fn convolve<const IN: usize, const OUT: usize, const FROM: usize, const TO: usize>(w: &[f32], x: &[[f32; FROM]; IN]) -> [[f32; TO]; OUT] {
    let (w, bias) = w.split_at(IN * OUT * KERNEL);
    let mut y = [[0.0; TO]; OUT];
    for ((y, w), bias) in y.iter_mut().zip(w.chunks_exact(IN * KERNEL)).zip(bias) {
        y.fill(*bias);
        for (x, w) in x.iter().zip(w.as_chunks::<KERNEL>().0) {
            for (y, x) in y.iter_mut().zip(x.windows(KERNEL).step_by(2)) {
                *y += x.iter().zip(w).map(|(x, w)| x * w).sum::<f32>();
            }
        }
        y.iter_mut().for_each(|y| *y = y.max(0.0));
    }
    y
}

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

impl Judge {
    pub fn new() -> Self {
        let mut rest: Vec<f32> = LEARNED.as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        let first = cut(&mut rest, (ROWS * KERNEL + 1) * FIRST);
        let second = cut(&mut rest, (FIRST * KERNEL + 1) * SECOND);
        let dense = cut(&mut rest, (FLAT + 1) * DENSE);
        Judge { first, second, dense, last: rest }
    }

    /// 大きいほどハウリングらしい
    pub fn score(&self, patch: &Patch, facts: &[f32; FACTS]) -> f32 {
        let one: [[f32; LONG]; FIRST] = convolve(&self.first, patch);
        let two: [[f32; SHORT]; SECOND] = convolve(&self.second, &one);
        let mut flat = [0.0; FLAT];
        let (sounds, rest) = flat.split_at_mut(SECOND * SHORT);
        sounds.copy_from_slice(two.as_flattened());
        rest.copy_from_slice(facts);
        let (w, bias) = self.dense.split_at(FLAT * DENSE);
        let mut three = [0.0; DENSE];
        for ((y, w), bias) in three.iter_mut().zip(w.as_chunks::<FLAT>().0).zip(bias) {
            *y = (dot(w, &flat) + bias).max(0.0);
        }
        dot(&self.last, &three) + self.last[DENSE]
    }
}

/// 直近のスペクトル。平均をすぐ求められるよう、累積和も残す
pub struct Past {
    db: Vec<f32>,
    sums: Vec<f32>,
    wide: usize, // 1フレームのビン数
    place: usize, // 次に書くフレーム。いちばん古い
}

impl Past {
    pub fn new(bin_hz: f32, bins: usize) -> Self {
        let wide = ((TOP / bin_hz) as usize).min(bins);
        Past { db: vec![-110.0; wide * SPAN], sums: vec![0.0; wide * SPAN], wide, place: 0 }
    }

    pub fn clear(&mut self) {
        self.db.fill(-110.0);
        self.sums.fill(0.0);
    }

    /// `sums[i]` は `db[0..i]` の和
    pub fn push(&mut self, db: &[f32], sums: &[f32]) {
        let at = self.place * self.wide..(self.place + 1) * self.wide;
        for (to, x) in self.db[at.clone()].iter_mut().zip(db) {
            *to = x.max(-110.0);
        }
        self.sums[at].copy_from_slice(&sums[..self.wide]);
        self.place = (self.place + 1) % SPAN;
    }

    /// `bin` のまわりの動き。`gr` は古い順のGR（dB）
    pub fn patch(&self, bin: f32, gr: &[f32; SPAN]) -> Patch {
        let mut patch = [[0.0; SPAN]; ROWS];
        let (top, c) = (self.wide as i32, bin.round() as i32);
        let reach = ((c as f32 * 0.35) as i32).max(10);
        let (a, b) = ((c - reach).max(1), (c + reach).min(top - 1));
        let (from, to) = ((c - 4).clamp(a, b), (c + 4).clamp(a, b));
        let many = (from - a + b - to).max(1) as f32;
        for t in 0..SPAN {
            let start = (self.place + t) % SPAN * self.wide;
            let (db, sums) = (&self.db[start..start + self.wide], &self.sums[start..start + self.wide]);
            let at = |k: i32| db[k.clamp(0, top - 1) as usize];
            for r in 0..13 {
                patch[r as usize][t] = at(c + r - 6);
            }
            for (row, ratio) in patch[13..16].iter_mut().zip([2.0, 3.0, 0.5]) {
                let k = (bin * ratio).round() as i32;
                row[t] = at(k - 1).max(at(k)).max(at(k + 1));
            }
            let sum = |k: i32| sums[k as usize];
            patch[16][t] = (sum(from) - sum(a) + sum(b) - sum(to)) / many;
        }
        // 終わりの8フレームの平均レベルを0とする
        let level = patch[6][SPAN - 8..].iter().sum::<f32>() / 8.0;
        for x in patch[..17].as_flattened_mut() {
            *x = ((*x - level) / 20.0).clamp(-4.0, 2.0);
        }
        for (x, gr) in patch[17].iter_mut().zip(gr) {
            *x = gr / 10.0;
        }
        patch
    }
}

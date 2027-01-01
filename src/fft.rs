//! 2の累乗の複素FFT。検出器とアナライザーの両方で使う

use std::f64::consts::PI;

/// CPUのいちばん近いキャッシュに、余裕をもって収まる点数
const PART: usize = 512;

#[derive(Default)]
pub struct Fft {
    turns: Vec<[f32; 2]>, // 段ごとの cos と −sin
    order: Vec<u32>,
}

impl Fft {
    pub fn new(size: usize) -> Self {
        assert!(size.is_power_of_two() && size >= 2);
        let mut turns = vec![[0.0; 2]; size];
        let mut half = 1;
        while half < size {
            for i in 0..half {
                let (sin, cos) = (PI * i as f64 / half as f64).sin_cos();
                turns[half + i] = [cos as f32, -sin as f32];
            }
            half *= 2;
        }
        let bits = size.trailing_zeros();
        Fft { turns, order: (0..size as u32).map(|i| i.reverse_bits() >> (32 - bits)).collect() }
    }

    pub fn forward(&self, re: &mut [f32], im: &mut [f32]) {
        for (i, &j) in self.order.iter().enumerate() {
            let j = j as usize;
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        (0..self.stages()).for_each(|stage| self.stage(stage, re, im));
    }

    /// `i` 番目の入力を置く場所
    pub fn place(&self, i: usize) -> usize {
        self.order[i] as usize
    }

    /// `stage()` を何回に分けて呼ぶか
    pub fn stages(&self) -> usize {
        let size = self.order.len();
        let part = size.min(PART);
        size / part + (size / part).trailing_zeros() as usize
    }

    /// 変換の一部。入力を `place()` の順に並べてから、0から `stages()` の手前まで順に全部呼ぶと終わる。
    /// 初めは `PART` 点ずつ小さく変換し、そのあと全体をまとめる
    pub fn stage(&self, stage: usize, re: &mut [f32], im: &mut [f32]) {
        let size = self.order.len();
        assert!(re.len() == size && im.len() == size);
        let part = size.min(PART);
        if stage < size / part {
            let at = stage * part..(stage + 1) * part;
            let (re, im) = (&mut re[at.clone()], &mut im[at]);
            (0..part.trailing_zeros()).for_each(|k| self.merge(1 << k, re, im));
        } else {
            self.merge(part << (stage - size / part), re, im);
        }
    }

    /// `half` 点の変換2つずつを、1つにまとめる
    fn merge(&self, half: usize, re: &mut [f32], im: &mut [f32]) {
        let turns = &self.turns[half..2 * half];
        for (re, im) in re.chunks_exact_mut(2 * half).zip(im.chunks_exact_mut(2 * half)) {
            let ((ar, br), (ai, bi)) = (re.split_at_mut(half), im.split_at_mut(half));
            for ((((ar, br), ai), bi), [c, s]) in ar.iter_mut().zip(br).zip(ai).zip(bi).zip(turns) {
                let (r, i) = (*br * c - *bi * s, *br * s + *bi * c);
                (*br, *bi) = (*ar - r, *ai - i);
                (*ar, *ai) = (*ar + r, *ai + i);
            }
        }
    }
}

/// 実数2本を実部と虚部に入れて変換したあと、`k` 番目のビンのそれぞれのパワーを取り出す
pub fn pair_power(re: &[f32], im: &[f32], k: usize) -> [f32; 2] {
    let m = (re.len() - k) % re.len();
    let (ar, ai) = (re[k] + re[m], im[k] - im[m]);
    let (br, bi) = (im[k] + im[m], re[m] - re[k]);
    [(ar * ar + ai * ai) * 0.25, (br * br + bi * bi) * 0.25]
}

pub fn hann(size: usize) -> Vec<f32> {
    (0..size).map(|i| (0.5 - 0.5 * (2.0 * PI * i as f64 / size as f64).cos()) as f32).collect()
}

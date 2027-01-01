//! 2の累乗の複素FFT。検出器とアナライザーの両方で使う

use std::f64::consts::PI;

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
        let size = self.order.len();
        assert!(re.len() == size && im.len() == size);
        for (i, &j) in self.order.iter().enumerate() {
            let j = j as usize;
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut half = 1;
        while half < size {
            let turns = &self.turns[half..2 * half];
            for (re, im) in re.chunks_exact_mut(2 * half).zip(im.chunks_exact_mut(2 * half)) {
                let ((ar, br), (ai, bi)) = (re.split_at_mut(half), im.split_at_mut(half));
                for ((((ar, br), ai), bi), [c, s]) in ar.iter_mut().zip(br).zip(ai).zip(bi).zip(turns) {
                    let (r, i) = (*br * c - *bi * s, *br * s + *bi * c);
                    (*br, *bi) = (*ar - r, *ai - i);
                    (*ar, *ai) = (*ar + r, *ai + i);
                }
            }
            half *= 2;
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

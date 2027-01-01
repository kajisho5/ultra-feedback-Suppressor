//! バンドの中心周波数とQ（docs/DESIGN.md 4.2、4.7、付録A）

use std::f64::consts::PI;

/// これより上は、等間隔のバンドを並べる（Hz）
const EVEN: f64 = 15600.0;
const STEP: f64 = 737.226;
/// 中心周波数と、次のバンドまでの間隔（Hz）
const GAPS: [(f64, f64); 5] = [(28.09, 14.0), (1000.0, 45.0), (3200.0, 84.0), (5119.0, 132.0), (15622.52, 368.61)];
/// 間隔に対するベルの帯域幅
const WIDTH: f64 = 1.6;

#[derive(Clone, Debug)]
pub struct Layout {
    pub hz: Vec<f32>,
    pub q: Vec<f32>,
    /// 隣接バンドとの間隔（Hz）
    pub gap: Vec<f32>,
}

/// `hz` でのバンドの間隔（Hz）。ノッチは、中心からこの距離で深さが半分になる
pub fn gap_after(hz: f64) -> f64 {
    let i = GAPS.windows(2).position(|w| hz < w[1].0).unwrap_or(GAPS.len() - 2);
    let ((a, x), (b, y)) = (GAPS[i], GAPS[i + 1]);
    x + (y - x) * ((hz - a) / (b - a)).clamp(0.0, 1.0)
}

impl Layout {
    pub fn new(rate: f64) -> Self {
        let top = (0.495 * rate).min(24000.0);
        let mut hz = vec![GAPS[0].0];
        loop {
            let last = hz[hz.len() - 1];
            let next = last + if last < EVEN { gap_after(last) } else { STEP };
            if next >= top {
                break;
            }
            hz.push(next);
        }
        let n = hz.len();
        let gap = |i: usize| match i {
            0 => hz[1] - hz[0],
            _ if i == n - 1 => hz[n - 1] - hz[n - 2],
            _ => (hz[i + 1] - hz[i - 1]) * 0.5,
        };
        let q = (0..n).map(|i| {
            let w = 2.0 * PI * hz[i] / rate;
            // ナイキスト付近でベルの帯域幅が縮む分を補正する
            (((hz[i] / (WIDTH * gap(i))).clamp(0.7, 30.0) * w.sin() / w).max(0.7)) as f32
        }).collect();
        Layout { q, gap: (0..n).map(|i| gap(i) as f32).collect(), hz: hz.iter().map(|x| *x as f32).collect() }
    }
    pub fn len(&self) -> usize {
        self.hz.len()
    }
}

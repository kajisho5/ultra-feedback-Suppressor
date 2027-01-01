//! StrengthからGRを決め、ノッチの形に広げる（docs/DESIGN.md 4.5）

use crate::layout::Layout;

pub const FLOOR_DB: f32 = -30.0;

/// 検出器が求めたGR（0以下のdB）に、Strength（0〜100 %）を掛ける
pub fn strength(gr_db: f32, x: f32) -> f32 {
    if gr_db >= 0.0 {
        return 0.0;
    }
    let x = x.clamp(0.0, 100.0);
    let (p1, p2, p3, dry) = if x < 66.6 {
        (1.1, 2.0, 0.0, 1.0 - x / 66.6)
    } else if x < 95.0 {
        (1.1, 2.0, (x - 66.6) / 28.4, 0.0)
    } else {
        (1.1 + 0.02 * (x - 95.0), 2.0 - 0.01 * (x - 95.0), 1.0, 0.0)
    };
    let u = 10.0_f32.powf(gr_db * 0.05);
    let (a, b) = (u.powf(p1), u.powf(p2));
    let bent = ((1.0 - p3) * u + p3 * (a + (1.0 - u) * (b - a))).min(u);
    (20.0 * (bent + (1.0 - bent) * dry).log10()).clamp(FLOOR_DB, 0.0)
}

/// Strengthを掛けた結果が `db` になる、検出器のGR。いちばん深くしても届かなければ `FLOOR_DB`
pub fn before_strength(db: f32, x: f32) -> f32 {
    let (mut low, mut high) = (FLOOR_DB, 0.0);
    if strength(low, x) > db {
        return FLOOR_DB;
    }
    for _ in 0..12 {
        let mid = 0.5 * (low + high);
        *if strength(mid, x) > db { &mut high } else { &mut low } = mid;
    }
    high
}

/// 中心から `off` バンド離れた所に、ノッチの深さの何割が掛かるか。±1.5バンドの三角形を1.5倍し、頭を平らにした形
fn part(off: f32) -> f32 {
    (1.5 * (1.0 - off / 1.5)).clamp(0.0, 1.0)
}

/// `hz` のノッチが、`at` Hzに掛けるGR
pub fn depth(layout: &Layout, hz: f32, gr_db: f32, at: f32) -> f32 {
    let near = layout.hz.partition_point(|f| *f < at).min(layout.hz.len() - 1);
    gr_db * part((at - hz).abs() / layout.gap[near])
}

/// 1つのノッチを `goal` に重ねる
pub fn spread(layout: &Layout, hz: f32, gr_db: f32, goal: &mut [f32]) {
    for ((goal, f), gap) in goal.iter_mut().zip(&layout.hz).zip(&layout.gap) {
        *goal = goal.min(gr_db * part((f - hz).abs() / gap));
    }
}

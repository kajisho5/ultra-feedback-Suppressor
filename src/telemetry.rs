//! ノッチの状態をGUIへ送る形。1つの数に1ノッチを詰め、番号順に繰り返し送る
//!
//! 整数のまま `f32` に入る24ビットを使う：番号4、周波数12（20 Hz〜20 kHzの対数）、GR 8（0.125 dB刻み）。
//! 負の数は、GR上限に達していることを表す

use crate::detect::MOST;

/// GUIで見せるノッチ1つ。`gr_db` はStrengthを掛けたあとの値
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Notch {
    pub hz: f32,
    pub gr_db: f32,
    pub limit: bool,
}

const STEPS: f32 = 4095.0;
const FINE: f32 = 8.0;

pub fn pack(slot: usize, notch: &Notch) -> f32 {
    let place = ((notch.hz.max(20.0) / 20.0).log10() / 3.0 * STEPS).round().clamp(0.0, STEPS) as u32;
    let deep = (-notch.gr_db * FINE).round().clamp(0.0, 255.0) as u32;
    let word = ((slot % MOST) as u32) << 20 | place << 8 | deep;
    if notch.limit { -(word as f32) } else { word as f32 }
}

/// 番号とノッチ
pub fn unpack(word: f32) -> (usize, Notch) {
    let bits = word.abs() as u32;
    let hz = 20.0 * 1000.0_f32.powf((bits >> 8 & 0xfff) as f32 / STEPS);
    let gr_db = -((bits & 0xff) as f32) / FINE;
    ((bits >> 20) as usize % MOST, Notch { hz, gr_db, limit: word < 0.0 })
}

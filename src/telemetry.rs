//! ノッチの状態をGUIへ送る形。1つの数に1ノッチを詰め、番号順に繰り返し送る
//!
//! 整数のまま `f32` に入る24ビットを使う：番号4、周波数12（20 Hz〜20 kHzの対数）、抑制中か1、GR 7（0.25 dB刻み）。
//! 負の数は、GR上限に達していることを表す。GRの欄が127なら、ノッチではなく、全体の状態

use crate::detect::MOST;

/// 検出器のGRがこれ以下なら、抑制中とみなす（dB）
pub const ACTIVE: f32 = -3.0;
/// 一巡で送る数。ノッチ全部と、全体の状態
pub const WORDS: usize = MOST + 1;

/// GUIで見せるノッチ1つ
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Notch {
    pub hz: f32,
    /// Strengthを掛けたあとの値
    pub gr_db: f32,
    /// 抑制中か。Strengthが低くてGRが浅くても、検出していれば立つ
    pub active: bool,
    pub limit: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Word {
    /// 番号とノッチ
    Notch(usize, Notch),
    /// 空きノッチがなく、止められないハウリングがあるか（`full`）と、Mute中か
    State { full: bool, muted: bool },
}

const STEPS: f32 = 4095.0;
const FINE: f32 = 4.0;
const NEWS: u32 = 127;

impl Word {
    pub fn pack(self) -> f32 {
        let (slot, notch) = match self {
            Word::State { full, muted } => return (u32::from(muted) << 9 | u32::from(full) << 8 | NEWS) as f32,
            Word::Notch(slot, notch) => (slot, notch),
        };
        let place = ((notch.hz.max(20.0) / 20.0).log10() / 3.0 * STEPS).round().clamp(0.0, STEPS) as u32;
        let deep = (-notch.gr_db * FINE).round().clamp(0.0, (NEWS - 1) as f32) as u32;
        let word = ((slot % MOST) as u32) << 20 | place << 8 | u32::from(notch.active) << 7 | deep;
        if notch.limit { -(word as f32) } else { word as f32 }
    }

    pub fn unpack(word: f32) -> Self {
        let bits = word.abs() as u32;
        let (place, deep) = (bits >> 8 & 0xfff, bits & 0x7f);
        if deep == NEWS {
            return Word::State { full: place & 1 != 0, muted: place & 2 != 0 };
        }
        let hz = 20.0 * 1000.0_f32.powf(place as f32 / STEPS);
        Word::Notch((bits >> 20) as usize % MOST, Notch { hz, gr_db: -(deep as f32) / FINE, active: bits & 0x80 != 0, limit: word < 0.0 })
    }
}

//! ノッチの状態をGUIへ送る形。1つの数に1ノッチを詰め、番号順に繰り返し送る
//!
//! 整数のまま `f32` に入る24ビットを使う：番号4、周波数12（20 Hz〜20 kHzの対数）、抑制中か1、GR 7（0.25 dB刻み）。
//! 負の数は、GR上限に達していることを表す。自動ノッチのGRは120（−30 dB）までなので、その上の数でほかの知らせを区別する：
//! 123は空きの固定ノッチ、124〜126は−6、−9、−12 dBの固定ノッチ、127は周波数の欄で見分ける知らせ（空きノッチの有無、ハウリング取りの段階）

use crate::detect::MOST;
use crate::rehearse::{FIRST_DB, FIXED, Fixed, MORE_DB, Stage};

/// 検出器のGRがこれ以下なら、抑制中とみなす（dB）
pub const ACTIVE: f32 = -3.0;
/// 一巡で送る数。自動ノッチ、固定ノッチ、空きノッチの知らせ、ハウリング取りの段階
pub const WORDS: usize = MOST + FIXED + 2;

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
    /// 空きノッチがなく、止められないハウリングがあるか
    Full(bool),
    /// 番号と固定ノッチ
    Fixed(usize, Fixed),
    Stage(Stage),
}

const STEPS: f32 = 4095.0;
const FINE: f32 = 4.0;
/// 自動ノッチのGRの上限
const DEEP: f32 = 120.0;
const FREE: u32 = 123;
const NEWS: u32 = 127;

fn place_of(hz: f32) -> u32 {
    ((hz.max(20.0) / 20.0).log10() / 3.0 * STEPS).round().clamp(0.0, STEPS) as u32
}
fn hz_of(place: u32) -> f32 {
    20.0 * 1000.0_f32.powf(place as f32 / STEPS)
}

impl Word {
    pub fn pack(self) -> f32 {
        let (slot, notch) = match self {
            Word::Full(full) => return (u32::from(full) << 8 | NEWS) as f32,
            Word::Stage(stage) => return ((2 + stage as u32) << 8 | NEWS) as f32,
            Word::Fixed(slot, fixed) => {
                let depth = if fixed.gr_db < 0.0 { 1 + ((fixed.gr_db - FIRST_DB) / MORE_DB).round().clamp(0.0, 2.0) as u32 } else { 0 };
                return (((slot % FIXED) as u32) << 20 | place_of(fixed.hz) << 8 | (FREE + depth)) as f32;
            }
            Word::Notch(slot, notch) => (slot, notch),
        };
        let place = place_of(notch.hz);
        let deep = (-notch.gr_db * FINE).round().clamp(0.0, DEEP) as u32;
        let word = ((slot % MOST) as u32) << 20 | place << 8 | u32::from(notch.active) << 7 | deep;
        if notch.limit { -(word as f32) } else { word as f32 }
    }

    pub fn unpack(word: f32) -> Self {
        let bits = word.abs() as u32;
        let (place, deep) = (bits >> 8 & 0xfff, bits & 0x7f);
        let (slot, hz) = ((bits >> 20) as usize, hz_of(place));
        match deep {
            NEWS => return match place {
                0 | 1 => Word::Full(place == 1),
                3 => Word::Stage(Stage::Running),
                4 => Word::Stage(Stage::Done),
                _ => Word::Stage(Stage::Idle),
            },
            FREE => return Word::Fixed(slot % FIXED, Fixed::default()),
            deep if deep > FREE => return Word::Fixed(slot % FIXED, Fixed { hz, gr_db: FIRST_DB + MORE_DB * (deep - FREE - 1) as f32 }),
            _ => {}
        }
        Word::Notch(slot % MOST, Notch { hz, gr_db: -(deep as f32) / FINE, active: bits & 0x80 != 0, limit: word < 0.0 })
    }
}

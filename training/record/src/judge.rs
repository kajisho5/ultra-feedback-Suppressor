//! 製品の `Judge` の代わり。判定の入力を書き出し、答えはでたらめに返す。深いカットと浅いカットの両方の反応を集めるため
#[path = "../../../src/judge.rs"]
mod product;
pub use product::{FACTS, Past, Patch, SPAN};
use crate::detect::{HOWL, OUTSIDE};
use std::cell::RefCell;

thread_local! {
    pub static SEEN: RefCell<Vec<(Patch, [f32; FACTS])>> = const { RefCell::new(Vec::new()) };
    pub static DICE: RefCell<crate::Dice> = const { RefCell::new(crate::Dice(1)) };
}

/// 判定1回ごとに、深くカットする確率
const DEEP: f32 = 0.12;

pub struct Judge;

impl Judge {
    pub fn new() -> Self {
        Judge
    }

    pub fn score(&self, patch: &Patch, facts: &[f32; FACTS]) -> f32 {
        SEEN.with_borrow_mut(|seen| seen.push((*patch, *facts)));
        // 2つの境目の間は「ハウリングとも外の音とも決めない」
        if DICE.with_borrow_mut(|dice| dice.roll()) < DEEP { HOWL + 1.0 } else { 0.5 * (HOWL + OUTSIDE) }
    }
}

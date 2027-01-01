//! ハウリング取り：リハで鳴った周波数に、浅いノッチを固定する（docs/DESIGN.md 4.11）

use crate::detect::{MOST, Notch};
use crate::layout::gap_after;

/// 固定ノッチの数
pub const FIXED: usize = 8;
/// 保存する数の並び。周波数とGRを8組
pub const KEPT: usize = FIXED * 2;
pub type Kept = [f32; KEPT];

/// 初めの深さ、もう一度鳴ったときに足す深さ、いちばん深いとき（dB）
pub const FIRST_DB: f32 = -6.0;
pub const MORE_DB: f32 = -3.0;
pub const DEEPEST_DB: f32 = -12.0;
/// 止め忘れても、この時間で終わる（秒）
const LONGEST: f32 = 180.0;
/// 終わったあと、chフェーダーを下げる指示を出す時間（秒）
const NOTICE: f32 = 10.0;

/// 固定ノッチ1つ。`gr_db` が0なら空き
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fixed {
    pub hz: f32,
    pub gr_db: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Idle,
    Running,
    /// 終わった直後。chフェーダーを下げてもらう
    Done,
}

#[derive(Default)]
pub struct Rehearsal {
    pub fixed: [Fixed; FIXED],
    stage: Stage,
    time: f32, // 今の段階に入ってからの時間（秒）
    rang: [bool; MOST],
    heard: bool, // 今回、1回でも鳴ったか
}

impl Rehearsal {
    pub fn stage(&self) -> Stage {
        self.stage
    }

    pub fn running(&self) -> bool {
        self.stage == Stage::Running
    }

    pub fn used(&self) -> impl Iterator<Item = &Fixed> {
        self.fixed.iter().filter(|fixed| fixed.gr_db < 0.0)
    }

    fn go(&mut self, stage: Stage) {
        (self.stage, self.time) = (stage, 0.0);
    }

    /// 始める、または終える。始めるときに残っている自動ノッチは、新しく鳴ったものとみなさない
    pub fn toggle(&mut self, notches: &[Notch; MOST]) {
        if self.running() {
            self.end();
        } else {
            (self.rang, self.heard) = (notches.map(|notch| notch.rings()), false);
            self.go(Stage::Running);
        }
    }

    fn end(&mut self) {
        self.go(if self.heard { Stage::Done } else { Stage::Idle });
    }

    /// 途中でも終える。入った固定ノッチは残す
    pub fn stop(&mut self) {
        self.go(Stage::Idle);
    }

    /// 固定ノッチを全部消す。ハウリング取りの間は何もしない
    pub fn erase(&mut self) {
        if !self.running() {
            self.fixed = Default::default();
            self.stop();
        }
    }

    /// 1ホップ進める。Mute中はループが切れていて鳴らないので、待つ
    pub fn hop(&mut self, notches: &[Notch; MOST], muted: bool, seconds: f32) {
        if !(self.running() && muted) {
            self.time += seconds;
        }
        match self.stage {
            Stage::Done if self.time >= NOTICE => self.stop(),
            Stage::Running => {
                for (notch, slot) in notches.iter().zip(0..) {
                    let rings = notch.rings();
                    let rang = std::mem::replace(&mut self.rang[slot], rings);
                    if rings && !rang {
                        self.heard = true;
                        if !self.catch(notch.hz) {
                            self.end();
                            return;
                        }
                    }
                }
                if self.time >= LONGEST {
                    self.end();
                }
            }
            _ => {}
        }
    }

    /// 鳴った周波数に固定ノッチを入れるか、深くする。これ以上入れられなければ `false`
    fn catch(&mut self, hz: f32) -> bool {
        // 低域のノッチは狭いので、効いている幅の中だけを同じ周波数とみなす
        let near = (hz * 0.03).max(25.0_f32.min(gap_after(f64::from(hz)) as f32));
        let apart = |fixed: &Fixed| (fixed.hz - hz).abs();
        let close = self.fixed.iter_mut().filter(|fixed| fixed.gr_db < 0.0 && apart(fixed) < near);
        if let Some(fixed) = close.min_by(|a, b| apart(a).total_cmp(&apart(b))) {
            let room = fixed.gr_db > DEEPEST_DB;
            fixed.gr_db = (fixed.gr_db + MORE_DB).max(DEEPEST_DB);
            return room;
        }
        let Some(free) = self.fixed.iter_mut().find(|fixed| fixed.gr_db == 0.0) else { return false };
        *free = Fixed { hz, gr_db: FIRST_DB };
        true
    }

    pub fn kept(&self) -> Kept {
        std::array::from_fn(|i| {
            let fixed = self.fixed[i / 2];
            if i % 2 == 0 { fixed.hz } else { fixed.gr_db }
        })
    }

    /// 保存された固定ノッチに入れ替える。ハウリング取りの途中なら終える
    pub fn load(&mut self, kept: &Kept) {
        self.stop();
        for (fixed, [hz, gr_db]) in self.fixed.iter_mut().zip(kept.as_chunks::<2>().0) {
            let sound = (20.0..=20000.0).contains(hz) && *gr_db < 0.0;
            *fixed = if sound { Fixed { hz: *hz, gr_db: gr_db.clamp(DEEPEST_DB, FIRST_DB) } } else { Fixed::default() };
        }
    }
}

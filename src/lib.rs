//! ハウリングを検出し、その周波数だけを自動でカットする。設計は docs/DESIGN.md

#![forbid(unsafe_code)]

mod bank;
mod detect;
mod engine;
mod fft;
mod layout;
mod parts;
mod rehearse;
mod shape;
mod solve;
mod telemetry;
#[cfg(test)]
mod tests;

use detect::MOST;
use engine::Engine;
use rehearse::{FIXED, Kept};
use volund::prelude::*;

volund::params!(); // volund.toml から作られる

/// Muteのランプの長さ（秒）
const RAMP: f32 = 0.003;

#[derive(Default)]
struct Suppressor {
    engine: Option<Engine>,
    open: f32, // Muteのゲイン。`goal` へ動く
    goal: f32,
    slot: usize,
    kept: Kept, // 保存したはずの固定ノッチ。違う数が届いたら、プロジェクトが開かれている
}

impl Effect for Suppressor {
    type Params = Params;

    fn prepare(&mut self, p: &Params, s: &Setup) {
        let mut engine = Engine::new(s.rate);
        self.kept = *p.fixed.now();
        engine.rehearsal.load(&self.kept);
        self.engine = Some(engine);
    }

    fn reset(&mut self) {
        self.slot = 0;
        self.open = self.goal;
        if let Some(engine) = &mut self.engine {
            engine.clear();
        }
    }

    fn control(&mut self, p: &Params, cx: &Context) {
        if cx.pressed(&p.mute_button) {
            cx.write(&p.mute, if p.mute == Mute::On { Mute::Off } else { Mute::On });
        }
        self.goal = if p.mute == Mute::On { 0.0 } else { 1.0 };
        let Some(engine) = &mut self.engine else { return };
        if p.fixed.changed() && *p.fixed.now() != self.kept {
            engine.rehearsal.load(p.fixed.now());
        }
        if cx.pressed(&p.rehearse) {
            engine.rehearse();
        }
        if cx.pressed(&p.erase) {
            engine.rehearsal.erase();
        }
        self.kept = engine.rehearsal.kept();
        if self.kept != *p.fixed.now() {
            cx.keep(&p.fixed, &self.kept);
        }
        let word = match self.slot {
            slot if slot < MOST + FIXED => match engine.notches().get(slot) {
                Some(notch) => telemetry::Word::Notch(slot, telemetry::Notch {
                    hz: notch.hz,
                    gr_db: shape::strength(notch.gr_db, p.strength.now()),
                    active: notch.gr_db <= telemetry::ACTIVE,
                    limit: notch.limit,
                }),
                None => telemetry::Word::Fixed(slot - MOST, engine.rehearsal.fixed[slot - MOST]),
            },
            slot if slot == MOST + FIXED => telemetry::Word::Full(engine.full()),
            _ => telemetry::Word::Stage(engine.rehearsal.stage()),
        };
        cx.show(&p.notches, word.pack());
        self.slot = (self.slot + 1) % telemetry::WORDS;
    }

    fn process(&mut self, p: &Params, b: &mut Block) {
        for channel in 0..b.channels() {
            let (input, output) = b.io(channel);
            output.copy_from_slice(input);
        }
        let Some(engine) = &mut self.engine else { return };
        let (rate, frames, muted) = (b.rate(), b.frames(), self.goal == 0.0);
        if let Some((_, [left, right])) = b.stereo() {
            engine.process(&mut [left, right], p.strength.now(), muted);
        } else {
            engine.process(&mut [b.output(0)], p.strength.now(), muted);
        }
        if self.open == 1.0 && self.goal == 1.0 {
            return;
        }
        let (from, step) = (self.open, (self.goal - 0.5) * 2.0 / (RAMP * rate));
        for channel in 0..b.channels() {
            let mut open = from;
            for x in b.output(channel) {
                open = (open + step).clamp(0.0, 1.0);
                *x *= open;
            }
        }
        self.open = (from + step * frames as f32).clamp(0.0, 1.0);
    }

    fn tail(&self, _: &Params) -> f64 {
        0.5
    }
    /// ハウリングが続く限り、始めに見つけたノッチが残るので、上限がない
    fn memory(&self, _: &Params) -> f64 {
        f64::INFINITY
    }
}

volund::plugin!(Suppressor);

//! 設計書6章の合格条件のうち、数で確かめられるもの

use crate::bank::{Bank, CELL, bell_db};
use crate::detect::{Event, Phase, next};
use crate::engine::Engine;
use crate::fft::Fft;
use crate::layout::Layout;
use crate::rehearse::{Fixed, Kept, Rehearsal, Stage};
use crate::shape::{FLOOR_DB, strength};
use crate::solve::Solver;
use crate::telemetry::{Notch, Word};
use std::f32::consts::TAU;

const RATES: [f64; 7] = [22050.0, 32000.0, 44100.0, 48000.0, 88200.0, 96000.0, 192000.0];

/// 0〜1の乱数。毎回同じ並び
struct Dice(u64);
impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}

fn response(layout: &Layout, y: &[f32], hz: f32, rate: f64) -> f32 {
    (0..layout.len()).map(|i| bell_db(layout.hz[i], layout.q[i], y[i], hz, rate as f32)).sum()
}

#[test]
fn layout_matches_the_design() {
    let counts = RATES.map(|rate| Layout::new(rate).len());
    assert_eq!(counts, [112, 128, 136, 139, 139, 139, 139]);
    for rate in RATES {
        let layout = Layout::new(rate);
        assert!(layout.hz.windows(2).all(|w| w[0] < w[1]));
        assert!(layout.hz.iter().all(|hz| f64::from(*hz) < 0.495 * rate));
    }
}

/// どんなGRを求められても、どの周波数も持ち上げない
#[test]
fn never_boosts() {
    let mut dice = Dice(20270101);
    for rate in RATES {
        let layout = Layout::new(rate);
        let mut solver = Solver::new(&layout, rate);
        for _ in 0..200 {
            let goal: Vec<f32> = (0..layout.len()).map(|_| if dice.roll() < 0.1 { -30.0 * dice.roll() } else { 0.0 }).collect();
            solver.solve(&goal);
            assert!(solver.y.iter().all(|y| (-36.0..=0.0).contains(y)));
            for i in 0..60 {
                let hz = 20.0 * (rate as f32 * 0.49 / 20.0).powf(i as f32 / 59.0);
                let db = response(&layout, &solver.y, hz, rate);
                assert!(db <= 0.01, "{rate} Hzで、{hz} Hzが{db} dB");
            }
        }
    }
}

/// EQバンクの音が、1本ずつf64で計算した音と合う
#[test]
fn bank_matches_a_plain_filter() {
    let rate = 48000.0;
    let layout = Layout::new(rate);
    let mut dice = Dice(7);
    let y: Vec<f32> = (0..layout.len()).map(|_| if dice.roll() < 0.4 { -12.0 * dice.roll() } else { 0.0 }).collect();
    let dry: Vec<f32> = (0..CELL * 400).map(|_| dice.roll() - 0.5).collect();
    let mut wet = dry.clone();
    let mut bank = Bank::new(&layout, rate);
    for (i, cell) in wet.chunks_mut(CELL).enumerate() {
        if i == 0 {
            bank.aim(y.iter().copied());
            // 動いている途中は比べない
            bank.process(&mut [&mut [0.0; CELL]]);
        }
        bank.aim(y.iter().copied());
        // 細切れに渡しても同じ
        let (a, b) = cell.split_at_mut(1 + i % 31);
        bank.process(&mut [a]);
        bank.process(&mut [b]);
    }
    let mut plain: Vec<f64> = dry.iter().map(|x| f64::from(*x)).collect();
    for i in 0..layout.len() {
        let gain = 10.0_f64.powf(f64::from(y[i]) / 20.0);
        let g = (std::f64::consts::PI * f64::from(layout.hz[i]) / rate).tan();
        let k = 1.0 / (gain.sqrt() * f64::from(layout.q[i]));
        let a1 = 1.0 / (1.0 + g * (g + k));
        let (mut s1, mut s2) = (0.0, 0.0);
        for x in &mut plain {
            let v3 = *x - s2;
            let v1 = a1 * s1 + g * a1 * v3;
            let v2 = s2 + g * a1 * s1 + g * g * a1 * v3;
            (s1, s2) = (2.0 * v1 - s1, 2.0 * v2 - s2);
            *x += (gain - 1.0) * k * v1;
        }
    }
    let worst = wet.iter().zip(&plain).map(|(a, b)| (f64::from(*a) - b).abs()).fold(0.0, f64::max);
    assert!(worst < 1.0e-5, "差が{:.1} dBFS", 20.0 * worst.log10());
}

#[test]
fn strength_goes_from_nothing_to_the_full_cut() {
    for gr in [-1.0, -6.0, -15.0, -30.0] {
        assert!(strength(gr, 0.0).abs() < 1.0e-4);
        let mut last = 0.0;
        for x in 0..=100 {
            let db = strength(gr, x as f32);
            assert!((FLOOR_DB..=0.0).contains(&db) && db <= last + 0.02, "GR {gr}、Strength {x} %で{db} dB");
            last = db;
        }
        assert!(last <= gr);
    }
    assert_eq!(strength(0.0, 50.0), 0.0);
}

#[test]
fn every_state_and_event() {
    use Event::*;
    use Phase::*;
    for (from, row) in [(Idle, [Attack, Idle, Idle, Idle]), (Attack, [Attack, Hold, Hold, Attack]), (Hold, [Attack, Hold, Release, Idle]), (Release, [Attack, Release, Release, Idle])] {
        assert_eq!([Howling, Calm, Waited, Empty].map(|event| next(from, event)), row, "{from:?}");
    }
}

#[test]
fn telemetry_survives_the_trip() {
    for slot in 0..16 {
        for (hz, gr_db, active, limit) in [(20.0, 0.0, false, false), (2513.0, -21.25, true, false), (440.0, 0.0, true, true), (19990.0, -30.0, true, true)] {
            let Word::Notch(back, notch) = Word::unpack(Word::Notch(slot, Notch { hz, gr_db, active, limit }).pack()) else { panic!("ノッチのはず") };
            assert_eq!((back, notch.gr_db, notch.active, notch.limit), (slot, gr_db, active, limit));
            assert!((notch.hz / hz - 1.0).abs() < 0.001);
        }
    }
    for full in [false, true] {
        assert_eq!(Word::unpack(Word::Full(full).pack()), Word::Full(full));
    }
}

// ---- 画面

/// ノッチ `count` 個の状態を一巡ぶん送り、表示を返す
fn status(piece: &mut dyn volund::draw::Piece, rate: f32, count: usize, gr_db: f32, limit: bool, full: bool) -> String {
    let words: Vec<f32> = (0..17).map(|slot| {
        let on = slot < count;
        let notch = Notch { hz: 500.0 + 300.0 * slot as f32, gr_db: if on { gr_db } else { 0.0 }, active: on, limit: on && limit };
        if slot < 16 { Word::Notch(slot, notch).pack() } else { Word::Full(full).pack() }
    }).collect();
    piece.hear(&volund::draw::Sound { left: &words, right: &words, rate: rate / CELL as f32 });
    piece.step(0.016);
    piece.says()
}

#[test]
fn status_tells_when_to_lower_the_fader() {
    let mut piece = crate::parts::curve(&[]);
    let mut say = |count, gr_db, limit, full| status(&mut *piece, 48000.0, count, gr_db, limit, full);
    assert_eq!(say(0, 0.0, false, false), "ハウリング未検出");
    assert_eq!(say(2, -12.0, false, false), "2 か所を抑制中");
    // Strengthが低く、GRが浅くても、検出とGR上限は伝える
    assert_eq!(say(1, -0.5, false, false), "1 か所を抑制中");
    assert!(say(1, -0.5, true, false).contains("GR上限"));
    assert!(say(15, -12.0, false, true).contains("すべて使用中"));
    assert!(say(16, -12.0, false, false).contains("すべて使用中"));
}

/// Bypassの間はNaNが届く。前のノッチを表示し続けない
#[test]
fn display_clears_while_bypassed() {
    let mut piece = crate::parts::curve(&[]);
    assert!(status(&mut *piece, 48000.0, 1, -30.0, true, false).contains("GR上限"));
    for _ in 0..30 {
        let words = [f32::NAN; 24];
        piece.hear(&volund::draw::Sound { left: &words, right: &words, rate: 1500.0 });
        piece.step(0.016);
    }
    assert_eq!(piece.says(), "ハウリング未検出");
}

// ---- 検出器

/// 架空の話し声：倍音の束に、音節ごとの抑揚と音の高さの揺れを付けたもの
fn voice(seconds: f32, seed: u64) -> Vec<f32> {
    let mut dice = Dice(seed * 977 + 13);
    let base = 100.0 + 110.0 * dice.roll();
    let (mut phase, mut until, mut start, mut long, mut bend) = (0.0, 0.0, 0.0, 0.2, 0.0);
    (0..(seconds * 48000.0) as usize).map(|i| {
        let t = i as f32 / 48000.0;
        if t >= until {
            long = 0.12 + 0.2 * dice.roll();
            (start, until, bend) = (t, t + long + 0.25 * dice.roll().powi(3), 0.3 * (dice.roll() - 0.5));
        }
        let part = ((t - start) / long).min(1.0);
        let hz = base * (1.0 + bend * part + 0.03 * (TAU * 4.7 * t).sin());
        phase = (phase + hz / 48000.0).fract();
        let loud = (std::f32::consts::PI * part).sin().max(0.0);
        let tone: f32 = (1..24).map(|k| (TAU * phase * k as f32).sin() / (k as f32).powf(1.2)).sum();
        0.05 * loud * (tone + 0.25 * (dice.roll() - 0.5))
    }).collect()
}

fn deepest(engine: &Engine) -> f32 {
    engine.notches().iter().map(|notch| notch.gr_db).fold(0.0, f32::min)
}

/// 話し声に重ねたハウリングが、始まってから中央値150 ms以内にGR −10 dBへ届く。周波数も合う
#[test]
fn catches_a_howl_quickly() {
    let mut times: Vec<f32> = (0..12).map(|i| {
        let hz = 300.0 * 1.35_f32.powi(i);
        let (mut engine, voice) = (Engine::new(48000.0), voice(2.5, i as u64));
        let begin = 48000;
        for (at, cell) in voice.chunks(64).enumerate() {
            let mut cell: Vec<f32> = cell.iter().enumerate().map(|(k, x)| {
                let n = (at * 64 + k) as f32;
                // 毎秒200 dBで育ち、−12 dBFSで頭打ちになる
                let howl = if n > begin as f32 { (200.0 * (n - begin as f32) / 48000.0 - 50.0).min(-12.0) } else { -200.0 };
                x + 10.0_f32.powf(howl / 20.0) * (TAU * hz * n / 48000.0).sin()
            }).collect();
            engine.process(&mut [&mut cell], 100.0, false);
            if deepest(&engine) <= -10.0 {
                let notch = engine.notches().iter().min_by(|a, b| a.gr_db.total_cmp(&b.gr_db)).unwrap();
                assert!((notch.hz / hz - 1.0).abs() < 0.02, "{hz} Hzのはずが{} Hz", notch.hz);
                return (at * 64) as f32 / 48000.0 - 1.0;
            }
        }
        f32::INFINITY
    }).collect();
    times.sort_by(f32::total_cmp);
    println!("検出時間（秒）: {times:?}");
    assert!(times.iter().all(|t| *t > 0.0) && times[times.len() / 2] <= 0.150, "{times:?}");
}

#[test]
fn leaves_speech_alone() {
    for seed in 0..6 {
        let mut engine = Engine::new(48000.0);
        let dry = voice(10.0, seed);
        let mut wet = dry.clone();
        wet.chunks_mut(64).for_each(|cell| engine.process(&mut [cell], 100.0, false));
        assert!(dry == wet, "話し声{seed}の音が変わった");
    }
}

/// 電源ハムは、倍音があってもカットしない
#[test]
fn leaves_mains_hum_alone() {
    let series = |base: f64, parts: &[(f64, f64)]| parts.iter().map(|(n, loud)| (base * n, *loud)).collect::<Vec<_>>();
    let mut hums = Vec::new();
    for base in [50.0, 60.0] {
        for n in [1.0, 2.0, 3.0, 4.0, 6.0] {
            hums.push(series(base, &[(n, 0.05)]));
        }
        hums.push(series(base, &[(1.0, 0.05), (2.0, 0.03), (3.0, 0.02), (4.0, 0.012), (5.0, 0.01), (6.0, 0.006)]));
        hums.push(series(base, &[(2.0, 0.04), (4.0, 0.02), (6.0, 0.01), (8.0, 0.006)]));
    }
    for rate in [44100.0, 48000.0, 96000.0] {
        for hum in &hums {
            let (mut engine, mut dice) = (Engine::new(rate), Dice(3));
            for i in 0..3000 {
                let mut cell: Vec<f32> = (0..64).map(|k| {
                    let t = f64::from(i * 64 + k) / rate;
                    let tone: f64 = hum.iter().map(|(hz, loud)| loud * (std::f64::consts::TAU * hz * t).sin()).sum();
                    tone as f32 + 0.0005 * (dice.roll() - 0.5)
                }).collect();
                engine.process(&mut [&mut cell], 100.0, false);
                assert_eq!(deepest(&engine), 0.0, "{rate} Hzで、ハム {hum:?} をカットした");
            }
        }
    }
}

/// ハムの倍音と同じ周波数でも、育っていくハウリングは捕まえる
#[test]
fn catches_a_howl_on_a_hum_frequency() {
    for hz in [120.0, 150.0, 300.0] {
        let mut engine = Engine::new(48000.0);
        for i in 0..1500 {
            let mut cell: Vec<f32> = (0..64).map(|k| {
                let n = (i * 64 + k) as f32;
                10.0_f32.powf((60.0 * n / 48000.0 - 70.0).min(-12.0) / 20.0) * (TAU * hz * (n % 48000.0) / 48000.0).sin()
            }).collect();
            engine.process(&mut [&mut cell], 100.0, false);
        }
        assert_eq!(deepest(&engine), FLOOR_DB, "{hz} Hz");
    }
}

/// Mute中はループが切れてハウリングが見えないが、解除した瞬間に鳴り直さないよう、ノッチを保つ
#[test]
fn keeps_notches_while_muted() {
    let mut engine = Engine::new(48000.0);
    let mut run = |cells: usize, loud: f32, muted: bool| {
        for i in 0..cells {
            let mut cell: Vec<f32> = (0..64).map(|k| loud * (TAU * 2500.0 * ((i * 64 + k) % 48000) as f32 / 48000.0).sin()).collect();
            engine.process(&mut [&mut cell], 100.0, muted);
        }
        deepest(&engine)
    };
    assert_eq!(run(750, 0.2, false), FLOOR_DB);
    assert_eq!(run(7500, 0.0, true), FLOOR_DB);
    assert_eq!(run(4500, 0.0, false), 0.0);
    // Mute中の持続音は、ループが切れているのでハウリングではない
    assert_eq!(run(1500, 0.2, true), 0.0);
}

/// 17か所目のハウリングが来て、空きノッチがなければ知らせる
#[test]
fn tells_when_no_notch_is_free() {
    let mut engine = Engine::new(48000.0);
    let mut run = |count: i32| {
        for i in 0..1500 {
            let mut cell: Vec<f32> = (0..64).map(|k| {
                let t = f64::from(i * 64 + k) / 48000.0;
                (0..count).map(|n| 0.03 * (std::f64::consts::TAU * (700.0 + 1000.0 * f64::from(n)) * t).sin()).sum::<f64>() as f32
            }).collect();
            engine.process(&mut [&mut cell], 100.0, false);
        }
        engine.full()
    };
    assert!(!run(12));
    assert!(run(18));
}

/// ハウリングが止まれば、ホールドとリリースを経て0 dBへ戻る
#[test]
fn lets_go_after_the_howl() {
    let mut engine = Engine::new(48000.0);
    let mut run = |from: f32, to: f32, loud: f32| {
        for i in (from * 750.0) as usize..(to * 750.0) as usize {
            let mut cell: Vec<f32> = (0..64).map(|k| loud * (TAU * 2500.0 * ((i * 64 + k) % 48000) as f32 / 48000.0).sin()).collect();
            engine.process(&mut [&mut cell], 100.0, false);
        }
        (deepest(&engine), engine.notches().iter().any(|notch| notch.limit))
    };
    assert_eq!(run(0.0, 1.0, 0.2), (FLOOR_DB, true));
    assert_eq!(run(1.0, 2.5, 0.0), (FLOOR_DB, false));
    assert_eq!(run(2.5, 7.0, 0.0).0, 0.0);
}

/// マイクとスピーカーの特性を表すFIRの長さ
const FIR: usize = 129;

/// 架空の部屋：直接音のあとに、減衰するまばらな反射が続く
struct Room {
    taps: Vec<(usize, f32)>,
    gear: Vec<f32>,
}

/// 特性は、120 Hz以下と9 kHz以上が落ち、3か所に4〜9 dBの山がある。ループの最大ゲインを1にそろえる
fn room(seed: u64) -> Room {
    let mut dice = Dice(seed * 7919 + 12345);
    let first = 300 + (dice.roll() * 1200.0) as usize;
    let decay = 0.25 + 0.7 * dice.roll();
    let (mut taps, mut at) = (vec![(first, 1.0)], first as f32);
    loop {
        at += 10.0 + 50.0 * dice.roll();
        let t = (at - first as f32) / 48000.0;
        if t > 0.2 {
            break;
        }
        taps.push((at as usize, 0.55 * (dice.roll() * 2.0 - 1.0) * 10.0_f32.powf(-3.0 * t / decay)));
    }
    let bumps = [0; 3].map(|_| (300.0 * 17.0_f32.powf(dice.roll()), 1.5 + 3.5 * dice.roll(), 4.0 + 5.0 * dice.roll()));
    let size = 16384;
    let gain = |k: usize| {
        let hz = (k as f32 * 48000.0 / size as f32).max(1.0);
        let (low, high) = ((hz / 120.0).powi(2), (hz / 9000.0).powi(2));
        let db: f32 = bumps.iter().map(|(mid, q, db)| bell_db(*mid, *q, *db, hz.min(23900.0), 48000.0)).sum();
        low / (1.0 + low) / (1.0 + high) * 10.0_f32.powf(db / 20.0)
    };
    let fft = Fft::new(size);
    let (mut re, mut im) = (vec![0.0; size], vec![0.0; size]);
    taps.iter().for_each(|(at, gain)| re[*at] += gain);
    fft.forward(&mut re, &mut im);
    let most = (0..size / 2).map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt() * gain(k)).fold(0.0, f32::max);
    taps.iter_mut().for_each(|tap| tap.1 /= most);
    let (mut re, mut im) = ((0..size).map(|k| gain(k.min(size - k))).collect::<Vec<_>>(), vec![0.0; size]);
    fft.forward(&mut re, &mut im);
    let gear = (0..FIR).map(|i| re[(i + size - FIR / 2) % size] / size as f32 * (0.5 + 0.5 * (TAU * (i as f32 / (FIR - 1) as f32 - 0.5)).cos())).collect();
    Room { taps, gear }
}

/// マイクとスピーカーのループを閉じて鳴らし、64サンプルごとにエンジンと平均レベルを渡す
fn play(room: &Room, voice: &[f32], gain_db: f32, engine: &mut Engine, on: bool, mut look: impl FnMut(usize, &Engine, f32)) {
    let gain = 10.0_f32.powf(gain_db / 20.0);
    let (mut speaker, mut air, mut loud) = (vec![0.0; 16384], vec![0.0; 16384], 0.0);
    for (at, cell) in voice.as_chunks::<64>().0.iter().enumerate() {
        let mut cell: Vec<f32> = cell.iter().enumerate().map(|(k, x)| x + gain * room.taps.iter().map(|(late, h)| h * air[(at * 64 + k + 16384 - late) % 16384]).sum::<f32>()).collect();
        if on {
            engine.process(&mut [&mut cell], 100.0, false);
        }
        for (k, x) in cell.iter().enumerate() {
            let x = x.tanh();
            let now = (at * 64 + k) % 16384;
            speaker[now] = x;
            air[now] = room.gear.iter().enumerate().map(|(i, h)| h * speaker[(now + 16384 - i) % 16384]).sum();
            loud += (x * x - loud) * 0.0005;
        }
        look(at, engine, loud);
    }
}

/// 後半でハウリングしていた時間の割合
fn howling(room: &Room, voice: &[f32], gain_db: f32, on: bool) -> f32 {
    let (mut bad, mut all) = (0, 0);
    play(room, voice, gain_db, &mut Engine::new(48000.0), on, |at, _, loud| {
        if at * 128 > voice.len() {
            all += 1;
            bad += u32::from(loud > 0.04);
        }
    });
    bad as f32 / all as f32
}

/// 鳴った回数。自動ノッチが新しく−3 dBより深くなったら1回とする
fn rings(room: &Room, voice: &[f32], gain_db: f32, kept: &Kept) -> usize {
    let mut engine = Engine::new(48000.0);
    engine.rehearsal.load(kept);
    let (mut count, mut was) = (0, [false; 16]);
    play(room, voice, gain_db, &mut engine, true, |_, engine, _| {
        let now = engine.notches().map(|notch| notch.gr_db <= -3.0);
        count += now.iter().zip(was).filter(|(now, was)| **now && !was).count();
        was = now;
    });
    count
}

/// ハウリングが始まるゲインより6 dB上げて、止める処理がなければ鳴り続ける部屋の、過半数で鳴り続けない
#[test]
fn gains_six_decibels_before_feedback() {
    let results: Vec<[f32; 2]> = std::thread::scope(|scope| {
        let all: Vec<_> = (0..20).map(|i| scope.spawn(move || {
            let (room, voice) = (room(i), voice(12.0, i));
            [true, false].map(|on| howling(&room, &voice, 6.0, on))
        })).collect();
        all.into_iter().map(|one| one.join().unwrap()).collect()
    });
    let howls: Vec<_> = results.iter().filter(|one| one[1] > 0.9).collect();
    let calm = howls.iter().filter(|one| one[0] < 0.02).count();
    println!("+6 dBで安定した部屋 {calm}/{}", howls.len());
    assert!(howls.len() >= 15, "鳴る部屋が少なすぎて、試験にならない");
    assert!(calm * 2 > howls.len());
}

#[test]
fn channels_share_the_same_notch() {
    let mut engine = Engine::new(48000.0);
    let mut last = [0.0; 2];
    for i in 0..750 {
        let mut left: Vec<f32> = (0..64).map(|k| 0.2 * (TAU * 1000.0 * ((i * 64 + k) % 48000) as f32 / 48000.0).sin()).collect();
        let mut right: Vec<f32> = left.iter().map(|x| x * 0.1).collect();
        engine.process(&mut [&mut left, &mut right], 100.0, false);
        last = [left, right].map(|x| x.iter().map(|x| x * x).sum::<f32>().sqrt());
    }
    assert!((last[1] / last[0] - 0.1).abs() < 0.001 && last[0] < 0.1, "{last:?}");
}

/// NaNや無限大が届いても、次のホップからは元どおりに動く
#[test]
fn recovers_from_broken_input() {
    for broken in [f32::NAN, f32::INFINITY, 1.0e30] {
        let mut engine = Engine::new(48000.0);
        let mut last = [0.0; 64];
        for i in 0..750 {
            last = std::array::from_fn(|k| 0.2 * (TAU * 1000.0 * ((i * 64 + k) % 48000) as f32 / 48000.0).sin());
            if i == 300 {
                last[5] = broken;
            }
            engine.process(&mut [&mut last], 100.0, false);
        }
        assert!(last.iter().all(|x| x.abs() < 0.1), "{broken}のあと: {last:?}");
        assert_eq!(deepest(&engine), FLOOR_DB);
    }
}

// ---- ハウリング取り

/// ほぼ無音の部屋でゲインを上げていき、鳴った周波数に固定ノッチを入れる
fn rehearse(room: &Room) -> Engine {
    let mut engine = Engine::new(48000.0);
    engine.rehearse();
    let (mut dice, mut speaker, mut air, mut gain_db) = (Dice(5), vec![0.0; 16384], vec![0.0; 16384], -4.0_f32);
    let mut at = 0;
    while engine.rehearsal.running() && gain_db < 12.0 {
        let gain = 10.0_f32.powf(gain_db / 20.0);
        let mut cell: Vec<f32> = (0..64).map(|k| 0.0006 * (dice.roll() * 2.0 - 1.0) + gain * room.taps.iter().map(|(late, h)| h * air[(at + k + 16384 - late) % 16384]).sum::<f32>()).collect();
        engine.process(&mut [&mut cell], 100.0, false);
        for (k, x) in cell.iter().enumerate() {
            let now = (at + k) % 16384;
            speaker[now] = x.tanh();
            air[now] = room.gear.iter().enumerate().map(|(i, h)| h * speaker[(now + 16384 - i) % 16384]).sum();
        }
        at += 64;
        gain_db += 1.5 * 64.0 / 48000.0;
    }
    if engine.rehearsal.running() {
        engine.rehearse();
    }
    engine
}

/// 固定ノッチがあると、ハウリングが始まる音量より4 dB上げたとき、鳴る回数が半分以下になる
#[test]
fn rings_less_after_a_rehearsal() {
    let counts: Vec<[usize; 2]> = std::thread::scope(|scope| {
        let all: Vec<_> = (0..12).map(|i| scope.spawn(move || {
            let (room, voice) = (room(i), voice(8.0, i));
            let kept = rehearse(&room).rehearsal.kept();
            [Kept::default(), kept].map(|kept| rings(&room, &voice, 4.0, &kept))
        })).collect();
        all.into_iter().map(|one| one.join().unwrap()).collect()
    });
    let [without, with] = [0, 1].map(|k| counts.iter().map(|one| one[k]).sum::<usize>());
    println!("+4 dBで鳴った回数（12室）: 固定なし {without}、あり {with}");
    assert!(without >= 12, "鳴る回数が少なすぎて、試験にならない");
    assert!(with * 2 <= without);
}

/// 固定ノッチは、Strengthに関係なく初めの音から効き、`clear()` でも消えない。どの周波数も持ち上げない
#[test]
fn fixed_notches_stay() {
    for rate in RATES {
        let mut engine = Engine::new(rate);
        let mut kept = Kept::default();
        for (i, pair) in kept.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            *pair = [200.0 * 1.6_f32.powi(i as i32), -6.0 - 3.0 * (i % 3) as f32];
        }
        engine.rehearsal.load(&kept);
        assert_eq!(engine.rehearsal.kept(), kept);
        engine.clear();
        assert_eq!(engine.rehearsal.kept(), kept);
        // 係数が落ち着いてからのインパルス応答で、各周波数のゲインを求める
        engine.process(&mut [&mut [0.0; 64]], 0.0, false);
        let mut sound = vec![0.0; 16384];
        sound[0] = 0.01;
        let size = sound.len();
        sound.chunks_mut(64).for_each(|cell| engine.process(&mut [cell], 0.0, false));
        let (mut re, mut im) = (sound, vec![0.0; size]);
        Fft::new(size).forward(&mut re, &mut im);
        let db: Vec<f32> = (1..size / 2).map(|k| 20.0 * (re[k].hypot(im[k]) / 0.01).log10()).collect();
        assert!(db.iter().all(|db| *db < 0.05), "{rate} Hzで持ち上がった");
        for [hz, gr_db] in kept.as_chunks::<2>().0 {
            let seen = db[(hz * size as f32 / rate as f32).round() as usize - 1];
            assert!((seen - gr_db).abs() < 1.5, "{rate} Hz、{hz} Hzで{gr_db} dBのはずが{seen} dB");
        }
    }
}

/// 鳴った順に入れ、同じ周波数なら深くし、入らなくなったら終わる
#[test]
fn rehearsal_steps() {
    let mut now = Rehearsal::default();
    let quiet = [crate::detect::Notch::default(); 16];
    let ring = |hz: f32| { let mut all = quiet; (all[3].hz, all[3].gr_db) = (hz, -20.0); all };
    let hit = |now: &mut Rehearsal, hz: f32| { now.hop(&ring(hz), false, 0.004); now.hop(&quiet, false, 0.004); };
    // 始める前と、始めたときに残っていたノッチは数えない
    hit(&mut now, 1000.0);
    now.toggle(&ring(500.0));
    now.hop(&ring(500.0), false, 0.004);
    now.hop(&quiet, false, 0.004);
    assert_eq!((now.stage(), now.used().count()), (Stage::Running, 0));
    // 全消去は、途中では効かない
    hit(&mut now, 1000.0);
    now.erase();
    hit(&mut now, 1020.0);
    hit(&mut now, 1000.0);
    assert_eq!(now.kept()[..4], [1000.0, -12.0, 0.0, 0.0]);
    hit(&mut now, 1000.0);
    assert_eq!((now.stage(), now.kept()[1]), (Stage::Done, -12.0));
    // 続きから足せる。8本のあとの別の周波数で終わる
    now.toggle(&quiet);
    (1..8).for_each(|i| hit(&mut now, 1000.0 + 500.0 * i as f32));
    assert_eq!((now.stage(), now.used().count()), (Stage::Running, 8));
    hit(&mut now, 9000.0);
    assert_eq!((now.stage(), now.used().count()), (Stage::Done, 8));
    // 知らせは10秒で消える
    (0..2501).for_each(|_| now.hop(&quiet, false, 0.004));
    assert_eq!(now.stage(), Stage::Idle);
    now.erase();
    assert_eq!(now.kept(), Kept::default());
    // 何も鳴らずに終えたら、何も頼まない
    now.toggle(&quiet);
    now.toggle(&quiet);
    assert_eq!(now.stage(), Stage::Idle);
    // 前の固定ノッチが残っていても、今回何も鳴らなければ頼まない
    let near = [1000.0, -12.0, 1040.0, -6.0];
    let mut kept = Kept::default();
    kept[..4].copy_from_slice(&near);
    now.load(&kept);
    now.toggle(&quiet);
    now.toggle(&quiet);
    assert_eq!(now.stage(), Stage::Idle);
    // 近い固定ノッチが2本あれば、いちばん近いほうを深くする
    now.toggle(&quiet);
    hit(&mut now, 1029.0);
    assert_eq!((now.stage(), &now.kept()[..4]), (Stage::Running, &[1000.0, -12.0, 1040.0, -9.0][..]));
    now.toggle(&quiet);
    assert_eq!(now.stage(), Stage::Done);
    now.erase();
    // 止め忘れは3分で終わる。Mute中は数えない
    now.toggle(&quiet);
    (0..200).for_each(|_| now.hop(&quiet, true, 1.0));
    assert!(now.running());
    (0..180).for_each(|_| now.hop(&quiet, false, 1.0));
    assert!(!now.running());
    // 壊れた数は読み込まない
    let mut broken = Kept::default();
    broken[..6].copy_from_slice(&[f32::NAN, -6.0, 1000.0, 6.0, 800.0, -90.0]);
    now.load(&broken);
    assert_eq!(now.used().copied().collect::<Vec<_>>(), [Fixed { hz: 800.0, gr_db: -12.0 }]);
}

/// 自動ノッチが戻りきる前に鳴り直しても、固定ノッチを深くする
#[test]
fn rehearsal_counts_a_ring_during_the_release() {
    let mut engine = Engine::new(48000.0);
    engine.rehearse();
    for (loud, seconds) in [(0.1, 0.4), (0.0, 0.5), (0.1, 0.4)] {
        let mut sound: Vec<f32> = (0..(48000.0 * seconds) as usize).map(|i| loud * (TAU * 1000.0 * i as f32 / 48000.0).sin()).collect();
        sound.chunks_mut(64).for_each(|cell| engine.process(&mut [cell], 100.0, false));
    }
    assert_eq!(engine.rehearsal.kept()[1], -9.0);
}

/// Strengthが0 %でも、ハウリング取りの間は止める
#[test]
fn rehearsal_ignores_the_strength() {
    let mut engine = Engine::new(48000.0);
    engine.rehearse();
    let mut sound: Vec<f32> = (0..24000).map(|i| 0.1 * (TAU * 1000.0 * i as f32 / 48000.0).sin()).collect();
    sound.chunks_mut(64).for_each(|cell| engine.process(&mut [cell], 0.0, false));
    let most = sound[20000..].iter().fold(0.0_f32, |most, x| most.max(x.abs()));
    assert!(most < 0.01, "出力が{most}");
}

#[test]
fn rehearsal_news_survives_the_trip() {
    for slot in 0..8 {
        for gr_db in [0.0, -6.0, -9.0, -12.0] {
            let hz = if gr_db < 0.0 { 3350.0 } else { 0.0 };
            let Word::Fixed(back, fixed) = Word::unpack(Word::Fixed(slot, Fixed { hz, gr_db }).pack()) else { panic!("固定ノッチのはず") };
            assert_eq!((back, fixed.gr_db), (slot, gr_db));
            assert!((fixed.hz - hz).abs() <= hz * 0.001);
        }
    }
    for stage in [Stage::Idle, Stage::Running, Stage::Done] {
        assert_eq!(Word::unpack(Word::Stage(stage).pack()), Word::Stage(stage));
    }
}

#[test]
fn status_guides_the_rehearsal() {
    let mut piece = crate::parts::curve(&[]);
    let mut say = |words: &[Word]| {
        let words: Vec<f32> = words.iter().map(|word| word.pack()).collect();
        piece.hear(&volund::draw::Sound { left: &words, right: &words, rate: 1500.0 });
        piece.step(0.016);
        piece.says()
    };
    assert!(say(&[Word::Stage(Stage::Running)]).contains("ゆっくり上げて"));
    let text = say(&[Word::Fixed(0, Fixed { hz: 800.0, gr_db: -6.0 }), Word::Stage(Stage::Done)]);
    assert!(text.contains("固定ノッチ1本") && text.contains("6 dB下げて"), "{text}");
    assert_eq!(say(&[Word::Stage(Stage::Idle)]), "ハウリング未検出");
}

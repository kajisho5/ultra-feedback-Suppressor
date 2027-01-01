//! 設計書6章の合格条件のうち、数で確かめられるもの

use crate::bank::{Bank, CELL, bell_db};
use crate::detect::{Event, Phase, next};
use crate::engine::Engine;
use crate::judge::{FACTS, Judge, SPAN};
use crate::fft::Fft;
use crate::language;
use crate::layout::Layout;
use crate::rehearse::{Fixed, Kept, Rehearsal, Stage};
use crate::shape::{FLOOR_DB, before_strength, spread, strength};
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
    assert_eq!(counts, [122, 138, 146, 149, 149, 149, 149]);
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

/// 言語は全部の画面に効くので、表示を見るテストは1つずつ動かす
fn speak(japanese: bool) -> std::sync::MutexGuard<'static, ()> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let turn = TURN.lock().unwrap_or_else(|broken| broken.into_inner());
    language::set(japanese);
    turn
}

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
    let _turn = speak(false);
    let mut piece = crate::parts::curve(&[]);
    let mut say = |count, gr_db, limit, full| status(&mut *piece, 48000.0, count, gr_db, limit, full);
    assert_eq!(say(0, 0.0, false, false), "No feedback detected");
    assert_eq!(say(2, -12.0, false, false), "Suppressing 2 frequencies");
    // Strengthが低く、GRが浅くても、検出とGR上限は伝える
    assert_eq!(say(1, -0.5, false, false), "Suppressing 1 frequency");
    assert!(say(1, -0.5, true, false).contains("at GR limit.  Lower the ch fader"));
    assert!(say(15, -12.0, false, true).contains("All 16 notches in use"));
    assert!(say(16, -12.0, false, false).contains("All 16 notches in use"));
    language::set(true);
    assert_eq!(say(0, 0.0, false, false), "ハウリング未検出");
    assert_eq!(say(2, -12.0, false, false), "2 か所を抑制中");
    assert!(say(1, -0.5, true, false).contains("GR上限"));
    assert!(say(16, -12.0, false, false).contains("すべて使用中"));
}

/// Bypassの間はNaNが届く。前のノッチを表示し続けない
#[test]
fn display_clears_while_bypassed() {
    let _turn = speak(false);
    let mut piece = crate::parts::curve(&[]);
    assert!(status(&mut *piece, 48000.0, 1, -30.0, true, false).contains("GR limit"));
    for _ in 0..30 {
        let words = [f32::NAN; 24];
        piece.hear(&volund::draw::Sound { left: &words, right: &words, rate: 1500.0 });
        piece.step(0.016);
    }
    assert_eq!(piece.says(), "No feedback detected");
}

/// 押した側の言語になり、音が止まっていても、ほかの部品を1度だけ描き直す
#[test]
fn language_follows_the_pressed_side() {
    use volund::draw::{Phase, Touch, at};
    let _turn = speak(false);
    let (mut tongues, mut curve, mut board) = (crate::parts::language(&[]), crate::parts::curve(&[]), crate::parts::rehearse(&[]));
    board.hear(&volund::draw::Sound { left: &[], right: &[], rate: 1500.0 });
    (0..60).for_each(|_| { curve.step(0.016); board.step(0.016); });
    let mut press = |from: f32, to: f32| {
        for (phase, x) in [(Phase::Down, from), (Phase::Up, to)] {
            tongues.touch(&Touch { phase, at: at(x, 11.0), from: at(from, 11.0), turn: at(0.0, 0.0), taps: 1, fine: false });
        }
        language::is_japanese()
    };
    assert!(!press(80.0, 20.0) && !press(80.0, 300.0), "押した所から外れて離したら、切り替えない");
    assert!(!press(20.0, 20.0));
    assert!(press(80.0, 80.0));
    assert!(press(80.0, 80.0), "同じ側をもう一度押しても戻らない");
    assert!(curve.step(0.016) && !curve.step(0.016));
    assert!(board.step(0.016) && !board.step(0.016));
    assert_eq!(curve.says(), "ハウリング未検出");
    assert!(!press(20.0, 20.0));
}

/// 保存できなかったときは、次の画面を開いても、古いファイルの言語に戻さない
#[test]
fn language_stays_when_it_cannot_be_saved() {
    let _turn = speak(false);
    let folder = std::env::temp_dir().join(format!("ufs-language-{}", std::process::id()));
    let (good, bad) = (folder.join("new/language.txt"), folder.join("new/language.txt/inside/language.txt"));
    language::save_to(&good);
    language::set(true);
    language::save_to(&bad);
    language::recall_from(&good);
    assert!(language::is_japanese());
    language::save_to(&good);
    language::set(false);
    language::recall_from(&good);
    assert!(language::is_japanese(), "保存できるようになったら、また読む");
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn language_file_ignores_what_it_does_not_know() {
    assert_eq!(["en\n", "ja\r\n", "", "fr", "ja en"].map(language::parse), [Some(false), Some(true), None, None, None]);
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

/// 1つの周波数だけのループ。カットが効けば弱まり、効かなければ育つ
struct Howl {
    hz: f32,
    /// ループが1周する間に育つ量（dB）
    gain: f32,
    /// 今のレベル（dBFS）
    level: f32,
    /// 今掛かっているGR（dB）
    cut: f32,
    at: usize,
}

impl Howl {
    fn new(hz: f32, gain: f32) -> Self {
        Howl { hz, gain, level: -75.0, cut: 0.0, at: 0 }
    }

    /// 64サンプル進める。1周は10 ms。左右に `sides` 倍した音を入れ、出てきた音を返す
    fn step<const C: usize>(&mut self, engine: &mut Engine, sides: [f32; C]) -> [[f32; 64]; C] {
        self.run(engine, sides, 100.0, |_| 0.0)
    }

    /// Strengthを `amount` %にし、`other` の音も重ねて進める。重なっている間は、直前に測ったGRが続くとみなす
    fn run<const C: usize>(&mut self, engine: &mut Engine, sides: [f32; C], amount: f32, other: impl Fn(usize) -> f32) -> [[f32; 64]; C] {
        let loud = 10.0_f32.powf(self.level / 20.0);
        let wave: [f32; 64] = std::array::from_fn(|k| loud * (TAU * self.hz * ((self.at + k) % 48000) as f32 / 48000.0).sin());
        let mut cells = sides.map(|side| std::array::from_fn(|k| wave[k] * side + other(self.at + k)));
        engine.process(&mut cells.each_mut().map(|cell| &mut cell[..]), amount, false);
        let power = |x: &[f32]| x.iter().map(|x| x * x).sum::<f32>() + 1.0e-20;
        if (self.at..self.at + 64).all(|at| other(at) == 0.0) {
            self.cut = 10.0 * (power(&cells[0]) / power(&wave)).log10();
        }
        self.level = (self.level + (self.gain + self.cut) * 64.0 / 480.0).clamp(-75.0, -12.0);
        self.at += 64;
        cells
    }
}

/// ハムの倍音と同じ周波数でも、育っていくハウリングは捕まえる
#[test]
fn catches_a_howl_on_a_hum_frequency() {
    for hz in [120.0, 150.0, 300.0] {
        for gain in [0.6, 3.0, 9.0] {
            let (mut engine, mut howl, mut top) = (Engine::new(48000.0), Howl::new(hz, gain), -75.0_f32);
            for _ in 0..2250 {
                howl.step(&mut engine, [1.0]);
                top = top.max(howl.level);
            }
            assert!(top > -60.0 && howl.level < -50.0, "{hz} Hz {gain} dB：最大{top}、3秒後{}", howl.level);
        }
    }
}

/// 1周で9 dB育つハウリングを、止まるまで鳴らす
fn ring(engine: &mut Engine, hz: f32) {
    let mut howl = Howl::new(hz, 9.0);
    let stopped = (0..3000).any(|i| {
        howl.step(engine, [1.0]);
        i > 100 && howl.level < -65.0
    });
    assert!(stopped, "{hz} Hzが止まらない：{}", howl.level);
}

/// 無音を `cells` × 64サンプル流す
fn silence(engine: &mut Engine, cells: usize, muted: bool) -> f32 {
    for _ in 0..cells {
        engine.process(&mut [&mut [0.0; 64]], 100.0, muted);
    }
    deepest(engine)
}

/// 止まらないハウリングで、ノッチをいちばん深くする
fn endless(engine: &mut Engine) {
    let mut howl = Howl::new(2500.0, 60.0);
    for _ in 0..3000 {
        howl.step(engine, [1.0]);
    }
    assert_eq!(deepest(engine), FLOOR_DB);
}

/// 頭打ちになったハウリングは、浅いカットでは下がらないが、鳴り続ければ止める
#[test]
fn stops_a_howl_that_is_already_loud() {
    for gain in [3.0, 9.0, 20.0] {
        let (mut engine, mut howl) = (Engine::new(48000.0), Howl { level: -12.0, ..Howl::new(1000.0, gain) });
        for _ in 0..2250 {
            howl.step(&mut engine, [1.0]);
        }
        assert!(howl.level < -50.0, "{gain} dB：{}", howl.level);
    }
}

/// Mute中はループが切れてハウリングが見えないが、解除した瞬間に鳴り直さないよう、ノッチを保つ
#[test]
fn keeps_notches_while_muted() {
    let mut engine = Engine::new(48000.0);
    endless(&mut engine);
    assert_eq!(silence(&mut engine, 7500, true), FLOOR_DB);
    assert_eq!(silence(&mut engine, 4500, false), 0.0);
    // Mute中の持続音は、ループが切れているのでハウリングではない
    for i in 0..1500 {
        let mut cell: [f32; 64] = std::array::from_fn(|k| 0.2 * (TAU * 2500.0 * ((i * 64 + k) % 48000) as f32 / 48000.0).sin());
        engine.process(&mut [&mut cell], 100.0, true);
        assert_eq!(deepest(&engine), 0.0);
    }
}

/// 17か所目のハウリングが来て、空きノッチがなければ知らせる
#[test]
fn tells_when_no_notch_is_free() {
    let run = |count: i32| {
        let mut engine = Engine::new(48000.0);
        (0..1500).any(|i| {
            let mut cell: Vec<f32> = (0..64).map(|k| {
                let t = f64::from(i * 64 + k) / 48000.0;
                // 毎秒60 dBで育つ
                let loud = 10.0_f64.powf((60.0 * t - 75.0).min(-30.0) / 20.0);
                (0..count).map(|n| loud * (std::f64::consts::TAU * (700.0 + 1000.0 * f64::from(n)) * t).sin()).sum::<f64>() as f32
            }).collect();
            engine.process(&mut [&mut cell], 100.0, false);
            engine.full()
        })
    };
    assert!(!run(12));
    assert!(run(18));
}

/// ハウリングが止まれば、ホールドとリリースを経て0 dBへ戻る。下限まで下げても止まらなければ知らせる
#[test]
fn lets_go_after_the_howl() {
    let mut engine = Engine::new(48000.0);
    let limit = |engine: &Engine| engine.notches().iter().any(|notch| notch.limit);
    endless(&mut engine);
    assert!(limit(&engine));
    assert_eq!(silence(&mut engine, 1125, false), FLOOR_DB);
    assert!(!limit(&engine));
    assert_eq!(silence(&mut engine, 3375, false), 0.0);
}

/// 同じ周波数が鳴り直したら、前より長くホールドする。別の周波数と、しばらくたったあとは、初めの長さに戻る
#[test]
fn holds_longer_when_it_rings_again() {
    // 鳴って止まってから、ノッチが戻り始めるまでの時間（秒）
    fn held(engine: &mut Engine, hz: f32) -> f32 {
        ring(engine, hz);
        let deep = |engine: &Engine| engine.notches().iter().filter(|notch| (notch.hz - hz).abs() < 30.0).map(|notch| notch.gr_db).fold(0.0, f32::min);
        let most = deep(engine);
        let cells = (0..30000).take_while(|_| {
            silence(engine, 1, false);
            deep(engine) <= most
        });
        let time = cells.count() as f32 * 64.0 / 48000.0;
        silence(engine, 2400, false);
        assert_eq!(deep(engine), 0.0);
        time
    }
    let mut engine = Engine::new(48000.0);
    let near = |a: f32, b: f32| assert!((a - b).abs() < 0.1, "{a}秒。{b}秒のはず");
    near(held(&mut engine, 2250.0), 2.0);
    near(held(&mut engine, 2250.0), 8.0);
    near(held(&mut engine, 750.0), 2.0);
    near(held(&mut engine, 2250.0), 32.0);
    near(held(&mut engine, 2250.0), 32.0);
    silence(&mut engine, 24000, false);
    near(held(&mut engine, 2250.0), 2.0);
    // ホールドの間に1秒おきに40回鳴ったあとでも、鳴り直しとみなす。判定で外れないよう、固定ノッチの周波数で鳴らす
    let mut engine = Engine::new(48000.0);
    let mut kept = Kept::default();
    kept[..2].copy_from_slice(&[2250.0, -6.0]);
    engine.rehearsal.load(&kept);
    let mut howl = Howl::new(2250.0, 9.0);
    for i in 0..30000 {
        howl.gain = if i % 750 < 110 { 33.0 } else { 9.0 };
        howl.step(&mut engine, [1.0]);
        assert!(i < 110 || deepest(&engine) < -10.0, "{i}：{}", deepest(&engine));
    }
    silence(&mut engine, 3750, false);
    assert_eq!(deepest(&engine), 0.0);
    near(held(&mut engine, 2250.0), 8.0);
}

/// ホールドが延びたノッチも、ハウリング取りを始めたらすぐに戻し、固定ノッチを入れられるようにする
#[test]
fn rehearsal_releases_long_holds() {
    let mut engine = Engine::new(48000.0);
    ring(&mut engine, 2250.0);
    assert_eq!(silence(&mut engine, 4500, false), 0.0);
    ring(&mut engine, 2250.0);
    engine.rehearse();
    assert_eq!(silence(&mut engine, 900, false), 0.0);
}

/// 低域で少しずれた周波数が鳴っても、隣の狭いノッチに任せず、新しいノッチで止める
#[test]
fn stops_a_low_howl_beside_a_notch() {
    for (first, second) in [(160.0, 188.0), (160.0, 185.0), (260.0, 288.0)] {
        let mut engine = Engine::new(48000.0);
        let mut howl = Howl::new(first, 9.0);
        (0..1125).for_each(|_| { howl.step(&mut engine, [1.0]); });
        let mut howl = Howl::new(second, 15.0);
        (0..2250).for_each(|_| { howl.step(&mut engine, [1.0]); });
        assert!(howl.level < -50.0, "{first} Hzのノッチの隣の{second} Hz：{}", howl.level);
    }
}

/// 16か所すべてのホールドが延びていても、2秒以上止まっているノッチを使い回し、新しいハウリングを止める
#[test]
fn reuses_a_calm_notch_when_all_are_held() {
    let mut engine = Engine::new(48000.0);
    let all: [f32; 16] = std::array::from_fn(|n| 1500.0 + 750.0 * n as f32);
    all.iter().for_each(|hz| ring(&mut engine, *hz));
    assert_eq!(silence(&mut engine, 4500, false), 0.0);
    all.iter().for_each(|hz| ring(&mut engine, *hz));
    silence(&mut engine, 1875, false);
    assert!(engine.notches().iter().all(|notch| notch.gr_db < -10.0), "{:?}", engine.notches().map(|notch| notch.gr_db));
    let mut howl = Howl::new(500.0, 9.0);
    for _ in 0..2250 {
        howl.step(&mut engine, [1.0]);
        assert!(!engine.full());
    }
    assert!(howl.level < -50.0, "{}", howl.level);
}

/// ハウリングと確かめずにカットした音は、繰り返してもホールドを延ばさない
#[test]
fn unproved_notes_do_not_hold_longer() {
    // Strengthが低くて判定しないときと、2秒以上伸ばした音
    for (amount, cells) in [(30.0, 750), (100.0, 3000)] {
        let mut engine = Engine::new(48000.0);
        for _ in 0..3 {
            hold(&mut engine, 0.01, 0..cells, amount, false);
            assert_eq!(deepest(&engine), FLOOR_DB);
            assert_eq!(silence(&mut engine, 4500, false), 0.0, "Strength {amount} %");
        }
    }
}

/// 低域のノッチが、声の胴鳴りまで大きく削らない
#[test]
fn low_notches_stay_narrow() {
    let layout = Layout::new(48000.0);
    for (hz, most) in [(150.0, 1.2), (250.0, 0.85), (400.0, 0.65)] {
        let (mut goal, mut solver) = (vec![0.0; layout.len()], Solver::new(&layout, 48000.0));
        spread(&layout, hz, -24.0, &mut goal);
        (0..6).for_each(|_| solver.solve(&goal));
        let cut = |hz: f32| response(&layout, &solver.y, hz, 48000.0);
        let edge = |step: f32| (0..).map(|i| step.powi(i)).find(|by| cut(hz * by) > -3.0).unwrap();
        let wide = (edge(1.005) / edge(0.995)).log2();
        assert!(cut(hz) < -21.0 && wide < most, "{hz} Hz：{}、幅 {wide} oct", cut(hz));
    }
}

/// 2次のフィルター1段。b0、b1、b2、a1、a2
type Biquad = [f64; 5];

/// 1次のハイパスまたはローパスを2段重ねたもの
fn edge(hz: f64, high: bool) -> Biquad {
    let g = (std::f64::consts::PI * hz / 48000.0).tan();
    let (pole, x) = ((g - 1.0) / (g + 1.0), 1.0 / (1.0 + g));
    let (a, b) = if high { (x, -x) } else { (g * x, g * x) };
    [a * a, 2.0 * a * b, b * b, 2.0 * pole, pole * pole]
}

/// 山を1つ作る
fn bump(hz: f64, q: f64, db: f64) -> Biquad {
    let (a, w) = (10.0_f64.powf(db / 40.0), std::f64::consts::TAU * hz / 48000.0);
    let side = w.sin() / (2.0 * q);
    let all = 1.0 + side / a;
    [(1.0 + side * a) / all, -2.0 * w.cos() / all, (1.0 - side * a) / all, -2.0 * w.cos() / all, (1.0 - side / a) / all]
}

fn pass(stages: &[Biquad], state: &mut [[f64; 2]], x: f32) -> f32 {
    stages.iter().zip(state).fold(f64::from(x), |x, (c, s)| {
        let y = c[0] * x + s[0];
        *s = [c[1] * x - c[3] * y + s[1], c[2] * x - c[4] * y];
        y
    }) as f32
}

/// 架空の部屋：直接音のあとに、減衰するまばらな反射が続く
struct Room {
    taps: Vec<(usize, f32)>,
    gear: Vec<Biquad>,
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
    let mut gear = vec![edge(120.0, true), edge(9000.0, false)];
    gear.extend([0; 3].map(|_| bump(f64::from(300.0 * 17.0_f32.powf(dice.roll())), f64::from(1.5 + 3.5 * dice.roll()), f64::from(4.0 + 5.0 * dice.roll()))));
    // 特性と反射を続けて通したインパルス応答から、ループの最大ゲインを測る
    let size = 32768;
    let mut state = vec![[0.0; 2]; gear.len()];
    let mut once = vec![0.0; size];
    taps.iter().for_each(|(at, gain)| once[*at] += gain);
    let (mut re, mut im): (Vec<f32>, _) = (once.iter().map(|x| pass(&gear, &mut state, *x)).collect(), vec![0.0; size]);
    Fft::new(size).forward(&mut re, &mut im);
    let most = re.iter().zip(&im).map(|(a, b)| (a * a + b * b).sqrt()).fold(0.0, f32::max);
    taps.iter_mut().for_each(|tap| tap.1 /= most);
    Room { taps, gear }
}

/// マイクとスピーカーのループを閉じて鳴らし、64サンプルごとにエンジンと平均レベルを渡す
fn play(room: &Room, voice: &[f32], gain_db: f32, engine: &mut Engine, on: bool, mut look: impl FnMut(usize, &Engine, f32)) {
    let gain = 10.0_f32.powf(gain_db / 20.0);
    let (mut state, mut air, mut loud) = (vec![[0.0; 2]; room.gear.len()], vec![0.0; 16384], 0.0);
    for (at, cell) in voice.as_chunks::<64>().0.iter().enumerate() {
        let mut cell: Vec<f32> = cell.iter().enumerate().map(|(k, x)| x + gain * room.taps.iter().map(|(late, h)| h * air[(at * 64 + k + 16384 - late) % 16384]).sum::<f32>()).collect();
        if on {
            engine.process(&mut [&mut cell], 100.0, false);
        }
        for (k, x) in cell.iter().enumerate() {
            let x = x.tanh();
            air[(at * 64 + k) % 16384] = pass(&room.gear, &mut state, x);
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
    let (mut engine, mut howl) = (Engine::new(48000.0), Howl::new(1000.0, 6.0));
    let mut deep = false;
    for _ in 0..750 {
        let sound = howl.step(&mut engine, [1.0, 0.1]).map(|x| x.iter().map(|x| x * x).sum::<f32>().sqrt());
        assert!((sound[1] - sound[0] * 0.1).abs() <= sound[0] * 0.001, "{sound:?}");
        deep |= deepest(&engine) <= -10.0;
    }
    assert!(deep && howl.level < -50.0);
}

/// NaNや無限大が届いても、次のホップからは元どおりに動く
#[test]
fn recovers_from_broken_input() {
    for broken in [f32::NAN, f32::INFINITY, 1.0e30] {
        let (mut engine, mut howl) = (Engine::new(48000.0), Howl::new(1000.0, 6.0));
        for _ in 0..300 {
            howl.step(&mut engine, [1.0]);
        }
        engine.process(&mut [&mut [broken; 64]], 100.0, false);
        howl.level = -75.0;
        let mut last = [[0.0; 64]];
        (0..750).for_each(|_| last = howl.step(&mut engine, [1.0]));
        assert!(last[0].iter().all(|x| x.abs() < 0.01), "{broken}のあと: {last:?}");
        assert!(howl.level < -50.0 && deepest(&engine) <= -6.0, "{broken}のあと: {}", howl.level);
    }
}

// ---- AI判定

/// PyTorchで計算した答えと一致する。中身は「入力18×32、入力7、答え」の繰り返し
#[test]
fn judge_matches_pytorch() {
    let data: Vec<f32> = include_bytes!("../tests/judge.bin").as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
    let judge = Judge::new();
    for one in data.as_chunks::<{ 18 * 32 + FACTS + 1 }>().0 {
        let patch = std::array::from_fn(|r| std::array::from_fn(|t| one[r * SPAN + t]));
        let score = judge.score(&patch, &std::array::from_fn(|i| one[18 * SPAN + i]));
        let right = one[18 * SPAN + FACTS];
        assert!((score - right).abs() < 1.0e-3 * (1.0 + right.abs()), "{score}のはずが{right}");
    }
}

/// 伸ばした和音。カットしても音量は変わらない
fn chords(seconds: f32, seed: u64) -> Vec<f32> {
    let mut dice = Dice(seed * 7919 + 17);
    let mut sound = vec![0.0; (seconds * 48000.0) as usize];
    for start in (0..sound.len()).step_by(48000) {
        for _ in 0..3 {
            let (hz, loud) = (220.0 * 2.0_f32.powf((dice.roll() * 24.0).floor() / 12.0), 0.02 + 0.03 * dice.roll());
            for (k, to) in sound[start..].iter_mut().take(44000).enumerate() {
                let t = k as f32 / 48000.0;
                let shape = (t * 40.0).min(1.0) * ((44000 - k) as f32 / 2000.0).min(1.0) * (-0.5 * t).exp();
                *to += loud * shape * (1..6).map(|n| (TAU * (hz * n as f32 * t).fract()).sin() / (n * n) as f32).sum::<f32>();
            }
        }
    }
    sound
}

/// 楽器の持続音を、深くカットし続けない。判定がないと96.9 %の時間で深くカットするので、その4分の1以下とする
#[test]
fn stays_shallow_on_instruments() {
    let (mut deep, mut all) = (0, 0);
    for seed in 0..4 {
        let mut engine = Engine::new(48000.0);
        for cell in chords(8.0, seed).chunks_mut(64) {
            engine.process(&mut [cell], 100.0, false);
            deep += usize::from(strength(deepest(&engine), 100.0) <= -9.0);
            all += 1;
        }
    }
    let part = deep as f32 / all as f32;
    println!("楽器を深くカットした時間 {:.1} %", part * 100.0);
    assert!(part < 0.242, "{part}");
}

/// 外の音とみなしたあとでも、同じ周波数でハウリングが育ち始めたら止める
#[test]
fn catches_a_howl_that_follows_a_note() {
    let mut engine = Engine::new(48000.0);
    for i in 0..1500 {
        let mut cell: [f32; 64] = std::array::from_fn(|k| 0.01 * (TAU * 1000.0 * ((i * 64 + k) % 48000) as f32 / 48000.0).sin());
        engine.process(&mut [&mut cell], 100.0, false);
    }
    let mut howl = Howl { level: -40.0, ..Howl::new(1000.0, 6.0) };
    for _ in 0..750 {
        howl.step(&mut engine, [1.0]);
    }
    assert!(howl.level < -50.0, "{}", howl.level);
}

/// 止まらない持続音を `cells` × 64サンプル流し、いちばん深いGRを返す。Strengthを掛けたあとの値
fn hold(engine: &mut Engine, loud: f32, cells: std::ops::Range<usize>, amount: f32, muted: bool) -> f32 {
    let mut deep = 0.0_f32;
    for i in cells {
        let mut cell: [f32; 64] = std::array::from_fn(|k| loud * (TAU * 1000.0 * ((i * 64 + k) % 48000) as f32 / 48000.0).sin());
        engine.process(&mut [&mut cell], amount, muted);
        deep = deep.min(strength(deepest(engine), amount));
    }
    deep
}

/// 判定が出るまでのカットは、Strengthによらず、実際に掛かる深さで−6 dBまで
#[test]
fn tries_six_decibels_at_any_strength() {
    for amount in [40.0, 60.0, 80.0, 100.0] {
        let applied = strength(before_strength(-6.0, amount), amount);
        assert!((applied + 6.0).abs() < 0.05, "Strength {amount} %で{applied} dB");
        let deep = hold(&mut Engine::new(48000.0), 0.01, 0..750, amount, false);
        assert!((-6.1..-3.0).contains(&deep), "Strength {amount} %で{deep} dB");
    }
}

/// Strengthが低く、いちばん深くしても−6 dBに届かないときは、判定を待たずにカットし続ける
#[test]
fn does_not_judge_at_low_strength() {
    let mut engine = Engine::new(48000.0);
    hold(&mut engine, 0.01, 0..750, 30.0, false);
    assert_eq!(deepest(&engine), FLOOR_DB);
}

/// Mute中はループが切れているので、鳴り続けてもハウリングの証拠にならない
#[test]
fn a_note_held_through_a_mute_stays_shallow() {
    let mut engine = Engine::new(48000.0);
    hold(&mut engine, 0.01, 0..750, 100.0, false);
    hold(&mut engine, 0.01, 750..3000, 100.0, true);
    let deep = hold(&mut engine, 0.01, 3000..3200, 100.0, false);
    assert!(deep > -6.1, "{deep} dB");
}

/// 外の音とみなしたあとでも、−6 dBFSを超えたら深くカットし、外さない
#[test]
fn cuts_a_very_loud_tone() {
    let mut engine = Engine::new(48000.0);
    assert!(hold(&mut engine, 0.35, 0..600, 100.0, false) > -6.1);
    hold(&mut engine, 0.65, 600..900, 100.0, false);
    assert_eq!(deepest(&engine), FLOOR_DB);
}

/// 頭打ちになったハウリングは、話し声にときどき隠れても止める
#[test]
fn stops_a_loud_howl_behind_syllables() {
    let mut dice = Dice(77);
    let noise: Vec<f32> = (0..48000).map(|_| 0.6 * (dice.roll() * 2.0 - 1.0)).collect();
    // 0.7秒ごとに0.15秒、広い帯域の音が重なる
    let other = |at: usize| if at % 33600 < 7200 { noise[at % 48000] } else { 0.0 };
    let (mut engine, mut howl) = (Engine::new(48000.0), Howl { level: -12.0, ..Howl::new(1000.0, 9.0) });
    for _ in 0..3750 {
        howl.run(&mut engine, [1.0], 100.0, other);
    }
    assert!(howl.level < -50.0, "{}", howl.level);
}

/// ホールドの間に鳴り直したハウリングは、残り時間ではなく、初めから調べる
#[test]
fn tries_again_when_a_howl_returns_during_the_hold() {
    let mut engine = Engine::new(48000.0);
    // 判定が終わる前に止まる
    let mut first = Howl { level: -30.0, ..Howl::new(1000.0, 3.0) };
    while deepest(&engine) > before_strength(-6.0, 100.0) + 0.1 {
        first.step(&mut engine, [1.0]);
    }
    silence(&mut engine, 750, false);
    let mut again = Howl { level: -40.0, ..Howl::new(1000.0, 7.0) };
    let mut top = -75.0_f32;
    for _ in 0..1500 {
        again.step(&mut engine, [1.0]);
        top = top.max(again.level);
    }
    assert!(top < -16.0 && again.level < -50.0, "最大{top}、2秒後{}", again.level);
}

// ---- ハウリング取り

/// 頭打ちのハウリングが外の音とみなされたあとでも、ハウリング取りを始めたらすぐ止め、実行中は外さない
#[test]
fn rehearsal_does_not_judge() {
    let mut engine = Engine::new(48000.0);
    hold(&mut engine, 0.1, 0..300, 100.0, false);
    engine.rehearse();
    hold(&mut engine, 0.1, 300..375, 100.0, false);
    assert_eq!(deepest(&engine), FLOOR_DB);
    for from in (375..1500).step_by(75) {
        hold(&mut engine, 0.1, from..from + 75, 100.0, false);
        assert_eq!(deepest(&engine), FLOOR_DB);
    }
}

/// 固定ノッチが効いている周波数のハウリングは、判定せずに止める
#[test]
fn stops_a_howl_on_a_fixed_notch() {
    let mut engine = Engine::new(48000.0);
    let mut kept = Kept::default();
    (kept[0], kept[1]) = (1000.0, -12.0);
    engine.rehearsal.load(&kept);
    engine.clear();
    let mut howl = Howl { level: -12.0, ..Howl::new(1000.0, 15.0) };
    for _ in 0..375 {
        howl.step(&mut engine, [1.0]);
    }
    assert!(howl.level < -30.0, "{}", howl.level);
}

/// ほぼ無音の部屋でゲインを上げていき、鳴った周波数に固定ノッチを入れる
fn rehearse(room: &Room) -> Engine {
    let mut engine = Engine::new(48000.0);
    engine.rehearse();
    let (mut dice, mut state, mut air, mut gain_db) = (Dice(5), vec![[0.0; 2]; room.gear.len()], vec![0.0; 16384], -4.0_f32);
    let mut at = 0;
    while engine.rehearsal.running() && gain_db < 12.0 {
        let gain = 10.0_f32.powf(gain_db / 20.0);
        let mut cell: Vec<f32> = (0..64).map(|k| 0.0006 * (dice.roll() * 2.0 - 1.0) + gain * room.taps.iter().map(|(late, h)| h * air[(at + k + 16384 - late) % 16384]).sum::<f32>()).collect();
        engine.process(&mut [&mut cell], 100.0, false);
        for (k, x) in cell.iter().enumerate() {
            air[(at + k) % 16384] = pass(&room.gear, &mut state, x.tanh());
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

/// 低域では、ノッチの幅から外れた周波数に、別の固定ノッチを入れる
#[test]
fn rehearsal_splits_low_neighbors() {
    let mut now = Rehearsal::default();
    let quiet = [crate::detect::Notch::default(); 16];
    now.toggle(&quiet);
    for hz in [150.0, 160.0, 172.0] {
        let mut ring = quiet;
        (ring[3].hz, ring[3].gr_db) = (hz, -20.0);
        now.hop(&ring, false, 0.004);
        now.hop(&quiet, false, 0.004);
    }
    assert_eq!(now.kept()[..4], [150.0, -9.0, 172.0, -6.0]);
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
    let _turn = speak(false);
    let mut piece = crate::parts::curve(&[]);
    let mut say = |words: &[Word]| {
        let words: Vec<f32> = words.iter().map(|word| word.pack()).collect();
        piece.hear(&volund::draw::Sound { left: &words, right: &words, rate: 1500.0 });
        piece.step(0.016);
        piece.says()
    };
    assert!(say(&[Word::Stage(Stage::Running)]).contains("Raise the ch fader slowly"));
    let done = [Word::Fixed(0, Fixed { hz: 800.0, gr_db: -6.0 }), Word::Stage(Stage::Done)];
    assert_eq!(say(&done), "1 fixed notch set.  Lower the ch fader by 6 dB");
    language::set(true);
    let text = say(&done);
    assert!(text.contains("固定ノッチ1本") && text.contains("6 dB下げて"), "{text}");
    assert_eq!(say(&[Word::Stage(Stage::Idle)]), "ハウリング未検出");
}

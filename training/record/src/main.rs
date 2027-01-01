//! 音源を製品の検出器に通し、AI判定の入力と正解を書き出す（docs/DESIGN.md 5章）
//!
//! 使い方: record <フォルダ/ファイル名の初め> <書き出し先> <乱数の種> <loop か wet> <秒> <本数>
//! loopは途中からハウリングするゲインまで上げる。wetは上げず、外の音だけを集める
#![allow(dead_code)]

#[path = "../../../src/bank.rs"]
mod bank;
#[path = "../../../src/detect.rs"]
mod detect;
#[path = "../../../src/engine.rs"]
mod engine;
#[path = "../../../src/fft.rs"]
mod fft;
mod judge;
#[path = "../../../src/layout.rs"]
mod layout;
#[path = "../../../src/rehearse.rs"]
mod rehearse;
#[path = "../../../src/shape.rs"]
mod shape;
#[path = "../../../src/solve.rs"]
mod solve;

use bank::bell_db;
use engine::Engine;
use fft::{Fft, hann};
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicUsize, Ordering};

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

/// 48 kHzのときの窓長と、ビンの幅（製品の4.2と同じ）
const WINDOW: usize = 1536;
const BIN: f32 = 48000.0 / 2048.0;

/// ループがないときの、`bin` のまわりのレベル（dBFS）。直近160 msの最大
fn alone(sound: &[f32], at: usize, bin: f32, window: &[f32]) -> f32 {
    let mut most = -200.0_f32;
    for end in (0..10).filter_map(|i| at.checked_sub(i * 768)).filter(|end| *end >= WINDOW) {
        for near in -2..=2 {
            let step = TAU * (bin.round() + near as f32) * BIN / 48000.0;
            let (mut re, mut im) = (0.0, 0.0);
            for (k, (x, w)) in sound[end - WINDOW..end].iter().zip(window).enumerate() {
                let (sin, cos) = (step * k as f32).sin_cos();
                re += x * w * cos;
                im += x * w * sin;
            }
            most = most.max(10.0 * ((re * re + im * im) * (4.0 / WINDOW as f32).powi(2) + 1.0e-12).log10());
        }
    }
    most
}

/// 1本を鳴らし、「クリップ、追跡、時刻、正解、ビン、経過時間、入力7、入力18×32」を並べる
fn clip(i: usize, seed: u64, looped: bool, seconds: f32, files: &[std::path::PathBuf]) -> Vec<f32> {
    let mut dice = Dice(seed * 1000003 + i as u64 * 7907 + 1);
    for _ in 0..9 {
        dice.roll();
    }
    let file = &files[(dice.roll() * files.len() as f32) as usize];
    let all: Vec<f32> = std::fs::read(file).unwrap().as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
    let long = (seconds * 48000.0) as usize;
    let from = (dice.roll() * all.len().saturating_sub(long) as f32) as usize;
    let mut power = |low: f32, high: f32| 10.0_f32.powf((low + (high - low) * dice.roll()) / 20.0);
    let (volume, low, high) = (power(-12.0, 6.0), power(-12.0, -3.0), power(0.5, 11.0));
    let sound: Vec<f32> = all.iter().cycle().skip(from).take(long).map(|x| x * volume).collect();
    let start = (dice.roll() * 0.5 * long as f32) as usize;
    judge::DICE.with_borrow_mut(|to| *to = Dice(seed * 77 + i as u64 * 31 + 5));

    let (room, window) = (room(seed * 1000 + i as u64), hann(WINDOW));
    let (mut engine, mut out) = (Engine::new(48000.0), Vec::new());
    let (mut speaker, mut air) = (vec![0.0_f32; 16384], vec![0.0_f32; 16384]);
    for (n, cell) in sound.as_chunks::<64>().0.iter().enumerate() {
        let at = n * 64;
        let gain = if looped && at > start { high } else { low };
        let mut cell = *cell;
        for (k, x) in cell.iter_mut().enumerate() {
            *x += gain * room.taps.iter().map(|(late, h)| h * air[(at + k + 16384 - late) % 16384]).sum::<f32>();
        }
        engine.process(&mut [&mut cell], 100.0, false);
        for (k, x) in cell.iter().enumerate() {
            let now = (at + k) % 16384;
            speaker[now] = x.tanh();
            air[now] = room.gear.iter().enumerate().map(|(i, h)| h * speaker[(now + 16384 - i) % 16384]).sum();
        }
        for (patch, facts) in judge::SEEN.take() {
            let (tried, bin, level) = (facts[4] / 2.0, 2.0_f32.powf(facts[5] * 8.0), facts[6] * 40.0);
            // ループがないときより12 dB以上大きければハウリング。4〜12 dBはどちらとも言えないので捨てる
            let right = if looped {
                match level - alone(&sound, at, bin, &window) {
                    gap if gap > 12.0 => 1.0,
                    gap if gap < 4.0 => 0.0,
                    _ => continue,
                }
            } else {
                0.0
            };
            out.extend([i as f32, (bin / 3.0).round(), at as f32 / 48000.0, right, bin, tried]);
            out.extend(facts);
            out.extend(patch.as_flattened());
        }
    }
    out
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let [_, from, to, seed, kind, seconds, count] = &args[..] else { panic!("record <音源> <書き出し先> <種> <loop|wet> <秒> <本数>") };
    let (seed, seconds, count): (u64, f32, usize) = (seed.parse().unwrap(), seconds.parse().unwrap(), count.parse().unwrap());
    let (folder, first) = from.rsplit_once('/').unwrap();
    let mut files: Vec<_> = std::fs::read_dir(folder).unwrap().map(|file| file.unwrap().path()).filter(|file| file.file_name().unwrap().to_str().unwrap().starts_with(first)).collect();
    files.sort();
    let next = AtomicUsize::new(0);
    let mut parts: Vec<(usize, Vec<f32>)> = std::thread::scope(|scope| {
        let all: Vec<_> = (0..std::thread::available_parallelism().unwrap().get()).map(|_| scope.spawn(|| {
            let mut parts = Vec::new();
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= count {
                    break parts;
                }
                parts.push((i, clip(i, seed, kind == "loop", seconds, &files)));
            }
        })).collect();
        all.into_iter().flat_map(|one| one.join().unwrap()).collect()
    });
    parts.sort_by_key(|part| part.0);
    let wide = 6 + judge::FACTS + 18 * judge::SPAN;
    let rows = || parts.iter().flat_map(|part| part.1.chunks_exact(wide));
    println!("{to}：{}件、うちハウリング{}件", rows().count(), rows().filter(|row| row[3] > 0.0).count());
    let bytes: Vec<u8> = parts.iter().flat_map(|part| &part.1).flat_map(|x| x.to_le_bytes()).collect();
    std::fs::write(to, bytes).unwrap();
}

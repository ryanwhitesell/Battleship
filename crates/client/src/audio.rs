//! All audio is synthesised at start-up: no asset files to ship, load or license.
//! Sounds are built from filtered noise and soft tones, then given a short room tail.

use macroquad::audio::{load_sound_from_bytes, play_sound, PlaySoundParams, Sound};
use macroquad::experimental::coroutines::{start_coroutine, Coroutine};
use macroquad::window::next_frame;
use macroquad::rand::gen_range;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const SR: f32 = 32_000.0;
const TAU: f32 = std::f32::consts::TAU;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Sfx {
    Tap,
    Launch,
    Whistle,
    Boom,
    Splash,
    Peg,
    Sink,
    Ready,
    Sonar,
    Win,
    Lose,
}

const ALL: [Sfx; 11] = [Sfx::Tap, Sfx::Peg, Sfx::Launch, Sfx::Whistle, Sfx::Boom, Sfx::Splash, Sfx::Sink, Sfx::Ready, Sfx::Sonar, Sfx::Win, Sfx::Lose];

/// How many different takes of a sound are made, so repeats don't sound stamped out.
fn takes(s: Sfx) -> u32 {
    match s {
        Sfx::Boom => 10,
        Sfx::Splash => 9,
        Sfx::Launch => 8,
        Sfx::Peg => 6,
        Sfx::Whistle | Sfx::Sink => 5,
        Sfx::Sonar => 4,
        Sfx::Tap | Sfx::Win | Sfx::Lose => 3,
        Sfx::Ready => 1,
    }
}

struct Noise(u32);
impl Noise {
    /// -1..1
    fn f(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((self.0 >> 8) & 0xFFFF) as f32 / 32768.0 - 1.0
    }
    /// 0..1
    fn u(&mut self) -> f32 {
        self.f() * 0.5 + 0.5
    }
}

fn buffer(secs: f32) -> Vec<f32> {
    vec![0.0; (secs * SR) as usize]
}

/// Adds a sine whose pitch glides from `f0` to `f1`, with a soft attack and exponential decay.
#[allow(clippy::too_many_arguments)]
fn tone(b: &mut [f32], start: f32, dur: f32, f0: f32, f1: f32, amp: f32, attack: f32, decay: f32) {
    let first = (start * SR) as usize;
    let n = (dur * SR) as usize;
    let mut phase = 0.0f32;
    for i in 0..n {
        let Some(slot) = b.get_mut(first + i) else { break };
        let t = i as f32 / SR;
        let x = i as f32 / n as f32;
        phase += f0 * (f1 / f0).powf(x) / SR;
        let env = (t / attack.max(0.0005)).min(1.0) * (-decay * t).exp() * ((dur - t) / 0.04).clamp(0.0, 1.0);
        *slot += (phase * TAU).sin() * amp * env;
    }
}

/// Adds noise through a two-pole low-pass whose cutoff glides from `c0` to `c1` Hz.
#[allow(clippy::too_many_arguments)]
fn rumble(b: &mut [f32], start: f32, dur: f32, c0: f32, c1: f32, amp: f32, attack: f32, decay: f32, seed: u32) {
    let first = (start * SR) as usize;
    let n = (dur * SR) as usize;
    let mut r = Noise(seed);
    let (mut a, mut c) = (0.0f32, 0.0f32);
    for i in 0..n {
        let Some(slot) = b.get_mut(first + i) else { break };
        let t = i as f32 / SR;
        let cut = c0 * (c1 / c0).powf(i as f32 / n as f32);
        let k = 1.0 - (-TAU * cut / SR).exp();
        a += (r.f() - a) * k;
        c += (a - c) * k;
        // make up the level the filter takes away at low cutoffs
        let gain = (4000.0 / cut).sqrt().clamp(1.0, 6.0);
        let env = (t / attack.max(0.0005)).min(1.0) * (-decay * t).exp() * ((dur - t) / 0.05).clamp(0.0, 1.0);
        *slot += c * gain * amp * env;
    }
}

/// A small room: four damped echoes feeding back, mixed under the dry sound.
fn room(b: &mut [f32], wet: f32, feedback: f32) {
    let dry = b.to_vec();
    let mut sum = vec![0.0f32; b.len()];
    for ms in [29.7f32, 37.1, 41.9, 53.3] {
        let d = (ms * 0.001 * SR) as usize;
        let mut line = vec![0.0f32; b.len()];
        let mut damp = 0.0f32;
        for i in 0..b.len() {
            let back = if i >= d { line[i - d] } else { 0.0 };
            damp += (back - damp) * 0.45;
            line[i] = dry[i] + damp * feedback;
            if i >= d {
                sum[i] += line[i - d] * 0.25;
            }
        }
    }
    for (s, w) in b.iter_mut().zip(sum) {
        *s += w * wet;
    }
}

/// Rounds off peaks and scales the loudest sample to `peak`, with the very ends faded.
fn finish(b: &mut [f32], peak: f32) {
    let top = b.iter().fold(0.001f32, |m, s| m.max(s.abs()));
    let n = b.len();
    let fade = (SR * 0.03) as usize;
    for (i, s) in b.iter_mut().enumerate() {
        let x = *s / top;
        let soft = (x * 1.25).tanh() / 1.25f32.tanh();
        let edge = ((n - i) as f32 / fade as f32).min(1.0);
        *s = soft * peak * edge;
    }
}

fn synth(sfx: Sfx, take: u32) -> Vec<f32> {
    let seed = 977 * (take + 1) + sfx as u32 * 131;
    let mut r = Noise(seed ^ 0x5A5A);
    match sfx {
        Sfx::Tap => {
            let mut b = buffer(0.09);
            let p = [1.0, 1.12, 0.9][take as usize % 3];
            tone(&mut b, 0.0, 0.08, 520.0 * p, 440.0 * p, 1.0, 0.005, 55.0);
            finish(&mut b, 0.16);
            b
        }
        Sfx::Peg if take >= 4 => {
            let mut b = buffer(0.2);
            if take == 4 {
                // a duller, woodier knock
                tone(&mut b, 0.0, 0.12, 220.0, 190.0, 1.0, 0.003, 42.0);
                tone(&mut b, 0.0, 0.07, 505.0, 470.0, 0.4, 0.002, 70.0);
                rumble(&mut b, 0.0, 0.05, 1400.0, 600.0, 0.3, 0.001, 70.0, seed);
            } else {
                // a bright little tick as it catches the rim, then home
                tone(&mut b, 0.0, 0.05, 1250.0, 1180.0, 0.45, 0.001, 110.0);
                tone(&mut b, 0.045, 0.1, 360.0, 300.0, 1.0, 0.002, 52.0);
                rumble(&mut b, 0.045, 0.04, 2400.0, 900.0, 0.22, 0.001, 90.0, seed);
            }
            finish(&mut b, 0.22);
            b
        }
        Sfx::Peg => {
            let mut b = buffer(0.2);
            let p = [1.0, 1.18, 0.84, 1.07][take as usize % 4];
            tone(&mut b, 0.0, 0.1, 330.0 * p, 280.0 * p, 1.0, 0.002, 55.0);
            tone(&mut b, 0.0, 0.06, 780.0 * p, 720.0 * p, 0.35, 0.001, 90.0);
            rumble(&mut b, 0.0, 0.04, 2200.0 * p, 900.0, 0.25, 0.001, 90.0, seed);
            if take == 3 {
                // seated at the second try: a quick double click
                tone(&mut b, 0.07, 0.07, 420.0, 360.0, 0.6, 0.002, 70.0);
                rumble(&mut b, 0.07, 0.03, 2600.0, 1100.0, 0.2, 0.001, 100.0, seed + 1);
            }
            finish(&mut b, 0.22);
            b
        }
        Sfx::Launch if take == 2 => {
            // a lighter deck gun: dry crack and a short slap back off the water
            let mut b = buffer(0.9);
            rumble(&mut b, 0.0, 0.09, 6000.0, 1500.0, 0.9, 0.001, 38.0, seed);
            tone(&mut b, 0.0, 0.3, 190.0, 70.0, 0.8, 0.002, 14.0);
            rumble(&mut b, 0.005, 0.5, 1100.0, 220.0, 0.4, 0.004, 9.0, seed + 1);
            rumble(&mut b, 0.19, 0.3, 1400.0, 400.0, 0.16, 0.004, 14.0, seed + 2);
            room(&mut b, 0.45, 0.7);
            finish(&mut b, 0.55);
            b
        }
        Sfx::Launch if take == 3 => {
            // a missile leaving the cell: ignition pop, then a rising roar that thins away
            let mut b = buffer(1.6);
            tone(&mut b, 0.0, 0.2, 130.0, 60.0, 0.6, 0.004, 16.0);
            rumble(&mut b, 0.02, 1.5, 500.0, 3800.0, 0.55, 0.18, 1.9, seed);
            rumble(&mut b, 0.02, 1.2, 260.0, 120.0, 0.6, 0.05, 2.6, seed + 1);
            tone(&mut b, 0.08, 1.1, 190.0, 520.0, 0.07, 0.2, 2.0);
            room(&mut b, 0.4, 0.7);
            finish(&mut b, 0.5);
            b
        }
        Sfx::Launch if take == 4 => {
            // twin barrels, a heartbeat apart
            let mut b = buffer(1.5);
            for (k, at) in [0.0f32, 0.13].iter().enumerate() {
                tone(&mut b, *at, 0.6, 112.0 - k as f32 * 14.0, 38.0, 0.85, 0.004, 7.0);
                rumble(&mut b, *at, 0.2, 2400.0, 420.0, 0.45, 0.002, 20.0, seed + k as u32);
                rumble(&mut b, at + 0.01, 0.9, 480.0, 110.0, 0.35, 0.012, 4.8, seed + 5 + k as u32);
            }
            room(&mut b, 0.5, 0.72);
            finish(&mut b, 0.62);
            b
        }
        Sfx::Launch if take == 5 => {
            // three guns rippling down the deck
            let mut b = buffer(1.7);
            for (k, at) in [0.0f32, 0.1, 0.21].iter().enumerate() {
                let k = k as u32;
                tone(&mut b, *at, 0.55, 124.0 - k as f32 * 13.0, 40.0, 0.7, 0.003, 8.0);
                rumble(&mut b, *at, 0.16, 3000.0 - k as f32 * 400.0, 500.0, 0.4, 0.002, 24.0, seed + k);
                rumble(&mut b, at + 0.01, 0.8, 600.0, 120.0, 0.28, 0.01, 5.2, seed + 10 + k);
            }
            rumble(&mut b, 0.3, 1.3, 300.0, 90.0, 0.2, 0.2, 2.4, seed + 20);
            room(&mut b, 0.55, 0.74);
            finish(&mut b, 0.62);
            b
        }
        Sfx::Launch if take == 6 => {
            // a torpedo tube: a cough of compressed air, the fish slapping in, its motor running off
            let mut b = buffer(1.8);
            tone(&mut b, 0.0, 0.22, 150.0, 75.0, 0.7, 0.006, 15.0);
            rumble(&mut b, 0.0, 0.4, 3200.0, 700.0, 0.5, 0.012, 9.0, seed);
            rumble(&mut b, 0.34, 0.55, 2000.0, 420.0, 0.45, 0.015, 8.0, seed + 1);
            tone(&mut b, 0.34, 0.2, 190.0, 80.0, 0.45, 0.005, 17.0);
            for (f, amp) in [(168.0f32, 0.1f32), (252.0, 0.05), (343.0, 0.03)] {
                tone(&mut b, 0.5, 1.25, f, f * 0.86, amp, 0.2, 1.7);
            }
            rumble(&mut b, 0.55, 1.2, 800.0, 260.0, 0.16, 0.25, 1.9, seed + 2);
            room(&mut b, 0.35, 0.68);
            finish(&mut b, 0.5);
            b
        }
        Sfx::Launch if take == 7 => {
            // a full broadside: the deepest gun, rolling back off the sea
            let mut b = buffer(2.4);
            rumble(&mut b, 0.0, 0.16, 4200.0, 800.0, 0.55, 0.001, 24.0, seed);
            tone(&mut b, 0.0, 1.1, 88.0, 28.0, 1.1, 0.005, 3.8);
            rumble(&mut b, 0.008, 1.7, 640.0, 80.0, 0.75, 0.012, 2.9, seed + 1);
            tone(&mut b, 0.46, 0.7, 64.0, 32.0, 0.28, 0.03, 5.0);
            rumble(&mut b, 0.46, 1.3, 420.0, 90.0, 0.25, 0.04, 3.2, seed + 2);
            room(&mut b, 0.65, 0.8);
            finish(&mut b, 0.68);
            b
        }
        Sfx::Launch => {
            // a heavy naval gun heard from the deck: thump, muffled blast and a roll of air
            let mut b = buffer(1.3);
            let pitch = 1.0 + take as f32 * 0.08;
            tone(&mut b, 0.0, 0.7, 105.0 * pitch, 38.0, 1.0, 0.004, 6.5);
            rumble(&mut b, 0.0, 0.25, 2600.0, 400.0, 0.5, 0.002, 18.0, seed);
            rumble(&mut b, 0.01, 1.1, 520.0, 110.0, 0.45, 0.012, 4.2, seed + 1);
            room(&mut b, 0.5, 0.72);
            finish(&mut b, 0.62);
            b
        }
        Sfx::Whistle if take == 1 => {
            // a small, fast shell: thinner and higher
            let mut b = buffer(1.1);
            rumble(&mut b, 0.0, 1.1, 3400.0, 900.0, 0.45, 0.55, 0.7, seed);
            tone(&mut b, 0.15, 0.9, 1480.0, 620.0, 0.06, 0.4, 0.9);
            finish(&mut b, 0.15);
            b
        }
        Sfx::Whistle if take == 2 => {
            // a big one coming in: low tearing air with a flutter
            let mut b = buffer(1.5);
            rumble(&mut b, 0.0, 1.5, 1100.0, 240.0, 0.7, 0.9, 0.5, seed);
            tone(&mut b, 0.2, 1.3, 430.0, 170.0, 0.05, 0.6, 0.6);
            for (i, x) in b.iter_mut().enumerate() {
                *x *= 1.0 + 0.3 * (i as f32 / SR * 17.0 * TAU).sin();
            }
            finish(&mut b, 0.2);
            b
        }
        Sfx::Whistle if take == 3 => {
            // a tumbling round, the pitch beating as it turns over
            let mut b = buffer(1.35);
            rumble(&mut b, 0.0, 1.35, 1500.0, 380.0, 0.6, 0.7, 0.6, seed);
            tone(&mut b, 0.2, 1.1, 720.0, 300.0, 0.045, 0.45, 0.7);
            tone(&mut b, 0.2, 1.1, 742.0, 316.0, 0.045, 0.45, 0.7);
            for (i, x) in b.iter_mut().enumerate() {
                let t = i as f32 / SR;
                *x *= 1.0 + 0.45 * (t * (9.0 + t * 7.0) * TAU).sin();
            }
            finish(&mut b, 0.17);
            b
        }
        Sfx::Whistle if take == 4 => {
            // a missile boring in: a roar that grows and brightens
            let mut b = buffer(1.4);
            rumble(&mut b, 0.0, 1.4, 300.0, 2600.0, 0.6, 1.1, 0.15, seed);
            rumble(&mut b, 0.1, 1.3, 150.0, 420.0, 0.45, 0.9, 0.2, seed + 1);
            tone(&mut b, 0.4, 1.0, 260.0, 470.0, 0.04, 0.7, 0.1);
            finish(&mut b, 0.19);
            b
        }
        Sfx::Whistle => {
            // not a cartoon whistle: air rushing past, swelling then dropping away
            let mut b = buffer(1.35);
            rumble(&mut b, 0.0, 1.35, 1900.0, 420.0, 0.6, 0.75, 0.6, seed);
            tone(&mut b, 0.25, 1.05, 880.0, 360.0, 0.035, 0.5, 0.8);
            finish(&mut b, 0.17);
            b
        }
        Sfx::Boom if take == 3 => {
            // far off: all body and sub-bass, the crack lost in the distance
            let mut b = buffer(3.0);
            tone(&mut b, 0.0, 1.6, 58.0, 24.0, 1.0, 0.03, 2.3);
            rumble(&mut b, 0.02, 2.0, 420.0, 55.0, 0.9, 0.05, 2.1, seed);
            rumble(&mut b, 0.4, 2.2, 220.0, 50.0, 0.45, 0.3, 1.5, seed + 1);
            room(&mut b, 0.8, 0.82);
            finish(&mut b, 0.72);
            b
        }
        Sfx::Boom if take == 4 => {
            // a shell through plate: a hard bang and the hull ringing like a struck bell
            let mut b = buffer(2.4);
            rumble(&mut b, 0.0, 0.1, 6500.0, 1800.0, 0.8, 0.001, 36.0, seed);
            rumble(&mut b, 0.003, 1.1, 1100.0, 110.0, 0.85, 0.004, 4.6, seed + 1);
            tone(&mut b, 0.0, 0.9, 92.0, 34.0, 0.9, 0.004, 4.2);
            for (f, amp, decay) in [(213.0f32, 0.3f32, 2.6f32), (347.0, 0.22, 3.4), (561.0, 0.14, 4.4), (908.0, 0.08, 6.0)] {
                tone(&mut b, 0.012, 1.8, f, f * 0.985, amp, 0.003, decay);
            }
            for k in 0..22 {
                let at = 0.15 + r.u() * r.u() * 1.1;
                let f = 900.0 + r.u() * 2200.0;
                tone(&mut b, at, 0.05, f, f * 0.9, 0.07 * (1.0 - at / 1.6).max(0.0), 0.001, 70.0);
                rumble(&mut b, at, 0.02, f, f * 0.6, 0.07, 0.001, 80.0, seed + 20 + k);
            }
            room(&mut b, 0.55, 0.77);
            finish(&mut b, 0.88);
            b
        }
        Sfx::Boom if take == 5 => {
            // the magazine going up: a catch, then a much bigger blast on its heels
            let mut b = buffer(3.4);
            rumble(&mut b, 0.0, 0.3, 2400.0, 400.0, 0.5, 0.002, 14.0, seed);
            tone(&mut b, 0.0, 0.35, 130.0, 55.0, 0.5, 0.004, 11.0);
            rumble(&mut b, 0.27, 0.16, 5600.0, 1200.0, 0.6, 0.001, 26.0, seed + 1);
            rumble(&mut b, 0.275, 2.0, 1500.0, 70.0, 1.1, 0.008, 2.6, seed + 2);
            tone(&mut b, 0.27, 2.2, 74.0, 22.0, 1.2, 0.008, 1.9);
            rumble(&mut b, 0.5, 2.8, 360.0, 50.0, 0.6, 0.25, 1.3, seed + 3);
            for k in 0..60 {
                let at = 0.5 + r.u() * r.u() * 2.2;
                let cut = 600.0 + r.u() * 2600.0;
                rumble(&mut b, at, 0.02 + r.u() * 0.035, cut, cut * 0.6, 0.15 * (1.0 - at / 3.2).max(0.0) * (0.35 + r.u()), 0.001, 65.0, seed + 40 + k);
            }
            room(&mut b, 0.65, 0.8);
            finish(&mut b, 0.92);
            b
        }
        Sfx::Boom if take == 6 => {
            // fuel going up: a deep "whoomph" that swells, then crackling fire
            let mut b = buffer(3.0);
            tone(&mut b, 0.0, 1.5, 62.0, 30.0, 0.9, 0.09, 2.4);
            rumble(&mut b, 0.0, 1.8, 260.0, 900.0, 0.8, 0.16, 2.2, seed);
            rumble(&mut b, 0.05, 2.6, 700.0, 130.0, 0.55, 0.25, 1.3, seed + 1);
            for k in 0..120 {
                let at = 0.25 + r.u() * 2.4;
                let cut = 1500.0 + r.u() * 3500.0;
                rumble(&mut b, at, 0.006 + r.u() * 0.012, cut, cut * 0.7, 0.11 * (1.0 - at / 3.0) * (0.2 + r.u()), 0.0008, 160.0, seed + 30 + k);
            }
            room(&mut b, 0.5, 0.76);
            finish(&mut b, 0.82);
            b
        }
        Sfx::Boom if take == 7 => {
            // ready ammunition cooking off: the hit, then a string of sharper pops
            let mut b = buffer(3.0);
            rumble(&mut b, 0.0, 0.12, 5000.0, 1100.0, 0.55, 0.001, 30.0, seed);
            rumble(&mut b, 0.004, 1.3, 1100.0, 100.0, 0.9, 0.006, 3.9, seed + 1);
            tone(&mut b, 0.0, 1.2, 78.0, 28.0, 1.0, 0.006, 3.3);
            let mut at = 0.34;
            for k in 0..7 {
                let size = 0.35 + r.u() * 0.4;
                rumble(&mut b, at, 0.06, 4800.0, 1200.0, 0.42 * size, 0.001, 48.0, seed + 10 + k);
                rumble(&mut b, at, 0.32, 900.0 + r.u() * 500.0, 150.0, 0.6 * size, 0.004, 11.0, seed + 20 + k);
                tone(&mut b, at, 0.25, 120.0 + r.u() * 60.0, 45.0, 0.55 * size, 0.003, 14.0);
                at += 0.1 + r.u() * 0.22;
            }
            room(&mut b, 0.6, 0.78);
            finish(&mut b, 0.88);
            b
        }
        Sfx::Boom if take == 8 => {
            // struck below the waterline: a smothered, shuddering thud and the sea thrown up after it
            let mut b = buffer(3.0);
            tone(&mut b, 0.0, 1.5, 54.0, 22.0, 1.2, 0.008, 2.5);
            tone(&mut b, 0.01, 0.8, 108.0, 40.0, 0.5, 0.006, 5.5);
            rumble(&mut b, 0.0, 1.2, 380.0, 70.0, 0.95, 0.008, 3.6, seed);
            rumble(&mut b, 0.28, 1.5, 2800.0, 500.0, 0.34, 0.2, 2.6, seed + 1);
            for _ in 0..44 {
                let at = 0.45 + r.u() * 1.6;
                let f = 220.0 + r.u() * 700.0;
                tone(&mut b, at, 0.06, f, f * 1.8, 0.06 * (2.2 - at).max(0.1) * (0.4 + r.u()), 0.006, 55.0);
            }
            room(&mut b, 0.55, 0.78);
            finish(&mut b, 0.86);
            b
        }
        Sfx::Boom if take == 9 => {
            // an air burst: a bright crack overhead, then thunder walking away
            let mut b = buffer(3.4);
            rumble(&mut b, 0.0, 0.18, 7000.0, 1500.0, 0.85, 0.001, 22.0, seed);
            tone(&mut b, 0.0, 0.5, 140.0, 48.0, 0.7, 0.003, 9.0);
            rumble(&mut b, 0.006, 0.8, 1700.0, 220.0, 0.7, 0.004, 6.0, seed + 1);
            for (k, (at, level)) in [(0.33f32, 0.42f32), (0.71, 0.3), (1.18, 0.2), (1.72, 0.12)].iter().enumerate() {
                rumble(&mut b, *at, 1.1, 600.0 - k as f32 * 90.0, 70.0, *level, 0.05, 3.4, seed + 2 + k as u32);
                tone(&mut b, *at, 0.7, 62.0 - k as f32 * 6.0, 28.0, level * 0.8, 0.03, 4.5);
            }
            room(&mut b, 0.72, 0.82);
            finish(&mut b, 0.84);
            b
        }
        Sfx::Boom => {
            let mut b = buffer(2.9);
            let size = 1.0 - take as f32 * 0.09;
            // the crack, the body of the blast and the sub-bass punch under it
            rumble(&mut b, 0.0, 0.14, 5200.0, 1200.0, 0.55, 0.001, 30.0, seed);
            rumble(&mut b, 0.004, 1.5, 1300.0 * size, 90.0, 1.0, 0.006, 3.4, seed + 1);
            tone(&mut b, 0.0, 1.4, 82.0 * size, 27.0, 1.1, 0.006, 2.9);
            tone(&mut b, 0.02, 0.5, 150.0 * size, 52.0, 0.45, 0.004, 8.0);
            // rolling afterburn, then a second muffled cook-off
            rumble(&mut b, 0.12, 2.4, 330.0, 60.0, 0.5, 0.2, 1.7, seed + 2);
            let echo = 0.22 + r.u() * 0.16;
            rumble(&mut b, echo, 0.9, 700.0, 100.0, 0.42, 0.012, 5.0, seed + 3);
            tone(&mut b, echo, 0.7, 66.0, 30.0, 0.45, 0.01, 4.5);
            // wreckage spattering down
            for k in 0..46 {
                let at = 0.18 + r.u() * r.u() * 1.7;
                let level = 0.16 * (1.0 - at / 2.2).max(0.0) * (0.35 + r.u());
                let cut = 700.0 + r.u() * 2600.0;
                rumble(&mut b, at, 0.018 + r.u() * 0.03, cut, cut * 0.6, level, 0.001, 70.0, seed + 40 + k);
            }
            room(&mut b, 0.62, 0.79);
            finish(&mut b, 0.9);
            b
        }
        Sfx::Splash if take == 3 => {
            // going deep: a low gulp, the burst coming up late
            let mut b = buffer(2.2);
            tone(&mut b, 0.0, 0.45, 120.0, 40.0, 0.9, 0.008, 8.0);
            rumble(&mut b, 0.0, 0.35, 900.0, 200.0, 0.5, 0.02, 9.0, seed);
            rumble(&mut b, 0.42, 1.4, 1800.0, 260.0, 0.45, 0.09, 3.0, seed + 1);
            for _ in 0..26 {
                let at = 0.5 + r.u() * 1.2;
                let f = 190.0 + r.u() * 520.0;
                tone(&mut b, at, 0.07, f, f * 1.9, 0.08 * (1.8 - at).max(0.15), 0.008, 45.0);
            }
            room(&mut b, 0.45, 0.7);
            finish(&mut b, 0.52);
            b
        }
        Sfx::Splash if take == 4 => {
            // a clean, quick entry
            let mut b = buffer(0.9);
            tone(&mut b, 0.0, 0.16, 260.0, 110.0, 0.7, 0.004, 22.0);
            tone(&mut b, 0.05, 0.12, 420.0, 880.0, 0.25, 0.006, 30.0);
            rumble(&mut b, 0.0, 0.3, 3000.0, 800.0, 0.45, 0.01, 12.0, seed);
            rumble(&mut b, 0.14, 0.5, 4000.0, 1400.0, 0.18, 0.08, 6.0, seed + 1);
            room(&mut b, 0.35, 0.65);
            finish(&mut b, 0.44);
            b
        }
        Sfx::Splash if take == 5 => {
            // a tall column that hangs and rains back down
            let mut b = buffer(2.4);
            tone(&mut b, 0.0, 0.3, 150.0, 55.0, 0.7, 0.006, 12.0);
            rumble(&mut b, 0.0, 0.7, 2600.0, 1100.0, 0.55, 0.05, 4.5, seed);
            rumble(&mut b, 0.5, 1.7, 5200.0, 1600.0, 0.34, 0.4, 2.2, seed + 1);
            for _ in 0..90 {
                let at = 0.6 + r.u() * 1.5;
                let f = 900.0 + r.u() * 2200.0;
                tone(&mut b, at, 0.03, f, f * 1.4, 0.035 * (2.2 - at).max(0.1) * (0.4 + r.u()), 0.002, 110.0);
            }
            room(&mut b, 0.4, 0.68);
            finish(&mut b, 0.5);
            b
        }
        Sfx::Splash if take == 6 => {
            // skipping once before it goes in
            let mut b = buffer(1.6);
            tone(&mut b, 0.0, 0.1, 330.0, 190.0, 0.45, 0.003, 36.0);
            rumble(&mut b, 0.0, 0.18, 3600.0, 1300.0, 0.34, 0.006, 22.0, seed);
            tone(&mut b, 0.27, 0.3, 180.0, 64.0, 0.75, 0.006, 12.0);
            rumble(&mut b, 0.27, 0.55, 2200.0, 480.0, 0.55, 0.02, 7.0, seed + 1);
            rumble(&mut b, 0.5, 0.9, 3200.0, 900.0, 0.2, 0.18, 3.8, seed + 2);
            room(&mut b, 0.4, 0.68);
            finish(&mut b, 0.5);
            b
        }
        Sfx::Splash if take == 7 => {
            // a hot shell going in: splash and a long hiss of steam
            let mut b = buffer(1.9);
            tone(&mut b, 0.0, 0.24, 200.0, 72.0, 0.7, 0.005, 15.0);
            rumble(&mut b, 0.0, 0.4, 2400.0, 700.0, 0.55, 0.014, 9.0, seed);
            rumble(&mut b, 0.08, 1.7, 6800.0, 3200.0, 0.2, 0.12, 2.1, seed + 1);
            for _ in 0..40 {
                let at = 0.15 + r.u() * r.u() * 1.3;
                let f = 1400.0 + r.u() * 2600.0;
                tone(&mut b, at, 0.022, f, f * 1.3, 0.04 * (1.6 - at).max(0.1) * (0.4 + r.u()), 0.002, 130.0);
            }
            room(&mut b, 0.35, 0.66);
            finish(&mut b, 0.46);
            b
        }
        Sfx::Splash if take == 8 => {
            // a plunge, a beat of quiet, then the water heaving up in one great gout
            let mut b = buffer(2.4);
            tone(&mut b, 0.0, 0.14, 240.0, 100.0, 0.5, 0.004, 24.0);
            rumble(&mut b, 0.0, 0.2, 1800.0, 600.0, 0.3, 0.008, 18.0, seed);
            tone(&mut b, 0.42, 0.7, 84.0, 34.0, 0.9, 0.012, 5.5);
            rumble(&mut b, 0.42, 0.9, 1100.0, 200.0, 0.7, 0.03, 4.2, seed + 1);
            rumble(&mut b, 0.62, 1.6, 3600.0, 800.0, 0.34, 0.25, 2.5, seed + 2);
            for _ in 0..30 {
                let at = 0.9 + r.u() * 1.2;
                let f = 480.0 + r.u() * 1200.0;
                tone(&mut b, at, 0.05, f, f * 1.5, 0.045 * (2.3 - at).max(0.1), 0.004, 75.0);
            }
            room(&mut b, 0.45, 0.72);
            finish(&mut b, 0.54);
            b
        }
        Sfx::Splash => {
            let mut b = buffer(1.8);
            let pitch = 1.0 + (take as f32 - 1.0) * 0.12;
            tone(&mut b, 0.0, 0.28, 170.0 * pitch, 62.0, 0.75, 0.006, 13.0);
            rumble(&mut b, 0.0, 0.5, 2100.0 * pitch, 500.0, 0.6, 0.018, 7.0, seed);
            // the column of water coming back down
            rumble(&mut b, 0.22, 1.2, 3400.0, 900.0, 0.3, 0.2, 3.2, seed + 1);
            for _ in 0..34 {
                let at = 0.3 + r.u() * 1.0;
                let f = 520.0 + r.u() * 1300.0;
                tone(&mut b, at, 0.05, f, f * 1.5, 0.05 * (1.4 - at).max(0.15) * (0.4 + r.u()), 0.004, 70.0);
            }
            room(&mut b, 0.4, 0.68);
            finish(&mut b, 0.52);
            b
        }
        Sfx::Sink if take == 1 => {
            // breaking up: plates shrieking and snapping as the back goes
            let mut b = buffer(3.2);
            rumble(&mut b, 0.0, 3.0, 520.0, 80.0, 0.45, 0.3, 0.8, seed);
            tone(&mut b, 0.05, 2.6, 74.0, 36.0, 0.5, 0.4, 0.6);
            for (at, f0, f1) in [(0.1f32, 310.0f32, 168.0f32), (0.8, 190.0, 262.0), (1.5, 268.0, 122.0)] {
                tone(&mut b, at, 0.8, f0, f1, 0.14, 0.2, 2.2);
                tone(&mut b, at, 0.8, f0 * 1.52, f1 * 1.5, 0.07, 0.2, 2.6);
            }
            for k in 0..7 {
                let at = 0.25 + r.u() * 2.0;
                rumble(&mut b, at, 0.09, 4200.0, 700.0, 0.4 * (1.0 - at / 3.2), 0.001, 40.0, seed + 10 + k);
                tone(&mut b, at, 0.3, 240.0 + r.u() * 300.0, 150.0, 0.12, 0.002, 14.0);
            }
            room(&mut b, 0.6, 0.78);
            finish(&mut b, 0.56);
            b
        }
        Sfx::Sink if take == 2 => {
            // going down fast: a great rush of air and boiling water
            let mut b = buffer(3.0);
            rumble(&mut b, 0.0, 2.8, 1600.0, 120.0, 0.55, 0.15, 1.1, seed);
            tone(&mut b, 0.0, 2.2, 110.0, 30.0, 0.5, 0.2, 0.9);
            for _ in 0..150 {
                let at = 0.1 + r.u() * 2.5;
                let f = 120.0 + r.u() * 560.0;
                tone(&mut b, at, 0.06, f, f * 2.3, 0.11 * (1.0 - at / 3.0) * (0.3 + r.u()), 0.008, 42.0);
            }
            room(&mut b, 0.5, 0.74);
            finish(&mut b, 0.55);
            b
        }
        Sfx::Sink if take == 3 => {
            // already deep: muffled crunches as the compartments give way, further each time
            let mut b = buffer(3.4);
            rumble(&mut b, 0.0, 3.3, 300.0, 70.0, 0.42, 0.5, 0.6, seed);
            tone(&mut b, 0.0, 3.0, 58.0, 30.0, 0.4, 0.6, 0.4);
            for (k, at) in [0.35f32, 1.05, 1.62, 2.4].iter().enumerate() {
                let far = 1.0 - k as f32 * 0.2;
                tone(&mut b, *at, 0.7, 76.0 * far, 28.0, 0.8 * far, 0.008, 6.0);
                rumble(&mut b, *at, 0.5, 900.0 * far, 110.0, 0.55 * far, 0.005, 8.0, seed + 1 + k as u32);
                tone(&mut b, at + 0.05, 0.6, 310.0 * far, 190.0 * far, 0.07 * far, 0.05, 4.0);
            }
            room(&mut b, 0.75, 0.82);
            finish(&mut b, 0.55);
            b
        }
        Sfx::Sink if take == 4 => {
            // rolling over: a long complaint from the keel and loose gear tumbling
            let mut b = buffer(3.4);
            for (at, f0, f1, amp) in [(0.0f32, 82.0f32, 118.0f32, 0.42f32), (1.1, 124.0, 66.0, 0.4), (2.1, 74.0, 42.0, 0.36)] {
                for (h, part) in [(1.0f32, 1.0f32), (2.01, 0.4), (3.03, 0.18)] {
                    tone(&mut b, at, 1.25, f0 * h, f1 * h, amp * part, 0.35, 1.0);
                }
            }
            rumble(&mut b, 0.0, 3.2, 360.0, 90.0, 0.3, 0.4, 0.7, seed);
            for k in 0..16 {
                let at = 0.4 + r.u() * 2.3;
                let f = 160.0 + r.u() * 520.0;
                let level = 0.16 * (1.0 - at / 3.4) * (0.4 + r.u());
                tone(&mut b, at, 0.22, f, f * 0.93, level, 0.002, 18.0);
                rumble(&mut b, at, 0.06, 2200.0, 600.0, level, 0.001, 55.0, seed + 5 + k);
            }
            room(&mut b, 0.6, 0.78);
            finish(&mut b, 0.55);
            b
        }
        Sfx::Sink => {
            // the hull groaning as she goes, with air bubbling out
            let mut b = buffer(3.2);
            tone(&mut b, 0.0, 2.4, 96.0, 44.0, 0.55, 0.35, 0.7);
            tone(&mut b, 0.1, 2.2, 143.0, 63.0, 0.22, 0.5, 0.9);
            tone(&mut b, 0.55, 1.2, 232.0, 168.0, 0.09, 0.3, 1.8);
            rumble(&mut b, 0.0, 3.0, 420.0, 90.0, 0.35, 0.4, 0.8, seed);
            for _ in 0..70 {
                let at = 0.35 + r.u() * 2.4;
                let f = 150.0 + r.u() * 420.0;
                tone(&mut b, at, 0.07, f, f * 2.1, 0.12 * (1.0 - at / 3.2) * (0.3 + r.u()), 0.012, 36.0);
            }
            room(&mut b, 0.55, 0.76);
            finish(&mut b, 0.55);
            b
        }
        Sfx::Ready => {
            let mut b = buffer(0.9);
            for (at, f) in [(0.0, 523.25), (0.13, 783.99)] {
                tone(&mut b, at, 0.65, f, f, 0.8, 0.025, 6.0);
                tone(&mut b, at, 0.4, f * 2.0, f * 2.0, 0.12, 0.02, 10.0);
            }
            room(&mut b, 0.35, 0.7);
            finish(&mut b, 0.17);
            b
        }
        Sfx::Sonar if take == 2 => {
            // two quick pulses and their echoes
            let mut b = buffer(2.2);
            for (at, amp) in [(0.0f32, 1.0f32), (0.2, 0.85), (0.8, 0.22), (1.0, 0.18)] {
                tone(&mut b, at, 0.5, 1320.0, 1295.0, amp, 0.008, 8.5);
            }
            room(&mut b, 0.7, 0.8);
            finish(&mut b, 0.25);
            b
        }
        Sfx::Sonar if take == 3 => {
            // a long, deep sweep with a far return
            let mut b = buffer(2.8);
            tone(&mut b, 0.0, 1.8, 690.0, 668.0, 1.0, 0.03, 2.4);
            tone(&mut b, 0.0, 1.2, 1380.0, 1336.0, 0.12, 0.03, 4.0);
            tone(&mut b, 1.15, 1.4, 676.0, 660.0, 0.2, 0.08, 3.0);
            room(&mut b, 0.8, 0.83);
            finish(&mut b, 0.27);
            b
        }
        Sfx::Sonar => {
            let mut b = buffer(2.2);
            let p = if take == 0 { 1.0 } else { 0.84 };
            tone(&mut b, 0.0, 1.2, 1175.0 * p, 1150.0 * p, 1.0, 0.008, 4.2);
            tone(&mut b, 0.55, 0.9, 1168.0 * p, 1145.0 * p, 0.28, 0.03, 5.0);
            room(&mut b, 0.7, 0.8);
            finish(&mut b, 0.27);
            b
        }
        Sfx::Win if take == 1 => {
            // a brass call: short, short, long
            let mut b = buffer(2.6);
            for (at, dur, f) in [(0.0f32, 0.2f32, 392.0f32), (0.22, 0.2, 392.0), (0.44, 1.6, 523.25), (0.44, 1.6, 659.25), (0.44, 1.6, 783.99)] {
                for (h, part) in [(1.0f32, 0.42f32), (2.0, 0.17), (3.0, 0.08), (4.0, 0.03)] {
                    tone(&mut b, at, dur, f * h, f * h, part, 0.045, if dur < 0.5 { 4.0 } else { 1.7 });
                }
            }
            room(&mut b, 0.5, 0.76);
            finish(&mut b, 0.33);
            b
        }
        Sfx::Win if take == 2 => {
            // ship's bells climbing
            let mut b = buffer(2.8);
            for (i, f) in [523.25f32, 659.25, 783.99, 1046.5, 1318.5].iter().enumerate() {
                let at = i as f32 * 0.13;
                tone(&mut b, at, 1.9, *f, *f, 0.45, 0.004, 2.4);
                tone(&mut b, at, 0.9, f * 2.76, f * 2.76, 0.09, 0.002, 6.0);
                tone(&mut b, at, 1.6, f * 1.003, f * 1.003, 0.2, 0.006, 2.8);
            }
            room(&mut b, 0.55, 0.78);
            finish(&mut b, 0.3);
            b
        }
        Sfx::Win => {
            let mut b = buffer(2.4);
            for (i, f) in [261.63, 329.63, 392.0, 523.25].iter().enumerate() {
                let at = i as f32 * 0.17;
                tone(&mut b, at, 1.6, *f, *f, 0.5, 0.035, 2.2);
                tone(&mut b, at, 1.0, f * 2.0, f * 2.0, 0.1, 0.04, 4.0);
                tone(&mut b, at, 1.4, f * 1.004, f * 1.004, 0.25, 0.06, 2.4);
            }
            room(&mut b, 0.5, 0.76);
            finish(&mut b, 0.34);
            b
        }
        Sfx::Lose if take == 1 => {
            // a fog horn sounding twice and dying away
            let mut b = buffer(3.2);
            for (at, dur, amp) in [(0.0f32, 1.1f32, 1.0f32), (1.25, 1.7, 0.8)] {
                for (h, part) in [(1.0f32, 0.5f32), (2.0, 0.26), (3.0, 0.13), (4.0, 0.05)] {
                    tone(&mut b, at, dur, 98.0 * h, 95.0 * h, part * amp, 0.12, 0.8);
                    tone(&mut b, at, dur, 98.7 * h, 95.7 * h, part * amp * 0.5, 0.14, 0.8);
                }
            }
            room(&mut b, 0.6, 0.8);
            finish(&mut b, 0.28);
            b
        }
        Sfx::Lose if take == 2 => {
            // a single bell tolled three times
            let mut b = buffer(3.4);
            for (i, amp) in [1.0f32, 0.8, 0.65].iter().enumerate() {
                let at = i as f32 * 0.8;
                for (f, part, decay) in [(174.6f32, 0.5f32, 1.6f32), (349.2, 0.28, 2.2), (415.3, 0.18, 2.8), (587.3, 0.07, 4.0)] {
                    tone(&mut b, at, 1.8, f, f * 0.998, part * amp, 0.006, decay);
                }
            }
            room(&mut b, 0.6, 0.8);
            finish(&mut b, 0.3);
            b
        }
        Sfx::Lose => {
            let mut b = buffer(2.8);
            for (i, f) in [329.63, 293.66, 261.63, 220.0].iter().enumerate() {
                let at = i as f32 * 0.34;
                tone(&mut b, at, 1.3, *f, f * 0.985, 0.55, 0.06, 2.4);
                tone(&mut b, at, 1.3, f * 0.5, f * 0.493, 0.3, 0.08, 2.2);
            }
            room(&mut b, 0.55, 0.76);
            finish(&mut b, 0.3);
            b
        }
    }
}

fn to_wav(samples: &[f32]) -> Vec<u8> {
    let n = samples.len() as u32;
    let mut v = Vec::with_capacity(44 + samples.len() * 2);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + n * 2).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&(SR as u32).to_le_bytes());
    v.extend_from_slice(&(SR as u32 * 2).to_le_bytes());
    v.extend_from_slice(&2u16.to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&(n * 2).to_le_bytes());
    for s in samples {
        v.extend_from_slice(&((s.clamp(-1.0, 1.0) * 31_000.0) as i16).to_le_bytes());
    }
    v
}

pub struct Audio {
    sounds: HashMap<Sfx, Vec<Sound>>,
    pub enabled: bool,
    started: bool,
    /// The take of each sound heard last, so the next one is different.
    last: RefCell<HashMap<Sfx, usize>>,
    /// Takes finished by the loader and not yet picked up.
    made: Arc<Mutex<Vec<(Sfx, Sound)>>>,
    loader: Option<Coroutine<()>>,
}

impl Audio {
    pub fn new(enabled: bool) -> Self {
        Self { sounds: HashMap::new(), enabled, started: false, last: Default::default(), made: Default::default(), loader: None }
    }

    /// Call after the first user gesture (browsers gate audio on it). Sounds are made one a
    /// frame on a coroutine so the game keeps rendering while they load: one take of every
    /// sound first, then the variations.
    pub fn start_loading(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        let made = self.made.clone();
        self.loader = Some(start_coroutine(async move {
            let rounds = ALL.iter().map(|s| takes(*s)).max().unwrap_or(1);
            for take in 0..rounds {
                for sfx in ALL.into_iter().filter(|s| take < takes(*s)) {
                    if let Ok(s) = load_sound_from_bytes(&to_wav(&synth(sfx, take))).await {
                        if let Ok(mut made) = made.lock() {
                            made.push((sfx, s));
                        }
                    }
                    next_frame().await;
                }
            }
        }));
    }

    /// Call every frame: picks up finished takes.
    pub fn pump(&mut self) {
        for (sfx, sound) in self.made.lock().map(|mut m| std::mem::take(&mut *m)).unwrap_or_default() {
            self.sounds.entry(sfx).or_default().push(sound);
        }
        if self.loader.as_ref().is_some_and(|c| c.is_done()) {
            self.loader = None;
        }
    }

    pub fn play(&self, sfx: Sfx) {
        if !self.enabled {
            return;
        }
        if let Some(set) = self.sounds.get(&sfx).filter(|s| !s.is_empty()) {
            let mut last = self.last.borrow_mut();
            let pick = match last.get(&sfx) {
                // step on by 1..len-1 from the previous take
                Some(&was) if set.len() > 1 => (was + 1 + gen_range(0, set.len() as i32 - 1) as usize % (set.len() - 1)) % set.len(),
                _ => gen_range(0, set.len() as i32) as usize % set.len(),
            };
            last.insert(sfx, pick);
            let s = &set[pick];
            play_sound(s, PlaySoundParams { looped: false, volume: gen_range(0.86, 0.98) });
        }
    }

    pub fn set_enabled(&mut self, on: bool) {
        self.enabled = on;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RMS of the loudest stretch of half a second (or of the whole, if shorter).
    fn loudness(b: &[f32]) -> f32 {
        let n = ((SR * 0.5) as usize).min(b.len());
        b.windows(n).step_by(800).map(|w| (w.iter().map(|x| x * x).sum::<f32>() / n as f32).sqrt()).fold(0.0, f32::max)
    }

    #[test]
    fn every_take_is_audible_and_different() {
        for sfx in ALL {
            let mut made: Vec<Vec<f32>> = vec![];
            for take in 0..takes(sfx) {
                let b = synth(sfx, take);
                assert!(b.iter().all(|x| x.is_finite() && x.abs() <= 1.0), "{sfx:?} {take} out of range");
                assert!(b.iter().fold(0.0f32, |m, x| m.max(x.abs())) > 0.1, "{sfx:?} {take} silent");
                assert!(!made.contains(&b), "{sfx:?} {take} repeats an earlier take");
                // no click as it starts or stops
                assert!(b[0].abs() < 0.03 && b[b.len() - 1].abs() < 0.01, "{sfx:?} {take} clicks");
                // about as loud as the first take, judged over its loudest half second
                let (this, first) = (loudness(&b), loudness(made.first().unwrap_or(&b)));
                println!("{sfx:?} {take}: {:.2}s loudness {:.2}", b.len() as f32 / SR, this / first);
                assert!((0.4..2.0).contains(&(this / first)), "{sfx:?} {take} is {:.2} of take 0", this / first);
                made.push(b);
            }
        }
    }
}

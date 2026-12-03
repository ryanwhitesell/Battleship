//! All audio is synthesised at start-up: no asset files to ship, load or license.
//! Sounds are built from filtered noise and soft tones, then given a short room tail.

use macroquad::audio::{load_sound_from_bytes, play_sound, PlaySoundParams, Sound};
use macroquad::experimental::coroutines::{start_coroutine, Coroutine};
use macroquad::window::next_frame;
use macroquad::rand::gen_range;
use std::collections::HashMap;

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
        Sfx::Boom | Sfx::Splash => 3,
        Sfx::Launch => 2,
        _ => 1,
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
            tone(&mut b, 0.0, 0.08, 520.0, 440.0, 1.0, 0.005, 55.0);
            finish(&mut b, 0.16);
            b
        }
        Sfx::Peg => {
            let mut b = buffer(0.12);
            tone(&mut b, 0.0, 0.1, 330.0, 280.0, 1.0, 0.002, 55.0);
            tone(&mut b, 0.0, 0.06, 780.0, 720.0, 0.35, 0.001, 90.0);
            rumble(&mut b, 0.0, 0.04, 2200.0, 900.0, 0.25, 0.001, 90.0, seed);
            finish(&mut b, 0.22);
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
        Sfx::Whistle => {
            // not a cartoon whistle: air rushing past, swelling then dropping away
            let mut b = buffer(1.35);
            rumble(&mut b, 0.0, 1.35, 1900.0, 420.0, 0.6, 0.75, 0.6, seed);
            tone(&mut b, 0.25, 1.05, 880.0, 360.0, 0.035, 0.5, 0.8);
            finish(&mut b, 0.17);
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
        Sfx::Sonar => {
            let mut b = buffer(2.2);
            tone(&mut b, 0.0, 1.2, 1175.0, 1150.0, 1.0, 0.008, 4.2);
            tone(&mut b, 0.55, 0.9, 1168.0, 1145.0, 0.28, 0.03, 5.0);
            room(&mut b, 0.7, 0.8);
            finish(&mut b, 0.27);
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
    loader: Option<Coroutine<Vec<(Sfx, Vec<Sound>)>>>,
}

impl Audio {
    pub fn new(enabled: bool) -> Self {
        Self { sounds: HashMap::new(), enabled, started: false, loader: None }
    }

    /// Call after the first user gesture (browsers gate audio on it). Sounds are made one a
    /// frame on a coroutine so the game keeps rendering while they load.
    pub fn start_loading(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        self.loader = Some(start_coroutine(async {
            let mut out = vec![];
            for sfx in ALL {
                let mut set = vec![];
                for take in 0..takes(sfx) {
                    if let Ok(s) = load_sound_from_bytes(&to_wav(&synth(sfx, take))).await {
                        set.push(s);
                    }
                    next_frame().await;
                }
                out.push((sfx, set));
            }
            out
        }));
    }

    /// Call every frame: picks up finished loads.
    pub fn pump(&mut self) {
        let done = self.loader.as_ref().map(|c| c.is_done()).unwrap_or(false);
        if done {
            if let Some(sets) = self.loader.take().and_then(|c| c.retrieve()) {
                self.sounds.extend(sets);
            }
        }
    }

    pub fn play(&self, sfx: Sfx) {
        if !self.enabled {
            return;
        }
        if let Some(set) = self.sounds.get(&sfx).filter(|s| !s.is_empty()) {
            let s = &set[gen_range(0, set.len() as i32) as usize % set.len()];
            play_sound(s, PlaySoundParams { looped: false, volume: gen_range(0.86, 0.98) });
        }
    }

    pub fn set_enabled(&mut self, on: bool) {
        self.enabled = on;
    }
}

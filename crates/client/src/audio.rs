//! All audio is synthesised at start-up: no asset files to ship, load or license.
//! A sea-shanty-flavoured chiptune loop plus a handful of effects.

use macroquad::audio::{load_sound_from_bytes, play_sound, stop_sound, PlaySoundParams, Sound};
use macroquad::experimental::coroutines::{start_coroutine, Coroutine};
use std::collections::HashMap;

const SR: f32 = 22_050.0;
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
    Win,
    Lose,
}

#[derive(Clone, Copy)]
enum Wave {
    Sine,
    Tri,
    Square,
}

fn osc(w: Wave, phase: f32) -> f32 {
    match w {
        Wave::Sine => (phase * TAU).sin(),
        Wave::Tri => 4.0 * (phase.fract() - 0.5).abs() - 1.0,
        Wave::Square => {
            if phase.fract() < 0.5 {
                0.55
            } else {
                -0.55
            }
        }
    }
}

struct Lcg(u32);
impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0 >> 8
    }
    fn f(&mut self) -> f32 {
        (self.next() & 0xFFFF) as f32 / 32768.0 - 1.0
    }
}

fn midi(n: f32) -> f32 {
    440.0 * 2f32.powf((n - 69.0) / 12.0)
}

#[allow(clippy::too_many_arguments)]
fn note(buf: &mut Vec<f32>, start: f32, dur: f32, freq: f32, amp: f32, w: Wave, attack: f32, decay: f32) {
    let n0 = (start * SR) as usize;
    let n = (dur * SR) as usize;
    if buf.len() < n0 + n {
        buf.resize(n0 + n, 0.0);
    }
    for i in 0..n {
        let t = i as f32 / SR;
        let env = (t / attack.max(0.001)).min(1.0) * (-decay * t).exp() * ((dur - t) / 0.03).clamp(0.0, 1.0);
        buf[n0 + i] += osc(w, freq * t) * amp * env;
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
        v.extend_from_slice(&((s.clamp(-1.0, 1.0) * 30_000.0) as i16).to_le_bytes());
    }
    v
}

fn sweep(buf: &mut Vec<f32>, secs: f32, f0: f32, f1: f32, amp: f32, tremolo: f32) {
    let n = (secs * SR) as usize;
    let mut ph = 0.0;
    for i in 0..n {
        let t = i as f32 / n as f32;
        let f = f0 + (f1 - f0) * t;
        ph += f / SR;
        let env = (t * 8.0).min(1.0) * (1.0 - t).powf(0.6);
        let vib = 1.0 + tremolo * (t * secs * 40.0).sin();
        buf.push((ph * TAU).sin() * amp * env * vib);
    }
}

fn noise(buf: &mut Vec<f32>, secs: f32, amp: f32, decay: f32, lp: f32, seed: u32) {
    let n = (secs * SR) as usize;
    let mut r = Lcg(seed);
    let mut y = 0.0;
    for i in 0..n {
        let t = i as f32 / SR;
        y += (r.f() - y) * lp;
        buf.push(y * amp * (-decay * t).exp());
    }
}

fn mix(a: &mut Vec<f32>, b: &[f32]) {
    if a.len() < b.len() {
        a.resize(b.len(), 0.0);
    }
    for (i, s) in b.iter().enumerate() {
        a[i] += s;
    }
}

fn synth(sfx: Sfx) -> Vec<f32> {
    let mut b = vec![];
    match sfx {
        Sfx::Tap => note(&mut b, 0.0, 0.06, 660.0, 0.35, Wave::Tri, 0.002, 30.0),
        Sfx::Peg => {
            note(&mut b, 0.0, 0.07, 520.0, 0.4, Wave::Tri, 0.001, 45.0);
            note(&mut b, 0.0, 0.05, 1040.0, 0.15, Wave::Sine, 0.001, 60.0);
        }
        Sfx::Launch => {
            noise(&mut b, 0.35, 0.8, 9.0, 0.35, 5);
            let mut t = vec![];
            sweep(&mut t, 0.3, 150.0, 55.0, 0.9, 0.0);
            mix(&mut b, &t);
        }
        Sfx::Whistle => sweep(&mut b, 1.4, 1500.0, 520.0, 0.16, 0.04),
        Sfx::Boom => {
            noise(&mut b, 1.0, 1.0, 4.2, 0.28, 11);
            let mut t = vec![];
            sweep(&mut t, 0.9, 90.0, 28.0, 1.0, 0.0);
            mix(&mut b, &t);
        }
        Sfx::Splash => {
            noise(&mut b, 0.6, 0.7, 6.5, 0.7, 23);
            let mut t = vec![];
            noise(&mut t, 0.25, 0.25, 12.0, 0.15, 99);
            mix(&mut b, &t);
        }
        Sfx::Sink => {
            sweep(&mut b, 1.6, 420.0, 70.0, 0.4, 0.15);
            let mut t = vec![];
            noise(&mut t, 1.6, 0.35, 2.2, 0.1, 31);
            mix(&mut b, &t);
        }
        Sfx::Ready => {
            note(&mut b, 0.0, 0.18, midi(76.0), 0.3, Wave::Sine, 0.005, 6.0);
            note(&mut b, 0.12, 0.3, midi(83.0), 0.3, Wave::Sine, 0.005, 5.0);
        }
        Sfx::Win => {
            for (i, m) in [64.0, 68.0, 71.0, 76.0, 71.0, 76.0].iter().enumerate() {
                note(&mut b, i as f32 * 0.14, 0.4, midi(*m), 0.25, Wave::Square, 0.005, 4.0);
            }
        }
        Sfx::Lose => {
            for (i, m) in [64.0, 62.0, 60.0, 57.0].iter().enumerate() {
                note(&mut b, i as f32 * 0.28, 0.6, midi(*m), 0.28, Wave::Tri, 0.01, 2.5);
            }
        }
    }
    b
}

pub struct Audio {
    sounds: HashMap<Sfx, Sound>,
    pub enabled: bool,
    started: bool,
    loader: Option<Coroutine<Vec<(Sfx, Sound)>>>,
}

impl Audio {
    pub fn new(enabled: bool) -> Self {
        Self { sounds: HashMap::new(), enabled, started: false, loader: None }
    }

    /// Call after the first user gesture (browsers gate audio on it). Decoding
    /// runs on a coroutine so the game keeps rendering while it loads.
    pub fn start_loading(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        self.loader = Some(start_coroutine(async {
            let mut out = vec![];
            for sfx in [
                Sfx::Tap,
                Sfx::Launch,
                Sfx::Whistle,
                Sfx::Boom,
                Sfx::Splash,
                Sfx::Peg,
                Sfx::Sink,
                Sfx::Ready,
                Sfx::Win,
                Sfx::Lose,
            ] {
                if let Ok(s) = load_sound_from_bytes(&to_wav(&synth(sfx))).await {
                    out.push((sfx, s));
                }
            }
            out
        }));
    }

    /// Call every frame: picks up finished loads.
    pub fn pump(&mut self) {
        let done = self.loader.as_ref().map(|c| c.is_done()).unwrap_or(false);
        if done {
            if let Some(sfx) = self.loader.take().and_then(|c| c.retrieve()) {
                self.sounds.extend(sfx);
            }
        }
    }

    pub fn play(&self, sfx: Sfx) {
        if !self.enabled {
            return;
        }
        if let Some(s) = self.sounds.get(&sfx) {
            let volume = match sfx {
                Sfx::Whistle => 0.5,
                Sfx::Boom | Sfx::Launch => 0.9,
                _ => 0.7,
            };
            play_sound(s, PlaySoundParams { looped: false, volume });
        }
    }

    pub fn set_enabled(&mut self, on: bool) {
        self.enabled = on;
    }
}

//! Colour schemes for the board-game console. Every moulded-shell colour is authored in navy and
//! re-cast into the chosen scheme by [`shell`].

use crate::world3d::rgb;
use macroquad::prelude::*;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A board skin: the navy shell re-cast to `base`, with matching water and projector light.
struct Board {
    name: &'static str,
    base: (f32, f32, f32),
    deep: (u8, u8, u8),
    shallow: (u8, u8, u8),
    light: (u8, u8, u8),
}

const BOARDS: [Board; 8] = [
    Board { name: "NAVY", base: (22.0, 32.0, 58.0), deep: (2, 24, 42), shallow: (14, 104, 122), light: (87, 219, 255) },
    Board { name: "GUNMETAL", base: (40.0, 43.0, 49.0), deep: (8, 18, 28), shallow: (46, 82, 104), light: (190, 225, 255) },
    Board { name: "OLIVE", base: (48.0, 57.0, 31.0), deep: (6, 28, 24), shallow: (42, 104, 76), light: (150, 255, 140) },
    Board { name: "CRIMSON", base: (82.0, 23.0, 25.0), deep: (16, 12, 40), shallow: (74, 54, 118), light: (255, 130, 120) },
    Board { name: "DESERT", base: (112.0, 86.0, 52.0), deep: (4, 52, 66), shallow: (38, 160, 150), light: (255, 228, 140) },
    Board { name: "WALNUT", base: (74.0, 40.0, 20.0), deep: (3, 22, 36), shallow: (18, 92, 112), light: (255, 192, 100) },
    Board { name: "ARCTIC", base: (96.0, 116.0, 136.0), deep: (22, 58, 84), shallow: (112, 178, 202), light: (240, 252, 255) },
    Board { name: "STEALTH", base: (17.0, 18.0, 21.0), deep: (0, 4, 8), shallow: (4, 34, 36), light: (40, 255, 170) },
];

/// Paint jobs for the fleet. Index 0 keeps each board style's own look.
pub const SHIP_SKINS: [&str; 8] = ["CLASSIC", "DAZZLE", "JUNGLE", "DESERT", "ARCTIC", "STEALTH", "GOLD", "CORSAIR"];

static SHIP: AtomicUsize = AtomicUsize::new(0);

pub fn set_ship(i: usize) {
    SHIP.store(i % SHIP_SKINS.len(), Ordering::Relaxed);
}

pub fn ship() -> usize {
    SHIP.load(Ordering::Relaxed)
}

#[derive(Clone, Copy)]
pub struct Paint {
    pub hull: Color,
    pub deck: Color,
    pub accent: Color,
    /// Superstructure and guns.
    pub works: Color,
    /// Two camouflage colours laid over the hull.
    pub patch: Color,
    pub blot: Color,
    /// 0 plain, 1 slanted dazzle bands, 2 blotches, 3 planks.
    pub pattern: u8,
}

/// The chosen ship paint, or `None` for the classic look.
pub fn ship_paint() -> Option<Paint> {
    let p = |hull, deck, accent, works, patch, blot, pattern| Some(Paint { hull, deck, accent, works, patch, blot, pattern });
    match ship() {
        1 => p(rgb(206, 210, 214), rgb(92, 100, 112), rgb(30, 34, 44), rgb(168, 176, 188), rgb(30, 38, 54), rgb(74, 122, 170), 1),
        2 => p(rgb(96, 116, 66), rgb(112, 104, 66), rgb(190, 150, 60), rgb(116, 130, 84), rgb(50, 70, 38), rgb(112, 80, 46), 2),
        3 => p(rgb(212, 180, 122), rgb(176, 142, 94), rgb(170, 70, 40), rgb(222, 196, 144), rgb(160, 114, 68), rgb(236, 214, 168), 2),
        4 => p(rgb(232, 240, 246), rgb(176, 194, 210), rgb(40, 130, 200), rgb(220, 232, 242), rgb(150, 182, 208), rgb(104, 138, 170), 2),
        5 => p(rgb(34, 36, 42), rgb(22, 24, 30), rgb(0, 230, 220), rgb(48, 52, 62), rgb(20, 22, 28), rgb(52, 56, 68), 1),
        6 => p(rgb(226, 178, 62), rgb(112, 30, 30), rgb(255, 240, 180), rgb(240, 202, 96), rgb(196, 142, 38), rgb(255, 224, 130), 2),
        7 => p(rgb(112, 70, 38), rgb(164, 116, 70), rgb(186, 32, 30), rgb(70, 46, 30), rgb(78, 46, 24), rgb(140, 92, 50), 3),
        _ => None,
    }
}

static CURRENT: AtomicUsize = AtomicUsize::new(0);

pub fn set(i: usize) {
    CURRENT.store(i % BOARDS.len(), Ordering::Relaxed);
}

pub fn get() -> usize {
    CURRENT.load(Ordering::Relaxed)
}

pub fn name() -> &'static str {
    BOARDS[get()].name
}

/// A shell colour given as its navy original.
pub fn shell(r: u8, g: u8, b: u8) -> Color {
    let i = get();
    if i == 0 {
        return rgb(r, g, b);
    }
    let lum = |r: f32, g: f32, b: f32| 0.3 * r + 0.59 * g + 0.11 * b;
    let k = lum(r as f32, g as f32, b as f32) / lum(22.0, 32.0, 58.0);
    let base = BOARDS[i].base;
    // past a couple of stops brighter, drift toward a pale tint instead of oversaturating
    let wash = ((k - 1.8) / 3.0).clamp(0.0, 0.6);
    let grey = k * 32.0;
    let ch = |c: f32| ((c * k) * (1.0 - wash) + grey * wash).clamp(0.0, 255.0) / 255.0;
    Color::new(ch(base.0), ch(base.1), ch(base.2), 1.0)
}

#[derive(Clone, Copy)]
pub struct Tape {
    pub top: Color,
    pub bottom: Color,
    pub edge: Color,
    pub ink: Color,
    pub accent: Color,
}

/// The measuring tape moulded to match the console.
pub fn console_tape() -> Tape {
    Tape { top: shell(66, 92, 150), bottom: shell(32, 48, 90), edge: shell(140, 170, 220), ink: rgb(240, 238, 226), accent: rgb(255, 196, 72) }
}

/// The tape on the open-sea boards: blue with the navy skin, otherwise matching the chosen skin.
pub fn sea_tape() -> Tape {
    if get() != 0 {
        return console_tape();
    }
    Tape { top: rgb(78, 164, 248), bottom: rgb(24, 92, 198), edge: rgb(186, 228, 255), ink: rgb(255, 255, 255), accent: rgb(255, 230, 120) }
}

/// Water body colours for the chosen board skin: deep and shallow.
pub fn water() -> (Color, Color) {
    let b = &BOARDS[get()];
    (rgb(b.deep.0, b.deep.1, b.deep.2), rgb(b.shallow.0, b.shallow.1, b.shallow.2))
}

/// Colour of the projected grid.
pub fn light() -> Color {
    let b = &BOARDS[get()];
    rgb(b.light.0, b.light.1, b.light.2)
}

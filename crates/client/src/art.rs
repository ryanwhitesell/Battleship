//! Procedural art: ships, classic red/white pegs, bombs and particle effects.

use crate::ui::*;
use battleship_core::{Orient, ShipKind};
use macroquad::prelude::*;
use macroquad::rand::gen_range;

fn fan(points: &[Vec2], col: Color) {
    let mut c = Vec2::ZERO;
    for p in points {
        c += *p;
    }
    c /= points.len() as f32;
    for i in 0..points.len() {
        let a = points[i];
        let b = points[(i + 1) % points.len()];
        draw_triangle(c, a, b, col);
    }
}

/// Top-down ship. `o` = top-left pixel of the ship's first cell, bow points
/// right (horizontal) or down (vertical).
#[allow(clippy::too_many_arguments)]
pub fn draw_ship(kind: ShipKind, o: Vec2, cell: f32, orient: Orient, t: f32, damage: u8, sunk: bool, a: f32) {
    let n = kind.len() as f32;
    let len = cell * n;
    let w = cell * match kind {
        ShipKind::Carrier => 0.86,
        ShipKind::Battleship | ShipKind::Dreadnought => 0.80,
        ShipKind::Cruiser => 0.70,
        ShipKind::Submarine => 0.62,
        ShipKind::Destroyer | ShipKind::Patrol | ShipKind::Tug => 0.60,
    };
    let half = cell / 2.0;
    let bob = if sunk { 0.0 } else { (t * 1.6 + o.x * 0.05 + o.y * 0.03).sin() * cell * 0.02 };
    let tf = |lx: f32, ly: f32| -> Vec2 {
        match orient {
            Orient::H => o + vec2(lx, half + ly + bob),
            Orient::V => o + vec2(half - ly + bob, lx),
        }
    };
    let shade = if sunk { 0.45 } else { 1.0 };
    let alpha_all = if sunk { 0.85 * a } else { a };
    let col = |r: u8, g: u8, b: u8| -> Color {
        Color::new(r as f32 / 255.0 * shade, g as f32 / 255.0 * shade, b as f32 / 255.0 * shade, alpha_all)
    };
    let s = cell * 0.06;
    let bl = (len * 0.30).min(cell * 1.15);

    // drop shadow
    let shadow = [
        tf(s, -w * 0.5 + cell * 0.06),
        tf(len - bl, -w * 0.5 + cell * 0.06),
        tf(len, cell * 0.06),
        tf(len - bl, w * 0.5 + cell * 0.06),
        tf(s, w * 0.5 + cell * 0.06),
    ];
    fan(&shadow, Color::new(0.0, 0.0, 0.0, 0.25 * a));

    if kind == ShipKind::Submarine {
        let mut hull = vec![];
        for i in 0..16 {
            let u = i as f32 / 16.0 * std::f32::consts::TAU;
            hull.push(tf(len * 0.5 + u.cos() * (len * 0.5 - cell * 0.04), u.sin() * w * 0.5));
        }
        fan(&hull, col(30, 40, 52));
        let mut inner = vec![];
        for i in 0..16 {
            let u = i as f32 / 16.0 * std::f32::consts::TAU;
            inner.push(tf(len * 0.5 + u.cos() * (len * 0.5 - cell * 0.14), u.sin() * w * 0.36));
        }
        fan(&inner, col(70, 88, 104));
        let tw = tf(len * 0.42, 0.0);
        draw_circle(tw.x, tw.y, cell * 0.17, col(45, 58, 72));
        draw_circle(tw.x, tw.y, cell * 0.10, col(95, 112, 128));
    } else {
        let hull = [
            tf(s, -w * 0.38),
            tf(s + cell * 0.14, -w * 0.5),
            tf(len - bl, -w * 0.5),
            tf(len - cell * 0.02, 0.0),
            tf(len - bl, w * 0.5),
            tf(s + cell * 0.14, w * 0.5),
            tf(s, w * 0.38),
        ];
        fan(&hull, col(46, 56, 68));
        let k = 0.80;
        let deck: Vec<Vec2> = hull
            .iter()
            .map(|p| {
                let c = tf(len * 0.5, 0.0);
                c + (*p - c) * k
            })
            .collect();
        let deck_col = match kind {
            ShipKind::Carrier => col(124, 134, 142),
            ShipKind::Battleship | ShipKind::Dreadnought => col(138, 146, 152),
            _ => col(150, 158, 164),
        };
        fan(&deck, deck_col);

        let turret = |lx: f32, r: f32, barrels: f32| {
            let c = tf(lx, 0.0);
            let b = tf(lx + cell * barrels, 0.0);
            draw_line(c.x, c.y, b.x, b.y, cell * 0.07, col(40, 46, 54));
            draw_circle(c.x, c.y, r, col(88, 96, 106));
            draw_circle(c.x, c.y, r * 0.55, col(110, 118, 128));
        };
        let boxy = |lx: f32, ly: f32, bw: f32, bh: f32, c: Color| {
            let p = [tf(lx, ly), tf(lx + bw, ly), tf(lx + bw, ly + bh), tf(lx, ly + bh)];
            fan(&p, c);
        };
        match kind {
            ShipKind::Carrier => {
                for i in 0..(n as i32 * 2 - 1) {
                    let a0 = tf(cell * 0.35 + i as f32 * cell * 0.5, 0.0);
                    let a1 = tf(cell * 0.35 + i as f32 * cell * 0.5 + cell * 0.26, 0.0);
                    draw_line(a0.x, a0.y, a1.x, a1.y, cell * 0.05, col(235, 235, 220));
                }
                boxy(len * 0.60, -w * 0.46, cell * 0.55, w * 0.26, col(86, 92, 100));
                boxy(len * 0.62, -w * 0.43, cell * 0.2, w * 0.2, col(190, 70, 60));
            }
            ShipKind::Battleship | ShipKind::Dreadnought => {
                turret(len * 0.24, cell * 0.2, 0.5);
                turret(len * 0.76, cell * 0.2, 0.5);
                boxy(len * 0.42, -w * 0.22, cell * 0.6, w * 0.44, col(96, 104, 114));
                boxy(len * 0.46, -w * 0.12, cell * 0.22, w * 0.24, col(190, 70, 60));
            }
            ShipKind::Cruiser => {
                turret(len * 0.78, cell * 0.17, 0.45);
                boxy(len * 0.34, -w * 0.22, cell * 0.55, w * 0.44, col(96, 104, 114));
                boxy(len * 0.12, -w * 0.14, cell * 0.2, w * 0.28, col(60, 66, 74));
            }
            ShipKind::Destroyer | ShipKind::Patrol | ShipKind::Tug => {
                turret(len * 0.74, cell * 0.15, 0.4);
                boxy(len * 0.28, -w * 0.2, cell * 0.45, w * 0.4, col(96, 104, 114));
            }
            ShipKind::Submarine => {}
        }
    }

    // wounds
    for i in 0..kind.len() {
        if damage & (1 << i) != 0 {
            let c = tf((i as f32 + 0.5) * cell, 0.0);
            let f = (t * 9.0 + i as f32 * 1.7).sin() * 0.5 + 0.5;
            draw_circle(c.x, c.y, cell * (0.26 + 0.05 * f), Color::new(0.1, 0.1, 0.1, 0.55 * a));
            draw_circle(c.x, c.y, cell * (0.18 + 0.05 * f), Color::new(1.0, 0.35, 0.05, 0.9 * a));
            draw_circle(c.x, c.y - cell * 0.03, cell * (0.09 + 0.04 * (1.0 - f)), Color::new(1.0, 0.85, 0.2, 0.95 * a));
        }
    }
}

/// Classic bridge peg seen at a slight angle: a wide-rimmed head on a shaft
/// pushed into the board. `age` = seconds since it was placed (drop + bounce).
pub fn draw_peg(c: Vec2, cell: f32, hit: bool, age: f32) {
    let fall = 0.28;
    let lift = if age < fall {
        let u = 1.0 - age / fall;
        u * u * cell * 3.2
    } else {
        let b = age - fall;
        ((b * 14.0).sin().abs()) * (-b * 7.0).exp() * cell * 0.18
    };
    let (dark, mid, light) = if hit {
        (rgb(130, 14, 14), rgb(205, 30, 30), rgb(255, 120, 110))
    } else {
        (rgb(170, 175, 182), rgb(240, 242, 245), rgb(255, 255, 255))
    };
    let base = c + vec2(0.0, cell * 0.16);
    // shadow
    draw_ellipse(base.x + cell * 0.04, base.y + cell * 0.04, cell * 0.2, cell * 0.08, 0.0, Color::new(0.0, 0.0, 0.0, 0.35 * (1.0 - lift / (cell * 3.2)).clamp(0.2, 1.0)));
    let b = base - vec2(0.0, lift);
    let shaft_h = cell * 0.36;
    let shaft_w = cell * 0.15;
    // shaft (two-tone cylinder)
    draw_rectangle(b.x - shaft_w, b.y - shaft_h, shaft_w, shaft_h, dark);
    draw_rectangle(b.x, b.y - shaft_h, shaft_w, shaft_h, mid);
    draw_ellipse(b.x, b.y, shaft_w, shaft_w * 0.45, 0.0, dark);
    // rim / head
    let top = b - vec2(0.0, shaft_h);
    let rw = cell * 0.23;
    draw_ellipse(top.x, top.y + cell * 0.05, rw, rw * 0.5, 0.0, dark);
    draw_rectangle(top.x - rw, top.y - cell * 0.04, rw * 2.0, cell * 0.09, mid);
    draw_ellipse(top.x, top.y - cell * 0.04, rw, rw * 0.5, 0.0, light);
    draw_ellipse(top.x - rw * 0.2, top.y - cell * 0.06, rw * 0.45, rw * 0.2, 0.0, Color::new(1.0, 1.0, 1.0, 0.55));
}

/// A falling bomb. `dir` is the direction of travel on screen.
pub fn draw_bomb(p: Vec2, dir: Vec2, size: f32, t: f32) {
    let ang = dir.y.atan2(dir.x);
    let f = |x: f32, y: f32| p + vec2(ang.cos() * x - ang.sin() * y, ang.sin() * x + ang.cos() * y);
    // glow
    let tail = f(-size * 1.1, 0.0);
    let flick = 0.8 + 0.2 * (t * 40.0).sin();
    draw_circle(tail.x, tail.y, size * 0.7 * flick, Color::new(1.0, 0.5, 0.1, 0.35));
    draw_circle(tail.x, tail.y, size * 0.4 * flick, Color::new(1.0, 0.85, 0.3, 0.7));
    // fins
    for sgn in [-1.0f32, 1.0] {
        draw_triangle(f(-size * 0.9, 0.0), f(-size * 1.25, sgn * size * 0.7), f(-size * 0.4, sgn * size * 0.3), rgb(150, 30, 30));
    }
    // body
    draw_ellipse(p.x, p.y, size, size * 0.46, ang, rgb(38, 42, 48));
    let nose = f(size * 0.7, 0.0);
    draw_circle(nose.x, nose.y, size * 0.3, rgb(190, 60, 40));
    let hl = f(size * 0.1, -size * 0.2);
    draw_ellipse(hl.x, hl.y, size * 0.5, size * 0.1, ang, Color::new(1.0, 1.0, 1.0, 0.35));
}

#[derive(Clone, Copy, PartialEq)]
pub enum Pk {
    Fire,
    Smoke,
    Drop,
    Spark,
}

pub struct P {
    pos: Vec2,
    vel: Vec2,
    life: f32,
    max: f32,
    size: f32,
    grow: f32,
    grav: f32,
    col: Color,
    kind: Pk,
}

pub struct Ripple {
    pos: Vec2,
    t: f32,
    dur: f32,
    r: f32,
    col: Color,
}

#[derive(Default)]
pub struct Fx {
    ps: Vec<P>,
    rs: Vec<Ripple>,
}

impl Fx {
    pub fn update(&mut self, dt: f32) {
        for p in self.ps.iter_mut() {
            p.life -= dt;
            p.vel.y += p.grav * dt;
            p.vel *= 1.0 - (1.5 * dt).min(0.9) * if p.kind == Pk::Smoke { 0.6 } else { 0.1 };
            p.pos += p.vel * dt;
            p.size += p.grow * dt;
        }
        self.ps.retain(|p| p.life > 0.0);
        for r in self.rs.iter_mut() {
            r.t += dt;
        }
        self.rs.retain(|r| r.t < r.dur);
        if self.ps.len() > 1500 {
            self.ps.drain(0..300);
        }
    }

    pub fn draw(&self) {
        for r in &self.rs {
            if r.t < 0.0 {
                continue;
            }
            let u = r.t / r.dur;
            let rad = r.r * (0.15 + 0.85 * (1.0 - (1.0 - u).powi(2)));
            draw_ellipse_lines(r.pos.x, r.pos.y, rad, rad * 0.62, 0.0, 2.5, alpha(r.col, (1.0 - u) * 0.8));
        }
        for p in &self.ps {
            let u = (p.life / p.max).clamp(0.0, 1.0);
            match p.kind {
                Pk::Fire => {
                    let c = lerp_c(Color::new(1.0, 0.95, 0.5, 1.0), p.col, 1.0 - u);
                    draw_circle(p.pos.x, p.pos.y, p.size * (0.5 + 0.5 * u), alpha(c, u));
                }
                Pk::Smoke => draw_circle(p.pos.x, p.pos.y, p.size, alpha(p.col, u * 0.5)),
                Pk::Drop => draw_circle(p.pos.x, p.pos.y, p.size * (0.4 + 0.6 * u), alpha(p.col, u.sqrt())),
                Pk::Spark => {
                    let q = p.pos - p.vel * 0.03;
                    draw_line(p.pos.x, p.pos.y, q.x, q.y, p.size, alpha(p.col, u));
                }
            }
        }
    }

    fn push(&mut self, pos: Vec2, vel: Vec2, life: f32, size: f32, grow: f32, grav: f32, col: Color, kind: Pk) {
        self.ps.push(P { pos, vel, life, max: life, size, grow, grav, col, kind });
    }

    pub fn explosion(&mut self, pos: Vec2, cell: f32) {
        for _ in 0..34 {
            let a = gen_range(0.0, std::f32::consts::TAU);
            let s = gen_range(0.3, 1.0) * cell * 3.6;
            self.push(pos, vec2(a.cos(), a.sin() * 0.8) * s, gen_range(0.35, 0.8), cell * gen_range(0.12, 0.26), -cell * 0.1, 0.0, Color::new(0.95, 0.25, 0.05, 1.0), Pk::Fire);
        }
        for _ in 0..16 {
            let a = gen_range(0.0, std::f32::consts::TAU);
            let s = gen_range(0.5, 1.2) * cell * 5.0;
            self.push(pos, vec2(a.cos(), a.sin()) * s, gen_range(0.3, 0.7), 2.5, 0.0, cell * 6.0, Color::new(1.0, 0.8, 0.3, 1.0), Pk::Spark);
        }
        for _ in 0..12 {
            self.push(pos + vec2(gen_range(-1.0, 1.0), gen_range(-1.0, 1.0)) * cell * 0.3, vec2(gen_range(-0.5, 0.5), gen_range(-1.2, -0.5)) * cell, gen_range(0.9, 1.6), cell * 0.2, cell * 0.35, -cell * 0.4, Color::new(0.2, 0.2, 0.22, 1.0), Pk::Smoke);
        }
        self.rs.push(Ripple { pos, t: 0.0, dur: 0.7, r: cell * 1.6, col: Color::new(1.0, 0.7, 0.3, 1.0) });
    }

    pub fn splash(&mut self, pos: Vec2, cell: f32) {
        for _ in 0..26 {
            let a = gen_range(0.0, std::f32::consts::TAU);
            let s = gen_range(0.2, 1.0) * cell * 1.8;
            self.push(pos, vec2(a.cos() * s, -gen_range(1.8, 4.5) * cell), gen_range(0.5, 0.95), cell * gen_range(0.05, 0.1), 0.0, cell * 11.0, Color::new(0.85, 0.95, 1.0, 1.0), Pk::Drop);
        }
        for k in 0..3 {
            self.rs.push(Ripple { pos, t: -(k as f32) * 0.16, dur: 1.1, r: cell * (1.0 + k as f32 * 0.55), col: Color::new(1.0, 1.0, 1.0, 1.0) });
        }
    }

    pub fn ripple(&mut self, pos: Vec2, col: Color, r: f32) {
        self.rs.push(Ripple { pos, t: 0.0, dur: 1.2, r, col });
    }

    pub fn smoke(&mut self, pos: Vec2, cell: f32) {
        self.push(pos, vec2(gen_range(-0.3, 0.3), -0.4) * cell, gen_range(0.5, 0.9), cell * 0.12, cell * 0.25, 0.0, Color::new(0.85, 0.85, 0.88, 1.0), Pk::Smoke);
    }

    pub fn ember(&mut self, pos: Vec2, cell: f32) {
        self.push(pos, vec2(gen_range(-0.2, 0.2), -gen_range(0.6, 1.4)) * cell, gen_range(0.4, 0.9), cell * 0.09, -cell * 0.05, -cell * 0.3, Color::new(1.0, 0.4, 0.05, 1.0), Pk::Fire);
        self.push(pos + vec2(0.0, -cell * 0.1), vec2(gen_range(-0.2, 0.2), -gen_range(0.3, 0.7)) * cell, gen_range(1.0, 1.8), cell * 0.1, cell * 0.2, 0.0, Color::new(0.15, 0.15, 0.17, 1.0), Pk::Smoke);
    }

    pub fn sparkle(&mut self, pos: Vec2, col: Color) {
        for _ in 0..10 {
            let a = gen_range(0.0, std::f32::consts::TAU);
            self.push(pos, vec2(a.cos(), a.sin()) * gen_range(30.0, 90.0), gen_range(0.4, 0.8), 2.0, 0.0, 40.0, col, Pk::Spark);
        }
    }
}

//! Selectable backgrounds. Each has a palette for the boards and a live,
//! tappable ambient layer (gulls scatter, stars shoot, radar pings...).

use crate::art::Fx;
use crate::ui::*;
use macroquad::prelude::*;
use macroquad::rand::gen_range;

pub const COUNT: usize = 5;

#[derive(Clone, Copy)]
pub struct Theme {
    pub name: &'static str,
    pub blurb: &'static str,
    pub top: Color,
    pub bottom: Color,
    pub cell: Color,
    pub cell_alt: Color,
    pub line: Color,
    pub frame: Color,
    pub text: Color,
    pub dim: Color,
    pub accent: Color,
    pub ripple: Color,
}

pub fn theme(i: usize) -> Theme {
    match i % COUNT {
        0 => Theme {
            name: "Open Ocean",
            blurb: "Sunny seas. Tap the gulls.",
            top: rgb(120, 200, 250),
            bottom: rgb(10, 70, 130),
            cell: Color::new(0.05, 0.38, 0.62, 0.78),
            cell_alt: Color::new(0.08, 0.45, 0.70, 0.78),
            line: Color::new(1.0, 1.0, 1.0, 0.28),
            frame: rgb(26, 52, 82),
            text: rgb(255, 255, 255),
            dim: rgb(205, 232, 250),
            accent: rgb(255, 176, 40),
            ripple: Color::new(1.0, 1.0, 1.0, 1.0),
        },
        1 => Theme {
            name: "Night Watch",
            blurb: "Moonlit waters. Tap for shooting stars.",
            top: rgb(4, 8, 28),
            bottom: rgb(12, 30, 66),
            cell: Color::new(0.04, 0.12, 0.28, 0.82),
            cell_alt: Color::new(0.06, 0.16, 0.34, 0.82),
            line: Color::new(0.6, 0.75, 1.0, 0.22),
            frame: rgb(10, 18, 40),
            text: rgb(225, 235, 255),
            dim: rgb(140, 165, 215),
            accent: rgb(120, 200, 255),
            ripple: Color::new(0.7, 0.85, 1.0, 1.0),
        },
        2 => Theme {
            name: "Sunset Strait",
            blurb: "Golden hour on the water.",
            top: rgb(70, 36, 120),
            bottom: rgb(250, 120, 70),
            cell: Color::new(0.35, 0.12, 0.30, 0.74),
            cell_alt: Color::new(0.42, 0.15, 0.32, 0.74),
            line: Color::new(1.0, 0.85, 0.7, 0.25),
            frame: rgb(52, 20, 52),
            text: rgb(255, 244, 232),
            dim: rgb(255, 214, 180),
            accent: rgb(255, 205, 70),
            ripple: Color::new(1.0, 0.85, 0.6, 1.0),
        },
        3 => Theme {
            name: "Admiral's Table",
            blurb: "Classic wooden table and paper charts.",
            top: rgb(98, 62, 36),
            bottom: rgb(62, 36, 20),
            cell: Color::new(0.90, 0.84, 0.66, 0.97),
            cell_alt: Color::new(0.86, 0.79, 0.60, 0.97),
            line: Color::new(0.30, 0.22, 0.12, 0.45),
            frame: rgb(40, 24, 12),
            text: rgb(250, 240, 220),
            dim: rgb(214, 190, 150),
            accent: rgb(214, 160, 60),
            ripple: Color::new(0.9, 0.8, 0.6, 1.0),
        },
        _ => Theme {
            name: "Blueprint",
            blurb: "War-room radar. Tap to ping.",
            top: rgb(8, 30, 74),
            bottom: rgb(10, 44, 98),
            cell: Color::new(0.04, 0.16, 0.38, 0.70),
            cell_alt: Color::new(0.05, 0.19, 0.43, 0.70),
            line: Color::new(0.5, 0.8, 1.0, 0.35),
            frame: rgb(6, 20, 50),
            text: rgb(210, 235, 255),
            dim: rgb(120, 170, 225),
            accent: rgb(90, 255, 190),
            ripple: Color::new(0.5, 1.0, 0.8, 1.0),
        },
    }
}

struct Gull {
    pos: Vec2,
    vel: Vec2,
    phase: f32,
}

struct Cloud {
    x: f32,
    y: f32,
    s: f32,
    v: f32,
}

struct Star {
    x: f32,
    y: f32,
    tw: f32,
    r: f32,
}

struct Shooter {
    pos: Vec2,
    vel: Vec2,
    life: f32,
}

pub struct Ambient {
    gulls: Vec<Gull>,
    clouds: Vec<Cloud>,
    stars: Vec<Star>,
    shooters: Vec<Shooter>,
    sweep: f32,
    next_shoot: f32,
}

impl Ambient {
    pub fn new() -> Self {
        Self {
            gulls: (0..5)
                .map(|_| Gull { pos: vec2(gen_range(0.0, 1.0), gen_range(0.08, 0.34)), vel: vec2(gen_range(0.015, 0.04), 0.0), phase: gen_range(0.0, 6.0) })
                .collect(),
            clouds: (0..6)
                .map(|_| Cloud { x: gen_range(0.0, 1.0), y: gen_range(0.04, 0.30), s: gen_range(0.6, 1.4), v: gen_range(0.004, 0.012) })
                .collect(),
            stars: (0..140)
                .map(|_| Star { x: gen_range(0.0, 1.0), y: gen_range(0.0, 0.62), tw: gen_range(0.0, 6.3), r: gen_range(0.6, 1.9) })
                .collect(),
            shooters: vec![],
            sweep: 0.0,
            next_shoot: 2.0,
        }
    }

    /// `tap` = a fresh press at this position (if any).
    pub fn update(&mut self, dt: f32, th: usize, tap: Option<Vec2>, fx: &mut Fx) {
        let (w, h) = (screen_width(), screen_height());
        for c in self.clouds.iter_mut() {
            c.x += c.v * dt;
            if c.x > 1.3 {
                c.x = -0.3;
            }
        }
        for g in self.gulls.iter_mut() {
            g.pos += g.vel * dt;
            g.phase += dt * (6.0 + g.vel.length() * 40.0);
            g.vel.x = g.vel.x * (1.0 - dt * 0.4) + 0.025 * dt * 0.4 * 6.0;
            g.vel.y *= 1.0 - dt * 0.8;
            if g.pos.x > 1.15 {
                g.pos.x = -0.1;
                g.pos.y = gen_range(0.08, 0.34);
            }
            if g.pos.y < 0.02 {
                g.pos.y = 0.02;
            }
        }
        self.sweep += dt * 1.1;
        self.next_shoot -= dt;
        if th == 1 && self.next_shoot <= 0.0 {
            self.next_shoot = gen_range(3.0, 8.0);
            self.shooters.push(Shooter { pos: vec2(gen_range(0.2, 1.0) * w, gen_range(0.02, 0.3) * h), vel: vec2(-w * 0.7, h * 0.35), life: 0.9 });
        }
        for s in self.shooters.iter_mut() {
            s.pos += s.vel * dt;
            s.life -= dt;
        }
        self.shooters.retain(|s| s.life > 0.0);

        if let Some(p) = tap {
            let t = theme(th);
            match th {
                0 | 2 => {
                    fx.ripple(p, t.ripple, 90.0);
                    for g in self.gulls.iter_mut() {
                        let gp = vec2(g.pos.x * w, g.pos.y * h);
                        if gp.distance(p) < 90.0 {
                            g.vel = vec2(0.05, -0.35);
                        }
                    }
                }
                1 => {
                    fx.sparkle(p, t.accent);
                    self.shooters.push(Shooter { pos: p, vel: vec2(-w * 0.8, h * 0.4), life: 0.8 });
                }
                3 => fx.sparkle(p, rgb(240, 200, 110)),
                _ => fx.ripple(p, t.ripple, 160.0),
            }
        }
    }

    pub fn draw(&self, th: usize, time: f32) {
        let (w, h) = (screen_width(), screen_height());
        let t = theme(th);
        match th % COUNT {
            0 => {
                grad_v(0.0, 0.0, w, h * 0.42, t.top, rgb(205, 236, 255));
                let sun = vec2(w * 0.8, h * 0.17);
                for (r, a) in [(120.0, 0.06), (80.0, 0.1), (50.0, 0.25)] {
                    draw_circle(sun.x, sun.y, r, Color::new(1.0, 0.95, 0.6, a));
                }
                draw_circle(sun.x, sun.y, 30.0, rgb(255, 245, 190));
                self.clouds_draw(w, h, 0.92);
                self.sea(w, h, 0.42, rgb(34, 130, 196), rgb(8, 52, 108), time, Color::new(1.0, 1.0, 1.0, 0.16));
                self.gulls_draw(w, h, time);
            }
            1 => {
                grad_v(0.0, 0.0, w, h * 0.55, t.top, rgb(18, 34, 76));
                for s in &self.stars {
                    let tw = 0.55 + 0.45 * (time * 1.7 + s.tw).sin();
                    draw_circle(s.x * w, s.y * h, s.r, Color::new(1.0, 1.0, 0.95, tw));
                }
                let moon = vec2(w * 0.78, h * 0.16);
                draw_circle(moon.x, moon.y, 70.0, Color::new(0.8, 0.88, 1.0, 0.07));
                draw_circle(moon.x, moon.y, 38.0, rgb(238, 242, 255));
                draw_circle(moon.x + 14.0, moon.y - 6.0, 33.0, rgb(8, 14, 38));
                self.sea(w, h, 0.55, rgb(14, 34, 76), rgb(4, 12, 34), time, Color::new(0.7, 0.85, 1.0, 0.10));
                for i in 0..14 {
                    let y = h * 0.56 + i as f32 * h * 0.03;
                    let ww = (30.0 + i as f32 * 8.0) * (0.7 + 0.3 * (time * 2.0 + i as f32).sin());
                    draw_rectangle(moon.x - ww / 2.0, y, ww, 3.0, Color::new(0.85, 0.92, 1.0, 0.22 - i as f32 * 0.012));
                }
                for s in &self.shooters {
                    let d = s.vel.normalize();
                    let tail = s.pos - d * 110.0;
                    draw_line(tail.x, tail.y, s.pos.x, s.pos.y, 2.5, Color::new(1.0, 1.0, 1.0, (s.life / 0.9).min(1.0)));
                }
            }
            2 => {
                grad_v(0.0, 0.0, w, h * 0.46, t.top, rgb(255, 150, 80));
                let sun = vec2(w * 0.5, h * 0.46);
                for (r, a) in [(220.0, 0.07), (160.0, 0.12), (110.0, 0.2)] {
                    draw_circle(sun.x, sun.y, r, Color::new(1.0, 0.75, 0.3, a));
                }
                draw_circle(sun.x, sun.y, 70.0, rgb(255, 226, 140));
                self.clouds_draw(w, h, 0.5);
                self.sea(w, h, 0.46, rgb(190, 84, 96), rgb(40, 18, 62), time, Color::new(1.0, 0.8, 0.5, 0.14));
                for i in 0..16 {
                    let y = h * 0.47 + i as f32 * h * 0.026;
                    let ww = (60.0 + i as f32 * 18.0) * (0.75 + 0.25 * (time * 1.6 + i as f32 * 1.3).sin());
                    draw_rectangle(sun.x - ww / 2.0, y, ww, 4.0, Color::new(1.0, 0.85, 0.45, 0.35 - i as f32 * 0.02));
                }
                self.gulls_draw(w, h, time);
            }
            3 => {
                draw_rectangle(0.0, 0.0, w, h, rgb(82, 52, 30));
                let planks = 7;
                let pw = w / planks as f32;
                for i in 0..planks {
                    let shade = 0.86 + 0.14 * ((i * 37 % 11) as f32 / 11.0);
                    draw_rectangle(i as f32 * pw, 0.0, pw - 2.0, h, Color::new(0.38 * shade, 0.24 * shade, 0.13 * shade, 1.0));
                    for k in 0..26 {
                        let y = (k as f32 * 53.0 + i as f32 * 29.0) % h;
                        let wob = ((y * 0.02 + i as f32).sin()) * pw * 0.2;
                        draw_line(i as f32 * pw + pw * 0.5 + wob - pw * 0.3, y, i as f32 * pw + pw * 0.5 + wob + pw * 0.3, y + 3.0, 1.0, Color::new(0.0, 0.0, 0.0, 0.07));
                    }
                }
                let v = Color::new(0.0, 0.0, 0.0, 0.32);
                draw_rectangle(0.0, 0.0, w, h * 0.05, v);
                draw_rectangle(0.0, h * 0.95, w, h * 0.05, v);
                // brass lamp glow
                draw_circle(w * 0.5, -h * 0.1, h * 0.8, Color::new(1.0, 0.85, 0.5, 0.05));
                for (x, y) in [(18.0, 18.0), (w - 18.0, 18.0), (18.0, h - 18.0), (w - 18.0, h - 18.0)] {
                    draw_circle(x, y, 9.0, rgb(150, 112, 40));
                    draw_circle(x - 2.0, y - 2.0, 4.0, rgb(230, 190, 90));
                }
            }
            _ => {
                grad_v(0.0, 0.0, w, h, t.top, t.bottom);
                let g = 40.0;
                let mut x = 0.0;
                let mut i = 0;
                while x < w {
                    draw_line(x, 0.0, x, h, if i % 5 == 0 { 2.0 } else { 1.0 }, Color::new(0.5, 0.8, 1.0, if i % 5 == 0 { 0.22 } else { 0.10 }));
                    x += g;
                    i += 1;
                }
                let mut y = 0.0;
                i = 0;
                while y < h {
                    draw_line(0.0, y, w, y, if i % 5 == 0 { 2.0 } else { 1.0 }, Color::new(0.5, 0.8, 1.0, if i % 5 == 0 { 0.22 } else { 0.10 }));
                    y += g;
                    i += 1;
                }
                let c = vec2(w * 0.5, h * 0.5);
                let r = (w * w + h * h).sqrt() * 0.5;
                for k in 1..5 {
                    draw_circle_lines(c.x, c.y, r * k as f32 / 4.0, 1.5, Color::new(0.4, 1.0, 0.8, 0.12));
                }
                for s in 0..28 {
                    let a = self.sweep - s as f32 * 0.035;
                    let p = c + vec2(a.cos(), a.sin()) * r;
                    draw_line(c.x, c.y, p.x, p.y, 4.0, Color::new(0.35, 1.0, 0.75, 0.16 * (1.0 - s as f32 / 28.0)));
                }
            }
        }
    }

    fn sea(&self, w: f32, h: f32, horizon: f32, top: Color, bot: Color, time: f32, wave: Color) {
        grad_v(0.0, h * horizon, w, h * (1.0 - horizon), top, bot);
        for row in 0..14 {
            let t = row as f32 / 14.0;
            let y0 = h * horizon + (h * (1.0 - horizon)) * (t * t * 0.9 + 0.02);
            let amp = 2.0 + 7.0 * t;
            let mut px = 0.0;
            let mut py = y0;
            let step = 28.0;
            let mut x = step;
            while x <= w + step {
                let y = y0 + (x * 0.016 + time * (0.8 + t) + row as f32 * 1.7).sin() * amp;
                draw_line(px, py, x, y, 1.0 + t * 1.5, wave);
                px = x;
                py = y;
                x += step;
            }
        }
    }

    fn clouds_draw(&self, w: f32, h: f32, a: f32) {
        for c in &self.clouds {
            let p = vec2(c.x * w, c.y * h);
            let s = 40.0 * c.s;
            for (dx, dy, r) in [(0.0, 0.0, 1.0), (0.9, 0.2, 0.8), (-0.9, 0.25, 0.75), (0.3, -0.35, 0.8), (1.7, 0.35, 0.55), (-1.6, 0.35, 0.5)] {
                draw_circle(p.x + dx * s, p.y + dy * s, r * s, Color::new(1.0, 1.0, 1.0, 0.8 * a));
            }
        }
    }

    fn gulls_draw(&self, w: f32, h: f32, _time: f32) {
        for g in &self.gulls {
            let p = vec2(g.pos.x * w, g.pos.y * h);
            let flap = g.phase.sin() * 7.0;
            let col = Color::new(1.0, 1.0, 1.0, 0.95);
            draw_line(p.x - 14.0, p.y - flap * 0.4, p.x, p.y + flap * 0.3, 2.5, col);
            draw_line(p.x + 14.0, p.y - flap * 0.4, p.x, p.y + flap * 0.3, 2.5, col);
        }
    }
}

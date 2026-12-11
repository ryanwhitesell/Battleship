//! Dense procedural artwork for the console: the peg board, lid decals and console face.
//!
//! Everything is drawn in "virtual" units through [`P`], which multiplies by a resolution factor,
//! so the same drawing code produces crisp textures at whatever pixel size we choose.

use crate::console::{strip, COMPASS, NAVY};
use battleship_core::ShipKind;
use crate::scheme::Tape;
use crate::world3d::{mix, rgb};
use crate::scheme::shell;
use macroquad::prelude::*;
use macroquad::rand::gen_range;
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy)]
pub struct P {
    pub k: f32,
}

fn a(c: Color, al: f32) -> Color {
    Color::new(c.r, c.g, c.b, al)
}

impl P {
    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        draw_rectangle(x * self.k, y * self.k, w * self.k, h * self.k, c);
    }
    pub fn line(&self, x0: f32, y0: f32, x1: f32, y1: f32, th: f32, c: Color) {
        draw_line(x0 * self.k, y0 * self.k, x1 * self.k, y1 * self.k, (th * self.k).max(1.0), c);
    }
    fn sides(&self, r: f32) -> u8 {
        ((r * self.k * 0.8) as i32).clamp(10, 140) as u8
    }
    pub fn circ(&self, x: f32, y: f32, r: f32, c: Color) {
        draw_poly(x * self.k, y * self.k, self.sides(r), r * self.k, 0.0, c);
    }
    pub fn ring(&self, x: f32, y: f32, r: f32, th: f32, c: Color) {
        draw_poly_lines(x * self.k, y * self.k, self.sides(r), r * self.k, 0.0, (th * self.k).max(1.0), c);
    }
    pub fn arc(&self, x: f32, y: f32, r: f32, a0: f32, a1: f32, th: f32, c: Color) {
        let n = ((a1 - a0).abs() / TAU * self.sides(r) as f32).ceil().max(3.0) as i32;
        let mut prev = (x + a0.cos() * r, y + a0.sin() * r);
        for i in 1..=n {
            let ang = a0 + (a1 - a0) * i as f32 / n as f32;
            let nx = (x + ang.cos() * r, y + ang.sin() * r);
            self.line(prev.0, prev.1, nx.0, nx.1, th, c);
            prev = nx;
        }
    }
    pub fn ellipse(&self, x: f32, y: f32, rx: f32, ry: f32, c: Color) {
        draw_ellipse(x * self.k, y * self.k, rx * self.k, ry * self.k, 0.0, c);
    }
    pub fn tri(&self, p: [(f32, f32); 3], c: Color) {
        draw_triangle(vec2(p[0].0 * self.k, p[0].1 * self.k), vec2(p[1].0 * self.k, p[1].1 * self.k), vec2(p[2].0 * self.k, p[2].1 * self.k), c);
    }
    pub fn rrect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
        let r = r.min(w * 0.5).min(h * 0.5);
        self.rect(x + r, y, w - 2.0 * r, h, c);
        self.rect(x, y + r, w, h - 2.0 * r, c);
        for (cx, cy) in [(x + r, y + r), (x + w - r, y + r), (x + r, y + h - r), (x + w - r, y + h - r)] {
            self.circ(cx, cy, r, c);
        }
    }
    pub fn vgrad(&self, x: f32, y: f32, w: f32, h: f32, top: Color, bot: Color) {
        let n = ((h * self.k) / 3.0).max(2.0) as i32;
        for i in 0..n {
            let t = i as f32 / n as f32;
            draw_rectangle(x * self.k, (y + t * h) * self.k, w * self.k, h * self.k / n as f32 + 1.0, mix(top, bot, t));
        }
    }
    pub fn text(&self, s: &str, cx: f32, cy: f32, size: f32, c: Color) {
        let sz = size * self.k;
        let d = measure_text(s, None, sz as u16, 1.0);
        draw_text(s, (cx * self.k - d.width / 2.0).round(), (cy * self.k + d.height / 2.0).round(), sz, c);
    }
    pub fn speckle(&self, x: f32, y: f32, w: f32, h: f32, n: usize, lo: Color, hi: Color) {
        for _ in 0..n {
            let (px, py) = (gen_range(x, x + w), gen_range(y, y + h));
            let c = mix(lo, hi, gen_range(0.0, 1.0));
            let s = gen_range(0.7, 2.2);
            self.rect(px, py, s, s, a(c, gen_range(0.12, 0.5)));
        }
    }
    /// Fine brushed-metal / moulded-plastic streaks.
    pub fn brushed(&self, x: f32, y: f32, w: f32, h: f32, n: usize, horizontal: bool) {
        for _ in 0..n {
            let l = gen_range(0.1, 0.5);
            let c = if gen_range(0.0, 1.0) < 0.5 { Color::new(1.0, 1.0, 1.0, 0.025) } else { Color::new(0.0, 0.0, 0.0, 0.05) };
            if horizontal {
                let (px, py) = (gen_range(x, x + w), gen_range(y, y + h));
                self.line(px, py, px + l * w, py, 0.7, c);
            } else {
                let (px, py) = (gen_range(x, x + w), gen_range(y, y + h));
                self.line(px, py, px, py + l * h, 0.7, c);
            }
        }
    }
    /// Scratches, scuffs and grime from years of play.
    pub fn wear(&self, x: f32, y: f32, w: f32, h: f32, n: usize) {
        for i in 0..n {
            let (px, py) = (gen_range(x, x + w), gen_range(y, y + h));
            let ang: f32 = gen_range(-0.5, 0.5) + if i % 5 == 0 { 1.4 } else { 0.0 };
            let len = gen_range(3.0, 26.0f32).min(w).min(h.max(8.0));
            let (ex, ey) = ((px + ang.cos() * len).min(x + w), (py + ang.sin() * len).clamp(y, y + h));
            self.line(px, py, ex, ey, 0.8, Color::new(1.0, 1.0, 1.0, gen_range(0.04, 0.16)));
            self.line(px, py + 1.2, ex, ey + 1.2, 0.8, Color::new(0.0, 0.0, 0.0, gen_range(0.06, 0.2)));
        }
        for _ in 0..n / 6 {
            self.circ(gen_range(x, x + w), gen_range(y, y + h), gen_range(2.0, 9.0), Color::new(0.0, 0.0, 0.0, gen_range(0.04, 0.12)));
        }
    }
    /// A bevelled frame: light on the top/left, dark on the bottom/right.
    pub fn bevel(&self, x: f32, y: f32, w: f32, h: f32, th: f32, light: Color, dark: Color) {
        self.rect(x, y, w, th, light);
        self.rect(x, y, th, h, light);
        self.rect(x, y + h - th, w, th, dark);
        self.rect(x + w - th, y, th, h, dark);
    }
    pub fn screw(&self, x: f32, y: f32, r: f32, ang: f32) {
        self.circ(x + r * 0.12, y + r * 0.16, r * 1.08, Color::new(0.0, 0.0, 0.0, 0.5));
        self.circ(x, y, r, rgb(70, 78, 96));
        self.circ(x - r * 0.05, y - r * 0.08, r * 0.86, rgb(130, 140, 162));
        self.circ(x + r * 0.08, y + r * 0.1, r * 0.55, rgb(98, 108, 130));
        let (dx, dy) = (ang.cos() * r * 0.7, ang.sin() * r * 0.7);
        self.line(x - dx, y - dy, x + dx, y + dy, r * 0.22, shell(26, 30, 42));
        self.line(x + dy, y - dx, x - dy, y + dx, r * 0.22, shell(26, 30, 42));
        self.circ(x - r * 0.4, y - r * 0.45, r * 0.16, Color::new(1.0, 1.0, 1.0, 0.7));
    }
    /// A domed LED with housing, lit or unlit.
    pub fn lamp(&self, x: f32, y: f32, r: f32, on: Color, off: Color, lit: bool) {
        self.circ(x, y, r * 1.35, rgb(60, 64, 76));
        self.circ(x, y, r * 1.2, shell(6, 8, 14));
        if lit {
            self.circ(x, y, r * 2.0, a(on, 0.12));
            self.circ(x, y, r * 1.6, a(on, 0.12));
        }
        self.circ(x, y, r, if lit { on } else { off });
        self.circ(x + r * 0.1, y + r * 0.15, r * 0.6, mix(if lit { on } else { off }, if lit { WHITE } else { BLACK }, 0.28));
        self.circ(x - r * 0.35, y - r * 0.4, r * 0.28, Color::new(1.0, 1.0, 1.0, if lit { 0.8 } else { 0.5 }));
    }
    pub fn plate(&self, x: f32, y: f32, w: f32, h: f32, r: f32) {
        self.rrect(x - 1.5, y - 1.5, w + 3.0, h + 3.0, r + 1.0, shell(2, 4, 10));
        self.rrect(x, y, w, h, r, shell(12, 18, 34));
        self.bevel(x + r * 0.4, y + 1.0, w - r * 0.8, h - 2.0, 1.2, Color::new(1.0, 1.0, 1.0, 0.1), Color::new(0.0, 0.0, 0.0, 0.3));
    }
    pub fn rivet(&self, x: f32, y: f32, r: f32) {
        self.circ(x + r * 0.2, y + r * 0.3, r, Color::new(0.0, 0.0, 0.0, 0.45));
        self.circ(x, y, r, rgb(88, 98, 120));
        self.circ(x - r * 0.25, y - r * 0.3, r * 0.45, rgb(190, 200, 222));
    }
}

/// Renders into a texture of `vw*k` x `vh*k` pixels, painted in virtual units.
pub fn paint_k(vw: f32, vh: f32, k: f32, f: impl Fn(&P)) -> RenderTarget {
    paint_into(vw, vh, k, ((vw * k).round() as u32, (vh * k).round() as u32), f)
}

/// As [`paint_k`], but stored at a power-of-two size with mipmaps, so fine print stays steady when
/// drawn small. The picture may be stretched in the texture; the quad it is laid on restores it.
pub fn paint_mip(vw: f32, vh: f32, k: f32, size: (u32, u32), f: impl Fn(&P)) -> RenderTarget {
    mipmapped(paint_into(vw, vh, k, size, f))
}

fn paint_into(vw: f32, vh: f32, k: f32, size: (u32, u32), f: impl Fn(&P)) -> RenderTarget {
    let (w, h) = (vw * k, vh * k);
    let rt = render_target(size.0, size.1);
    rt.texture.set_filter(FilterMode::Linear);
    let cam = Camera2D {
        zoom: vec2(2.0 / w, 2.0 / h),
        target: vec2(w * 0.5, h * 0.5),
        render_target: Some(rt.clone()),
        ..Default::default()
    };
    set_camera(&cam);
    clear_background(BLACK);
    // Rehearse once so every glyph size is already in the font atlas: if the atlas grows while a
    // picture is being drawn, the text queued before it is lost. The clear throws the rehearsal away.
    f(&P { k });
    clear_background(BLACK);
    f(&P { k });
    set_default_camera();
    rt
}

fn navy() -> Color {
    shell(NAVY.0, NAVY.1, NAVY.2)
}

// ------------------------------------------------------------------ the peg board

/// 12x12 cells of art covering cell coordinates -1..11. Holes at 150 + 100 i.
pub fn board(squares: usize) -> RenderTarget {
    paint_mip(1200.0, 1200.0, 2048.0 / 1200.0, (2048, 2048), move |p| {
        let navy = navy();
        p.rect(0.0, 0.0, 1200.0, 1200.0, navy);
        p.brushed(0.0, 0.0, 1200.0, 1200.0, 900, false);
        p.speckle(0.0, 0.0, 1200.0, 1200.0, 4500, shell(8, 14, 30), rgb(76, 92, 128));
        let ink = rgb(238, 236, 224);
        // outer moulded border with its own bevel
        p.bevel(6.0, 6.0, 1188.0, 1188.0, 4.0, Color::new(1.0, 1.0, 1.0, 0.16), Color::new(0.0, 0.0, 0.0, 0.45));
        p.bevel(20.0, 20.0, 1160.0, 1160.0, 2.0, Color::new(0.0, 0.0, 0.0, 0.4), Color::new(1.0, 1.0, 1.0, 0.1));
        for (x, y, r) in [(46.0, 46.0, 0.2), (1154.0, 46.0, 0.9), (46.0, 1154.0, 1.4), (1154.0, 1154.0, 0.5)] {
            p.screw(x, y, 15.0, r);
        }
        for x in [300.0, 600.0, 900.0] {
            p.screw(x, 1176.0, 5.0, x * 0.01);
            p.screw(x, 24.0, 5.0, x * 0.013);
        }
        // rope moulding just inside the outer edge, pin stripes and anchors
        for i in 0..96 {
            let q = 20.0 + i as f32 * 12.1;
            for (x, y, dx, dy) in [(q, 11.0, 8.0, 6.0), (q, 1183.0, 8.0, 6.0), (11.0, q, 6.0, 8.0), (1183.0, q, 6.0, 8.0)] {
                p.line(x, y, x + dx, y + dy, 4.0, shell(70, 90, 136));
                p.line(x, y - 1.0, x + dx * 0.7, y + dy * 0.7 - 1.0, 1.4, shell(128, 140, 190));
            }
        }
        let gilt = rgb(206, 172, 96);
        for inset in [30.0f32, 80.0] {
            p.bevel(inset, inset, 1200.0 - inset * 2.0, 1200.0 - inset * 2.0, 1.5, Color::new(0.8, 0.67, 0.37, 0.75), Color::new(0.8, 0.67, 0.37, 0.75));
        }
        for (x, y) in [(46.0f32, 96.0), (1154.0, 96.0), (46.0, 1104.0), (1154.0, 1104.0)] {
            p.ring(x, y - 17.0, 5.0, 2.4, gilt);
            p.line(x, y - 12.0, x, y + 16.0, 3.2, gilt);
            p.line(x - 9.0, y - 6.0, x + 9.0, y - 6.0, 3.0, gilt);
            p.arc(x, y + 2.0, 15.0, 0.25, PI - 0.25, 3.2, gilt);
        }
        // legends on engraved plates
        let step = 1000.0 / squares as f32;
        let fit = (step / 100.0).min(1.0);
        for i in 0..squares {
            let c = 100.0 + (i as f32 + 0.5) * step;
            p.plate(c - 30.0 * fit, 26.0, 60.0 * fit, 50.0, 8.0 * fit);
            p.plate(26.0, c - 30.0 * fit, 50.0, 60.0 * fit, 8.0 * fit);
            p.text(&(i + 1).to_string(), c, 51.0, 44.0 * fit, ink);
            p.text(&((b'A' + i as u8) as char).to_string(), 51.0, c, 44.0 * fit, ink);
            // opposite edges: smaller, dimmer
            p.text(&(i + 1).to_string(), c, 1130.0, 28.0 * fit, mix(ink, navy, 0.45));
            p.text(&((b'A' + i as u8) as char).to_string(), 1130.0, c, 28.0 * fit, mix(ink, navy, 0.45));
        }
        p.text("FLEET ACTION GRID", 380.0, 1166.0, 22.0, mix(ink, navy, 0.4));
        p.text(&format!("MODEL 4410 - {} SECTORS", squares * squares), 820.0, 1166.0, 22.0, mix(ink, navy, 0.4));
        p.rect(560.0, 1154.0, 80.0, 2.0, mix(ink, navy, 0.6));
        // ruler ticks around the panel
        for i in 0..=100 {
            let t = 100.0 + i as f32 * 10.0;
            let len = if i % 10 == 0 { 16.0 } else if i % 5 == 0 { 11.0 } else { 6.0 };
            let c = mix(ink, navy, 0.35);
            p.line(t, 84.0, t, 84.0 - len, 1.4, c);
            p.line(t, 1116.0, t, 1116.0 + len, 1.4, c);
            p.line(84.0, t, 84.0 - len, t, 1.4, c);
            p.line(1116.0, t, 1116.0 + len, t, 1.4, c);
        }

        // inset well
        p.rrect(84.0, 84.0, 1032.0, 1032.0, 18.0, shell(4, 8, 18));
        p.rrect(90.0, 90.0, 1020.0, 1020.0, 14.0, shell(10, 20, 36));
        // the glassy teal panel
        p.vgrad(100.0, 100.0, 1000.0, 1000.0, rgb(58, 222, 206), rgb(14, 140, 146));
        // deep water mottling and caustic ripples
        for _ in 0..90 {
            let (x, y) = (gen_range(110.0, 1090.0), gen_range(110.0, 1090.0));
            let r = gen_range(20.0, 90.0);
            p.circ(x, y, r, Color::new(0.0, 0.25, 0.3, 0.025));
        }
        for _ in 0..70 {
            let (x, y) = (gen_range(120.0, 1080.0), gen_range(120.0, 1080.0));
            let r = gen_range(20.0, 70.0);
            let a0 = gen_range(0.0, TAU);
            p.arc(x, y, r, a0, a0 + gen_range(0.8, 2.2), gen_range(1.0, 3.0), Color::new(0.85, 1.0, 1.0, gen_range(0.04, 0.12)));
        }
        // fine dot mesh
        let mut y = 106.0;
        while y < 1096.0 {
            let mut x = 106.0 + if ((y - 106.0) / 12.0) as i32 % 2 == 0 { 0.0 } else { 6.0 };
            while x < 1096.0 {
                p.rect(x, y, 1.6, 1.6, Color::new(1.0, 1.0, 1.0, 0.07));
                x += 12.0;
            }
            y += 12.0;
        }
        // diagonal sheen bands
        for i in 0..12 {
            let t = i as f32 / 12.0;
            p.line(100.0 + t * 1000.0, 100.0, 100.0, 100.0 + t * 1000.0, 26.0 + 36.0 * (1.0 - t), Color::new(1.0, 1.0, 1.0, 0.04));
        }
        // sub-grid hairlines inside every cell
        for i in 0..40 {
            let q = 100.0 + i as f32 * 25.0;
            if i % 4 != 0 {
                p.line(q, 100.0, q, 1100.0, 0.8, Color::new(0.0, 0.25, 0.3, 0.14));
                p.line(100.0, q, 1100.0, q, 0.8, Color::new(0.0, 0.25, 0.3, 0.14));
            }
        }
        // bevel on the panel edge
        p.bevel(100.0, 100.0, 1000.0, 1000.0, 5.0, Color::new(0.0, 0.2, 0.25, 0.55), Color::new(1.0, 1.0, 1.0, 0.25));

        // raised ridges: drop shadow, body, highlight
        for i in 0..=10 {
            let q = 100.0 + i as f32 * 100.0;
            for (off, th, col) in [(4.0, 9.0, shell(3, 78, 88)), (2.0, 8.0, shell(10, 118, 124)), (0.0, 5.5, rgb(86, 220, 210)), (-1.5, 2.0, rgb(200, 255, 248))] {
                p.line(q + off, 100.0, q + off, 1100.0, th, col);
                p.line(100.0, q + off, 1100.0, q + off, th, col);
            }
        }
        // rivets at every ridge crossing
        for i in 0..=10 {
            for j in 0..=10 {
                let (x, y) = (100.0 + i as f32 * 100.0, 100.0 + j as f32 * 100.0);
                p.circ(x + 2.0, y + 3.0, 9.0, Color::new(0.0, 0.2, 0.25, 0.55));
                p.circ(x, y, 8.5, shell(20, 130, 136));
                p.circ(x - 0.5, y - 1.0, 6.5, rgb(120, 236, 226));
                p.circ(x + 1.0, y + 1.5, 4.0, rgb(40, 168, 168));
                p.circ(x - 2.6, y - 3.0, 1.8, Color::new(1.0, 1.0, 1.0, 0.95));
            }
        }
        // cell micro-labels and chart soundings
        for cy in 0..10 {
            for cx in 0..10 {
                let (x, y) = (100.0 + cx as f32 * 100.0, 100.0 + cy as f32 * 100.0);
                let lab = format!("{}{}", (b'A' + cy as u8) as char, cx + 1);
                p.text(&lab, x + 24.0, y + 20.0, 15.0, Color::new(0.0, 0.2, 0.26, 0.55));
                let depth = ((cx * 7 + cy * 13) % 90) + 10;
                p.text(&depth.to_string(), x + 77.0, y + 83.0, 13.0, Color::new(0.0, 0.2, 0.26, 0.4));
                // tiny corner tick marks
                p.line(x + 10.0, y + 10.0, x + 18.0, y + 10.0, 1.3, Color::new(1.0, 1.0, 1.0, 0.35));
                p.line(x + 10.0, y + 10.0, x + 10.0, y + 18.0, 1.3, Color::new(1.0, 1.0, 1.0, 0.35));
            }
        }
        // the holes: a faceted funnel with thread, socket and glints
        for cy in 0..10 {
            for cx in 0..10 {
                let (x, y) = (150.0 + cx as f32 * 100.0, 150.0 + cy as f32 * 100.0);
                p.circ(x + 4.0, y + 5.0, 43.0, Color::new(0.0, 0.18, 0.22, 0.55));
                p.circ(x, y, 42.0, shell(4, 80, 90));
                p.circ(x - 1.0, y - 1.5, 40.0, rgb(150, 248, 238));
                p.circ(x, y, 37.0, rgb(30, 170, 172));
                // stepped funnel falling away to the lower right
                for s in 0..12 {
                    let t = s as f32 / 12.0;
                    let r = 34.0 - t * 22.0;
                    let off = t * 6.0;
                    p.circ(x + off * 0.6, y + off * 0.8, r, mix(shell(14, 120, 128), shell(1, 28, 40), t));
                }
                // thread lines
                for s in 0..8 {
                    let ang = s as f32 / 8.0 * TAU + 0.3;
                    p.line(x + ang.cos() * 24.0, y + ang.sin() * 24.0, x + ang.cos() * 33.0, y + ang.sin() * 33.0, 1.4, Color::new(0.0, 0.2, 0.25, 0.4));
                }
                p.ring(x, y, 34.0, 1.5, Color::new(0.0, 0.25, 0.3, 0.5));
                p.ring(x, y, 24.0, 1.2, Color::new(0.4, 0.9, 0.9, 0.25));
                // pin socket
                p.circ(x + 5.0, y + 7.0, 10.0, shell(0, 8, 14));
                p.ring(x + 5.0, y + 7.0, 10.0, 1.2, shell(40, 130, 130));
                // glints
                p.arc(x, y, 38.0, PI * 1.05, PI * 1.55, 3.5, Color::new(1.0, 1.0, 1.0, 0.75));
                p.circ(x - 16.0, y - 17.0, 6.0, Color::new(1.0, 1.0, 1.0, 0.9));
                p.circ(x - 12.0, y - 13.0, 3.0, WHITE);
                p.arc(x, y, 38.0, 0.1, 0.85, 3.0, Color::new(0.6, 1.0, 0.95, 0.4));
                p.circ(x + 22.0, y + 21.0, 4.5, Color::new(0.5, 1.0, 0.95, 0.35));
            }
        }
        // a final glass glare across the upper-left
        p.tri([(100.0, 100.0), (640.0, 100.0), (100.0, 640.0)], Color::new(1.0, 1.0, 1.0, 0.035));
        // handling wear on the moulded border, and small screws between the legends
        for (x, y, w, h) in [(24.0, 22.0, 1150.0, 60.0), (24.0, 1118.0, 1150.0, 60.0), (22.0, 90.0, 60.0, 1020.0), (1118.0, 90.0, 60.0, 1020.0)] {
            p.wear(x, y, w, h, 90);
        }
        for q in [200.0f32, 500.0, 700.0, 1000.0] {
            for (x, y) in [(q, 1148.0), (1148.0, q)] {
                p.screw(x, y, 6.0, q * 0.017);
            }
        }
    })
}

/// Builds smaller copies of a painted texture so it does not shimmer when drawn small.
fn mipmapped(rt: RenderTarget) -> RenderTarget {
    let id = rt.texture.raw_miniquad_id();
    // SAFETY: called from the render thread after painting has been flushed.
    let gl = unsafe { get_internal_gl() };
    gl.quad_context.texture_generate_mipmaps(id);
    gl.quad_context.texture_set_filter(id, macroquad::miniquad::FilterMode::Linear, macroquad::miniquad::MipmapFilterMode::Linear);
    rt
}

// ------------------------------------------------------------------ left lid decal

fn panel_base(p: &P, w: f32, h: f32, seed_n: usize) {
    p.vgrad(0.0, 0.0, w, h, shell(32, 42, 70), shell(14, 20, 38));
    p.brushed(0.0, 0.0, w, h, 500, false);
    p.speckle(0.0, 0.0, w, h, seed_n, shell(8, 12, 24), rgb(84, 100, 136));
    p.rrect(12.0, 12.0, w - 24.0, h - 24.0, 24.0, shell(8, 14, 28));
    p.rrect(18.0, 18.0, w - 36.0, h - 36.0, 20.0, shell(14, 22, 40));
    p.bevel(24.0, 24.0, w - 48.0, h - 48.0, 2.0, Color::new(1.0, 1.0, 1.0, 0.1), Color::new(0.0, 0.0, 0.0, 0.4));
    p.wear(26.0, 26.0, w - 52.0, h - 52.0, 260);
    for (x, y, an) in [(40.0, 40.0, 0.3), (w - 40.0, 40.0, 1.1), (40.0, h - 40.0, 0.7), (w - 40.0, h - 40.0, 1.4)] {
        p.screw(x, y, 11.0, an);
    }
    // rivets down both edges and engraved seams between them
    for i in 1..14 {
        let y = i as f32 * h / 14.0;
        for x in [32.0, w - 32.0] {
            p.rivet(x, y, 3.5);
            p.line(x, y + 12.0, x, y + h / 14.0 - 12.0, 1.0, Color::new(0.0, 0.0, 0.0, 0.45));
            p.line(x + 1.5, y + 12.0, x + 1.5, y + h / 14.0 - 12.0, 0.8, Color::new(1.0, 1.0, 1.0, 0.08));
        }
    }
}

pub fn decal_left() -> RenderTarget {
    paint_mip(620.0, 1200.0, 1.75, (1024, 2048), |p| {
        panel_base(p, 620.0, 1200.0, 2200);
        let ink = rgb(240, 214, 140);
        // radar scope
        let (cx, cy, r) = (310.0, 310.0, 245.0);
        p.circ(cx + 6.0, cy + 9.0, r + 40.0, Color::new(0.0, 0.0, 0.0, 0.5));
        p.circ(cx, cy, r + 38.0, rgb(52, 56, 66));
        p.circ(cx, cy, r + 34.0, rgb(118, 124, 138));
        p.circ(cx, cy, r + 30.0, rgb(168, 174, 188));
        p.circ(cx, cy, r + 26.0, rgb(40, 44, 54));
        // ticks on the bezel: every degree
        for d in 0..360 {
            let ang = d as f32 / 360.0 * TAU - PI * 0.5;
            let (len, th, c) = if d % 30 == 0 { (20.0, 2.6, rgb(250, 248, 236)) } else if d % 10 == 0 { (13.0, 1.8, rgb(220, 224, 230)) } else if d % 5 == 0 { (9.0, 1.2, rgb(160, 168, 180)) } else { (5.0, 0.8, rgb(100, 108, 122)) };
            let (r0, r1) = (r + 26.0, r + 26.0 - len * 0.0);
            let _ = r1;
            p.line(cx + ang.cos() * (r + 24.0), cy + ang.sin() * (r + 24.0), cx + ang.cos() * (r + 24.0 - len * 0.55), cy + ang.sin() * (r + 24.0 - len * 0.55), th, c);
            let _ = r0;
        }
        for (d, s) in [(0, "N"), (90, "E"), (180, "S"), (270, "W")] {
            let ang = d as f32 / 360.0 * TAU - PI * 0.5;
            p.text(s, cx + ang.cos() * (r + 3.0), cy + ang.sin() * (r + 3.0), 26.0, rgb(255, 196, 70));
        }
        p.circ(cx, cy, r, rgb(2, 20, 12));
        for s in 0..24 {
            let t = s as f32 / 24.0;
            p.circ(cx, cy, r * (1.0 - t * 0.9), mix(rgb(6, 54, 28), rgb(10, 86, 44), t));
        }
        // scanlines clipped to the disc
        let mut y = -r;
        while y < r {
            let half = (r * r - y * y).max(0.0).sqrt();
            p.line(cx - half, cy + y, cx + half, cy + y, 1.0, Color::new(0.0, 0.0, 0.0, 0.16));
            y += 5.0;
        }
        // range rings with labels
        for k in 1..=5 {
            p.ring(cx, cy, r * k as f32 / 5.0, 1.8, rgb(46, 200, 98));
            p.text(&(k * 5).to_string(), cx + 8.0, cy - r * k as f32 / 5.0 + 11.0, 15.0, rgb(120, 240, 150));
        }
        for k in 0..36 {
            let ang = k as f32 / 36.0 * TAU;
            let c = if k % 3 == 0 { rgb(36, 170, 84) } else { Color::new(0.14, 0.7, 0.33, 0.45) };
            p.line(cx, cy, cx + ang.cos() * r, cy + ang.sin() * r, if k % 3 == 0 { 1.5 } else { 0.8 }, c);
        }
        p.line(cx - r, cy, cx + r, cy, 1.0, Color::new(0.5, 1.0, 0.6, 0.3));
        p.line(cx, cy - r, cx, cy + r, 1.0, Color::new(0.5, 1.0, 0.6, 0.3));
        p.circ(cx, cy, 5.0, rgb(190, 255, 200));
        // glass
        p.arc(cx, cy, r * 0.93, PI * 1.05, PI * 1.5, 7.0, Color::new(1.0, 1.0, 1.0, 0.16));
        p.circ(cx - 90.0, cy - 100.0, 70.0, Color::new(1.0, 1.0, 1.0, 0.035));
        for (x, y, an) in [(cx - r - 34.0, cy - r - 10.0, 0.1), (cx + r + 34.0, cy - r - 10.0, 0.9), (cx - r - 34.0, cy + r + 10.0, 1.7), (cx + r + 34.0, cy + r + 10.0, 0.4)] {
            let _ = (x, y, an);
        }

        // radar label plate
        p.plate(190.0, 590.0, 240.0, 40.0, 8.0);
        p.text("RADAR  CONTACT", 310.0, 611.0, 24.0, ink);
        p.rivet(204.0, 610.0, 4.0);
        p.rivet(416.0, 610.0, 4.0);

        // two precision dials; the needles are live geometry
        for (dx, name) in [(160.0f32, "ENEMY HULL"), (460.0, "YOUR HULL")] {
            let dy = 735.0;
            p.circ(dx + 4.0, dy + 6.0, 98.0, Color::new(0.0, 0.0, 0.0, 0.5));
            p.circ(dx, dy, 96.0, rgb(150, 156, 170));
            p.circ(dx, dy, 90.0, rgb(52, 56, 66));
            p.circ(dx, dy, 84.0, rgb(238, 232, 214));
            p.circ(dx, dy, 82.0, shell(14, 18, 26));
            // red when nearly sunk, green when sound
            p.arc(dx, dy, 70.0, PI * 0.8, PI * 0.8 + 1.4 * PI * 0.25, 9.0, rgb(210, 40, 34));
            p.arc(dx, dy, 70.0, PI * 0.8 + 1.4 * PI * 0.25, PI * 0.8 + 1.4 * PI * 0.5, 6.0, rgb(236, 180, 40));
            p.arc(dx, dy, 70.0, PI * 0.8 + 1.4 * PI * 0.5, PI * 0.8 + 1.4 * PI, 4.0, rgb(60, 200, 96));
            for k in 0..=40 {
                let ang = PI * 0.8 + k as f32 / 40.0 * PI * 1.4;
                let (len, th) = if k % 10 == 0 { (16.0, 3.0) } else if k % 5 == 0 { (11.0, 2.0) } else { (6.0, 1.2) };
                p.line(dx + ang.cos() * 64.0, dy + ang.sin() * 64.0, dx + ang.cos() * (64.0 - len), dy + ang.sin() * (64.0 - len), th, rgb(236, 234, 222));
            }
            for k in 0..=4 {
                let ang = PI * 0.8 + k as f32 / 4.0 * PI * 1.4;
                p.text(&(k * 25).to_string(), dx + ang.cos() * 38.0, dy + ang.sin() * 38.0, 14.0, rgb(236, 234, 222));
            }
            p.text("%", dx, dy + 52.0, 18.0, rgb(180, 170, 130));
            p.plate(dx - 76.0, dy + 108.0, 152.0, 30.0, 6.0);
            p.text(name, dx, dy + 124.0, 20.0, ink);
        }

        // bar meters; segments light in 3D
        p.text("ACCURACY", 62.0, 890.0, 15.0, rgb(220, 208, 160));
        p.text("READY", 62.0, 908.0, 15.0, rgb(220, 208, 160));
        for row in 0..2 {
            for s in 0..18 {
                let x = 112.0 + s as f32 * 25.0;
                let y = 884.0 + row as f32 * 18.0;
                p.rect(x, y, 20.0, 11.0, shell(4, 6, 12));
                p.rect(x + 1.0, y + 1.0, 18.0, 9.0, rgb(24, 34, 30));
            }
        }
        // one lamp for each of the seventeen enemy ship squares, plus a spare for victory
        p.text("TARGETS FOUND", 310.0, 934.0, 20.0, ink);
        for gy in 0..3 {
            for gx in 0..6 {
                let (x, y) = (95.0 + gx as f32 * 86.0, 978.0 + gy as f32 * 46.0);
                p.lamp(x, y, 12.0, rgb(255, 176, 44), rgb(92, 58, 16), false);
            }
        }
        // hazard stripe with rivets
        p.rect(30.0, 1112.0, 560.0, 54.0, shell(10, 12, 20));
        for i in 0..16 {
            let x = 36.0 + i as f32 * 36.0;
            p.tri([(x, 1160.0), (x + 20.0, 1118.0), (x + 38.0, 1118.0)], rgb(244, 186, 32));
            p.tri([(x, 1160.0), (x + 38.0, 1118.0), (x + 18.0, 1160.0)], rgb(244, 186, 32));
        }
        p.rect(30.0, 1108.0, 560.0, 3.0, rgb(244, 186, 32));
        p.rect(30.0, 1166.0, 560.0, 3.0, rgb(244, 186, 32));
    })
}

// ------------------------------------------------------------------ right lid decal

/// Vertical pitch of the fleet rows on the status panel.
fn fleet_pitch(count: usize) -> f32 {
    (590.0 / count.max(1) as f32).min(118.0)
}

fn fleet_row(count: usize, i: usize) -> f32 {
    444.0 + i as f32 * fleet_pitch(count)
}

/// Artwork position of lamp `k` of fleet row `i`.
pub fn fleet_lamp(count: usize, i: usize, k: usize) -> (f32, f32) {
    (366.0 + k as f32 * 38.0, fleet_row(count, i) + 2.0)
}

pub fn decal_right(fleet: &[ShipKind]) -> RenderTarget {
    let fleet = fleet.to_vec();
    paint_mip(620.0, 1200.0, 1.75, (1024, 2048), move |p| {
        panel_base(p, 620.0, 1200.0, 2200);
        let ink = rgb(240, 214, 140);
        // keypad housing
        p.rrect(140.0, 56.0, 340.0, 268.0, 20.0, shell(2, 4, 10));
        p.rrect(146.0, 62.0, 328.0, 256.0, 16.0, shell(10, 16, 30));
        p.bevel(150.0, 66.0, 320.0, 248.0, 2.0, Color::new(0.0, 0.0, 0.0, 0.5), Color::new(1.0, 1.0, 1.0, 0.1));
        for gy in 0..4 {
            for gx in 0..3 {
                let (x, y) = (200.0 + gx as f32 * 110.0, 108.0 + gy as f32 * 62.0);
                p.rrect(x - 40.0, y - 22.0, 84.0, 46.0, 10.0, Color::new(0.0, 0.0, 0.0, 0.6));
                p.rrect(x - 40.0, y - 24.0, 80.0, 44.0, 10.0, rgb(18, 76, 150));
                p.rrect(x - 37.0, y - 22.0, 74.0, 36.0, 8.0, rgb(52, 140, 226));
                p.rrect(x - 35.0, y - 21.0, 70.0, 15.0, 7.0, rgb(130, 200, 250));
                let lab = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "*", "0", "#"][gy * 3 + gx];
                p.text(lab, x, y - 2.0, 28.0, WHITE);
            }
        }
        p.text("COMMAND KEYPAD", 310.0, 340.0, 18.0, rgb(180, 170, 130));

        // fleet status
        p.plate(150.0, 360.0, 320.0, 36.0, 8.0);
        p.text("FLEET STATUS", 310.0, 379.0, 24.0, ink);
        let count = fleet.len();
        let tall = fleet_pitch(count) * 0.84;
        let k = (tall / 96.0).min(1.0);
        for (i, kind) in fleet.iter().enumerate() {
            let y = fleet_row(count, i);
            let len = kind.len() as usize;
            p.rrect(32.0, y - tall * 0.5, 556.0, tall, 14.0 * k, shell(2, 4, 10));
            p.rrect(37.0, y - tall * 0.5 + 4.0, 546.0, tall - 8.0, 11.0 * k, shell(24, 34, 58));
            p.text(&kind.name().to_uppercase(), 176.0, y - tall * 0.5 + 14.0 + 6.0 * k, (20.0 * k).max(14.0), ink);
            // plastic silhouette under the name, where there is room for it
            if tall > 60.0 {
                let sx = 66.0;
                let sw = 30.0 + len as f32 * 24.0;
                let hy = y + 14.0 * k;
                p.tri([(sx + sw, hy - 7.0), (sx + sw + 20.0, hy - 7.0), (sx + sw, hy + 10.0)], rgb(150, 156, 166));
                p.rect(sx, hy - 7.0, sw, 17.0, rgb(176, 182, 192));
                p.rect(sx, hy - 7.0, sw, 4.0, rgb(214, 218, 226));
                p.rect(sx, hy + 2.0, sw, 2.0, rgb(170, 40, 36));
                p.rect(sx + sw * 0.3, hy - 16.0, sw * 0.32, 10.0, rgb(160, 166, 176));
                p.rect(sx + sw * 0.4, hy - 23.0, sw * 0.12, 8.0, rgb(138, 144, 154));
            }
            for n in 0..len {
                let (x, ly) = fleet_lamp(count, i, n);
                let r = (17.0f32).min(tall * 0.36);
                p.circ(x, ly, r, shell(2, 4, 10));
                p.ring(x, ly, r, 2.0, rgb(86, 92, 108));
                p.circ(x, ly, r * 0.76, rgb(74, 18, 16));
            }
        }
        // speaker grille in a bezel
        p.rrect(110.0, 1022.0, 400.0, 108.0, 14.0, shell(2, 4, 10));
        p.bevel(114.0, 1026.0, 392.0, 100.0, 2.0, Color::new(0.0, 0.0, 0.0, 0.5), Color::new(1.0, 1.0, 1.0, 0.12));
        for gy in 0..4 {
            for gx in 0..13 {
                let x = 134.0 + gx as f32 * 29.5 + if gy % 2 == 1 { 14.0 } else { 0.0 };
                let y = 1044.0 + gy as f32 * 24.0;
                p.circ(x + 1.0, y + 1.5, 7.5, Color::new(1.0, 1.0, 1.0, 0.08));
                p.circ(x, y, 7.5, shell(1, 2, 6));
            }
        }
        // red stripe with serial plate
        for i in 0..16 {
            let x = 36.0 + i as f32 * 36.0;
            p.tri([(x, 1176.0), (x + 20.0, 1146.0), (x + 38.0, 1146.0)], rgb(228, 58, 48));
            p.tri([(x, 1176.0), (x + 38.0, 1146.0), (x + 18.0, 1176.0)], rgb(228, 58, 48));
        }
        p.text("UNIT 0451-B  /  FLEET LINK", 310.0, 1142.0, 14.0, rgb(150, 144, 118));
    })
}

// ------------------------------------------------------------------ console face

/// 26 x 3.6 units; px = (x + 13) * 80, py = (z - 0.8) * 80 in virtual units.
pub fn face() -> RenderTarget {
    paint_mip(2080.0, 288.0, 2.0, (4096, 512), |p| {
        let (w, h) = (2080.0, 288.0);
        p.vgrad(0.0, 0.0, w, h, shell(28, 38, 68), shell(12, 18, 34));
        p.brushed(0.0, 0.0, w, h, 1600, true);
        p.speckle(0.0, 0.0, w, h, 6500, shell(6, 10, 22), rgb(88, 104, 144));
        p.rrect(16.0, 12.0, w - 32.0, h - 24.0, 22.0, shell(6, 10, 22));
        p.rrect(22.0, 18.0, w - 44.0, h - 36.0, 18.0, shell(14, 22, 42));
        p.bevel(30.0, 24.0, w - 60.0, h - 48.0, 2.0, Color::new(1.0, 1.0, 1.0, 0.1), Color::new(0.0, 0.0, 0.0, 0.4));
        p.wear(34.0, 28.0, w - 68.0, h - 56.0, 420);
        let px = |x: f32| (x + 13.0) * 80.0;
        let pz = |z: f32| (z - 0.8) * 80.0;
        let ink = rgb(238, 228, 184);
        let dim = mix(ink, shell(20, 28, 50), 0.4);
        let s = strip();
        // rivet rows along top and bottom
        for i in 0..60 {
            let x = 60.0 + i as f32 * (w - 120.0) / 59.0;
            p.rivet(x, 32.0, 3.0);
            p.rivet(x, h - 32.0, 3.0);
        }
        // seams between sections
        for sx in [-5.9f32, 5.5, 9.1] {
            p.rect(px(sx) - 1.0, 40.0, 2.0, h - 80.0, Color::new(0.0, 0.0, 0.0, 0.55));
            p.rect(px(sx) + 1.0, 40.0, 1.0, h - 80.0, Color::new(1.0, 1.0, 1.0, 0.1));
        }
        // button plate
        p.rrect(px(-5.35), pz(0.95), 10.9 * 80.0 / 80.0 * 80.0, 2.95 * 80.0, 16.0, shell(2, 4, 10));
        p.rrect(px(-5.3), pz(1.0), 10.8 * 80.0, 2.85 * 80.0, 14.0, shell(10, 16, 32));
        p.bevel(px(-5.2), pz(1.1), 10.6 * 80.0, 2.65 * 80.0, 2.0, Color::new(0.0, 0.0, 0.0, 0.5), Color::new(1.0, 1.0, 1.0, 0.1));
        p.text("COORDINATE SELECT", px(0.0), pz(1.15), 18.0, ink);
        p.line(px(-5.0), pz(1.15), px(-2.6), pz(1.15), 1.5, dim);
        p.line(px(2.6), pz(1.15), px(5.0), pz(1.15), 1.5, dim);
        for (i, b) in s.btn.iter().enumerate() {
            let (x, y) = (px(b.x), pz(b.y));
            // recessed well with stepped rim
            p.circ(x, y, 45.0, shell(2, 4, 8));
            p.ring(x, y, 43.0, 2.0, shell(70, 82, 112));
            p.circ(x, y, 40.0, shell(8, 12, 22));
            p.circ(x, y, 36.0, shell(30, 36, 54));
            p.arc(x, y, 38.0, PI * 0.95, PI * 1.6, 2.5, Color::new(1.0, 1.0, 1.0, 0.1));
            let lab = format!("{}{}", (b'A' + i as u8) as char, i + 1);
            p.text(&lab, x, y + 62.0, 28.0, ink);
            // LED recess
            let ly = pz(b.y - 0.95);
            p.circ(x, ly, 14.0, shell(2, 4, 8));
            p.ring(x, ly, 13.0, 1.5, rgb(86, 98, 130));
            // bracket under the label
            p.line(x - 30.0, y + 80.0, x + 30.0, y + 80.0, 1.2, dim);
        }
        for (i, name) in ["ROW", "COL"].iter().enumerate() {
            let _ = i;
            let _ = name;
        }
        p.text("A-J  =  ROW", px(-4.1), pz(3.95), 16.0, dim);
        p.text("1-10  =  COLUMN", px(4.0), pz(3.95), 16.0, dim);
        // signal traces printed from each lamp down to its button, with solder pads
        for b in s.btn.iter() {
            let (x, y0, y1) = (px(b.x), pz(b.y - 0.95) + 17.0, pz(b.y) - 48.0);
            for dx in [-7.0f32, 7.0] {
                p.line(x + dx, y0, x + dx, y1, 1.4, Color::new(0.86, 0.7, 0.36, 0.5));
                p.circ(x + dx, y0, 2.6, Color::new(0.9, 0.76, 0.42, 0.8));
                p.circ(x + dx, y1, 2.6, Color::new(0.9, 0.76, 0.42, 0.8));
            }
        }
        // hazard chevrons either side of the fire button
        for side in [-1.0f32, 1.0] {
            let x = px(s.fire.x) + side * 94.0;
            p.rect(x - 11.0, pz(s.fire.y) - 74.0, 22.0, 148.0, shell(4, 6, 10));
            for k in 0..7 {
                let y = pz(s.fire.y) - 72.0 + k as f32 * 20.0;
                p.tri([(x - 10.0, y + 12.0), (x + 10.0, y), (x + 10.0, y + 9.0)], rgb(232, 178, 34));
                p.tri([(x - 10.0, y + 12.0), (x + 10.0, y + 9.0), (x - 10.0, y + 21.0)], rgb(232, 178, 34));
            }
        }
        // screws at the head and foot of every section seam
        for sx in [-5.9f32, 5.5, 9.1] {
            for y in [52.0, h - 52.0] {
                p.screw(px(sx), y, 7.0, sx + y * 0.01);
            }
        }
        // ON and FIRE
        p.circ(px(s.on.x), pz(s.on.y), 38.0, shell(2, 4, 8));
        p.ring(px(s.on.x), pz(s.on.y), 36.0, 2.0, shell(70, 82, 112));
        p.text("ON", px(s.on.x), pz(s.on.y) + 56.0, 26.0, ink);
        p.text("POWER", px(s.on.x), pz(s.on.y) - 50.0, 14.0, dim);
        p.circ(px(s.fire.x), pz(s.fire.y), 70.0, shell(2, 4, 8));
        p.ring(px(s.fire.x), pz(s.fire.y), 66.0, 3.0, rgb(200, 60, 50));
        p.ring(px(s.fire.x), pz(s.fire.y), 72.0, 1.5, shell(70, 82, 112));
        p.text("FIRE", px(s.fire.x), pz(s.fire.y) + 92.0, 28.0, ink);
        p.text("ENTER", px(s.fire.x), pz(s.fire.y) + 118.0, 18.0, dim);
        // display bezel with corner screws
        let (dx, dy, dw, dh) = (px(s.disp.x - s.disp_size.x * 0.5) - 24.0, pz(s.disp.y - s.disp_size.y * 0.5) - 24.0, s.disp_size.x * 80.0 + 48.0, s.disp_size.y * 80.0 + 48.0);
        p.rrect(dx - 4.0, dy - 4.0, dw + 8.0, dh + 8.0, 20.0, shell(2, 4, 8));
        p.rrect(dx, dy, dw, dh, 16.0, rgb(104, 110, 122));
        p.rrect(dx + 3.0, dy + 3.0, dw - 6.0, dh - 6.0, 14.0, rgb(150, 156, 170));
        p.rrect(dx + 8.0, dy + 8.0, dw - 16.0, dh - 16.0, 12.0, rgb(24, 26, 32));
        for (sx, sy) in [(dx + 14.0, dy + 14.0), (dx + dw - 14.0, dy + 14.0), (dx + 14.0, dy + dh - 14.0), (dx + dw - 14.0, dy + dh - 14.0)] {
            p.screw(sx, sy, 6.0, sx * 0.01);
        }
        p.text("TARGET", dx + dw * 0.5, dy - 12.0, 16.0, dim);
        // speaker grille
        p.rrect(px(9.6), pz(1.0), 3.5 * 80.0, 2.7 * 80.0 * 0.0 + 2.55 * 80.0, 12.0, shell(2, 4, 8));
        for gy in 0..7 {
            for gx in 0..9 {
                let x = px(9.85 + gx as f32 * 0.36) + if gy % 2 == 1 { 14.0 } else { 0.0 };
                let y = pz(1.25 + gy as f32 * 0.3);
                p.circ(x + 1.0, y + 1.5, 6.5, Color::new(1.0, 1.0, 1.0, 0.07));
                p.circ(x, y, 6.5, shell(1, 2, 6));
            }
        }
        // knob scales
        for (kx, label) in [(9.9f32, "VOLUME"), (11.6, "SKILL")] {
            let (x, y) = (px(kx), pz(3.4));
            for k in 0..=10 {
                let ang = PI * 0.8 + k as f32 / 10.0 * PI * 1.4;
                p.line(x + ang.cos() * 46.0, y + ang.sin() * 46.0, x + ang.cos() * (if k % 5 == 0 { 62.0 } else { 55.0 }), y + ang.sin() * (if k % 5 == 0 { 62.0 } else { 55.0 }), if k % 5 == 0 { 2.5 } else { 1.5 }, ink);
            }
            p.text(label, x, y - 74.0, 14.0, dim);
        }
        compass_card(p, px(COMPASS.0), pz(COMPASS.1));
        // plaque
        // below the button labels, which run to 236
        p.plate(px(0.5) - 200.0, 244.0, 400.0, 30.0, 8.0);
        p.text("ELECTRONIC NAVAL COMMAND", px(0.5), 260.0, 22.0, mix(ink, shell(20, 28, 50), 0.15));
        for (x, y) in [(40.0, 34.0), (w - 40.0, 34.0), (40.0, h - 34.0), (w - 40.0, h - 34.0)] {
            p.screw(x, y, 10.0, x * 0.01);
        }
        let _ = TAU;
    })
}

/// The printed card of the console compass, 1.06 console units in radius.
fn compass_card(p: &P, x: f32, y: f32) {
    let ink = rgb(44, 34, 24);
    let red = rgb(158, 40, 30);
    p.circ(x, y, 112.0, shell(2, 4, 8));
    p.circ(x, y, 90.0, rgb(214, 200, 162));
    p.circ(x, y, 84.0, rgb(236, 226, 196));
    p.ring(x, y, 82.0, 1.2, ink);
    p.ring(x, y, 70.0, 0.8, ink);
    for d in 0..72 {
        let a = d as f32 / 72.0 * TAU;
        let (inner, th) = if d % 6 == 0 { (68.0, 1.8) } else { (75.0, 0.9) };
        p.line(x + a.cos() * inner, y + a.sin() * inner, x + a.cos() * 82.0, y + a.sin() * 82.0, th, ink);
    }
    for k in 0..8 {
        let a = k as f32 / 8.0 * TAU - PI * 0.5;
        let len = if k % 2 == 0 { 46.0 } else { 30.0 };
        let tip = (x + a.cos() * len, y + a.sin() * len);
        let side = |s: f32| (x + (a + s).cos() * 10.0, y + (a + s).sin() * 10.0);
        p.tri([tip, side(PI * 0.5), (x, y)], if k == 0 { red } else { ink });
        p.tri([tip, side(-PI * 0.5), (x, y)], rgb(170, 150, 108));
    }
    for (k, letter) in ["N", "E", "S", "W"].iter().enumerate() {
        let a = k as f32 / 4.0 * TAU - PI * 0.5;
        p.text(letter, x + a.cos() * 58.0, y + a.sin() * 58.0, 22.0, if k == 0 { red } else { ink });
    }
}

// ------------------------------------------------------------------ tape measure

/// A steel tape for the board rims. 2400 x 80 covering board coordinates -1..11 (200 units per cell);
/// ticks hang from the bottom edge, which is laid toward the water.
pub fn tape(c: Tape) -> RenderTarget {
    paint_mip(2400.0, 80.0, 1.7, (4096, 128), move |p| {
        p.vgrad(0.0, 0.0, 2400.0, 80.0, c.top, c.bottom);
        p.brushed(0.0, 0.0, 2400.0, 80.0, 500, true);
        p.rect(0.0, 0.0, 2400.0, 3.0, c.edge);
        p.rect(0.0, 4.0, 2400.0, 2.0, mix(c.bottom, BLACK, 0.45));
        let ink = c.ink;
        for i in 0..=240 {
            let x = i as f32 * 10.0;
            let (len, th) = if i % 20 == 0 { (42.0, 5.0) } else if i % 10 == 0 { (32.0, 3.4) } else if i % 2 == 0 { (21.0, 2.2) } else { (13.0, 1.6) };
            p.line(x, 80.0, x, 80.0 - len, th, ink);
        }
        // numbers: ten units to a cell, red at the start, middle and end
        for n in 0..=10 {
            let x = 200.0 + n as f32 * 200.0;
            let col = if n % 5 == 0 { c.accent } else { ink };
            p.text(&(n * 10).to_string(), x + 27.0, 25.0, 38.0, col);
            if n < 10 {
                p.text("5", x + 100.0, 34.0, 23.0, ink);
                p.tri([(x + 92.0, 8.0), (x + 108.0, 8.0), (x + 100.0, 18.0)], c.accent);
            }
        }
        // riveted end hooks
        for x in [0.0f32, 2364.0] {
            p.rect(x, 0.0, 36.0, 80.0, rgb(150, 156, 166));
            p.rect(x + 3.0, 3.0, 30.0, 30.0, rgb(196, 202, 212));
            p.rivet(x + 18.0, 20.0, 7.0);
            p.rivet(x + 18.0, 58.0, 7.0);
        }
    })
}

// ------------------------------------------------------------------ the chart under the case

fn blob_coast(p: &P, cx: f32, cy: f32, r: f32, seed: f32) {
    let n = 72;
    let radius = |k: usize| {
        let a = k as f32 / n as f32 * TAU;
        r * (1.0 + 0.28 * (a * 3.0 + seed).sin() + 0.15 * (a * 7.0 + seed * 2.1).sin() + 0.07 * (a * 17.0 + seed * 3.3).sin())
    };
    let pt = |k: usize, s: f32| {
        let a = k as f32 / n as f32 * TAU;
        (cx + a.cos() * radius(k % n) * s, cy + a.sin() * radius(k % n) * s * 0.72)
    };
    // depth contours offshore
    for (s, al) in [(1.55f32, 0.16f32), (1.33, 0.24), (1.15, 0.34)] {
        for k in 0..n {
            if (k / 2) % 3 != 2 {
                let (a, b) = (pt(k, s), pt(k + 1, s));
                p.line(a.0, a.1, b.0, b.1, 1.4, Color::new(0.2, 0.32, 0.4, al));
            }
        }
    }
    for k in 0..n {
        p.tri([(cx, cy), pt(k, 1.0), pt(k + 1, 1.0)], rgb(190, 164, 112));
    }
    for k in 0..n {
        p.tri([(cx, cy), pt(k, 0.6), pt(k + 1, 0.6)], rgb(176, 152, 102));
        let (a, b) = (pt(k, 1.0), pt(k + 1, 1.0));
        p.line(a.0, a.1, b.0, b.1, 3.0, rgb(86, 64, 36));
    }
}

fn compass_rose(p: &P, x: f32, y: f32, r: f32) {
    let ink = rgb(70, 48, 28);
    let red = rgb(140, 44, 32);
    p.ring(x, y, r, 2.0, ink);
    p.ring(x, y, r * 0.86, 1.0, ink);
    for d in 0..72 {
        let a = d as f32 / 72.0 * TAU;
        let inner = if d % 9 == 0 { 0.72 } else { 0.86 };
        p.line(x + a.cos() * r * inner, y + a.sin() * r * inner, x + a.cos() * r, y + a.sin() * r, 1.0, ink);
    }
    for k in 0..16 {
        let a = k as f32 / 16.0 * TAU - PI * 0.5;
        let len = if k % 4 == 0 { 1.28 } else if k % 2 == 0 { 0.82 } else { 0.55 };
        let tip = (x + a.cos() * r * len, y + a.sin() * r * len);
        let side = |s: f32| (x + (a + s).cos() * r * 0.14, y + (a + s).sin() * r * 0.14);
        p.tri([tip, side(PI * 0.5), (x, y)], if k % 4 == 0 { red } else { ink });
        p.tri([tip, side(-PI * 0.5), (x, y)], rgb(226, 208, 166));
    }
    p.circ(x, y, r * 0.07, ink);
    p.text("N", x, y - r * 1.46, r * 0.34, ink);
}

/// An old sea chart, 1600 x 1120.
pub fn chart() -> RenderTarget {
    paint_k(1600.0, 1120.0, 1.25, |p| {
        let ink = rgb(70, 48, 28);
        p.vgrad(0.0, 0.0, 1600.0, 1120.0, rgb(216, 196, 150), rgb(200, 178, 132));
        for _ in 0..260 {
            let (x, y) = (gen_range(0.0, 1600.0), gen_range(0.0, 1120.0));
            p.circ(x, y, gen_range(12.0, 90.0), Color::new(0.42, 0.28, 0.1, gen_range(0.012, 0.035)));
        }
        p.speckle(0.0, 0.0, 1600.0, 1120.0, 9000, rgb(110, 86, 50), rgb(244, 230, 192));
        // graticule
        for i in 1..16 {
            p.line(i as f32 * 100.0, 40.0, i as f32 * 100.0, 1080.0, 1.0, Color::new(0.3, 0.22, 0.12, 0.28));
        }
        for i in 1..11 {
            p.line(40.0, i as f32 * 100.0 + 10.0, 1560.0, i as f32 * 100.0 + 10.0, 1.0, Color::new(0.3, 0.22, 0.12, 0.28));
        }
        // rhumb lines
        for (x, y) in [(190.0f32, 880.0f32), (1420.0, 240.0)] {
            for k in 0..32 {
                let a = k as f32 / 32.0 * TAU;
                p.line(x, y, x + a.cos() * 900.0, y + a.sin() * 900.0, 0.8, Color::new(0.45, 0.2, 0.12, if k % 4 == 0 { 0.34 } else { 0.18 }));
            }
        }
        for (x, y, r, s) in [(120.0, 140.0, 150.0, 1.0), (1500.0, 950.0, 190.0, 2.7), (1480.0, 560.0, 70.0, 4.1), (110.0, 520.0, 90.0, 5.6), (820.0, 90.0, 80.0, 0.4), (620.0, 1070.0, 110.0, 3.2)] {
            blob_coast(p, x, y, r, s);
        }
        for _ in 0..420 {
            let (x, y) = (gen_range(60.0, 1540.0), gen_range(60.0, 1060.0));
            p.text(&(gen_range(3, 99) as i32).to_string(), x, y, 15.0, Color::new(0.27, 0.19, 0.1, 0.6));
        }
        compass_rose(p, 190.0, 880.0, 105.0);
        compass_rose(p, 1420.0, 240.0, 88.0);
        // a plotted course with fix marks
        let course = [(90.0f32, 330.0f32), (230.0, 420.0), (180.0, 640.0), (90.0, 730.0)];
        for w in course.windows(2) {
            for s in 0..14 {
                if s % 2 == 0 {
                    let (a, b) = (s as f32 / 14.0, (s + 1) as f32 / 14.0);
                    p.line(w[0].0 + (w[1].0 - w[0].0) * a, w[0].1 + (w[1].1 - w[0].1) * a, w[0].0 + (w[1].0 - w[0].0) * b, w[0].1 + (w[1].1 - w[0].1) * b, 3.5, rgb(150, 36, 28));
                }
            }
        }
        for (x, y) in course {
            p.ring(x, y, 11.0, 3.0, rgb(150, 36, 28));
            p.circ(x, y, 3.0, rgb(150, 36, 28));
        }
        // title cartouche
        p.rect(1270.0, 740.0, 270.0, 90.0, rgb(224, 208, 166));
        p.bevel(1270.0, 740.0, 270.0, 90.0, 3.0, ink, ink);
        p.bevel(1278.0, 748.0, 254.0, 74.0, 1.0, ink, ink);
        p.text("SECTOR CHART No. 7", 1405.0, 775.0, 27.0, ink);
        p.text("SOUNDINGS IN FATHOMS", 1405.0, 805.0, 18.0, ink);
        // neat line with a black and white scale border
        for i in 0..64 {
            let c = if i % 2 == 0 { ink } else { rgb(236, 222, 184) };
            p.rect(24.0 + i as f32 * 24.25, 20.0, 24.25, 10.0, c);
            p.rect(24.0 + i as f32 * 24.25, 1090.0, 24.25, 10.0, c);
        }
        for i in 0..44 {
            let c = if i % 2 == 0 { ink } else { rgb(236, 222, 184) };
            p.rect(20.0, 24.0 + i as f32 * 24.35, 10.0, 24.35, c);
            p.rect(1570.0, 24.0 + i as f32 * 24.35, 10.0, 24.35, c);
        }
        p.bevel(40.0, 40.0, 1520.0, 1040.0, 2.0, ink, ink);
        // fold creases
        for x in [533.0f32, 1066.0] {
            p.rect(x - 3.0, 0.0, 3.0, 1120.0, Color::new(1.0, 0.97, 0.85, 0.28));
            p.rect(x, 0.0, 3.0, 1120.0, Color::new(0.25, 0.16, 0.06, 0.22));
        }
        p.rect(0.0, 558.0, 1600.0, 3.0, Color::new(1.0, 0.97, 0.85, 0.28));
        p.rect(0.0, 561.0, 1600.0, 3.0, Color::new(0.25, 0.16, 0.06, 0.22));
    })
}

// ------------------------------------------------------------------ name plates

/// Three stacked brass name plates, 1024 x 384: enemy waters, fire control, radar link.
pub fn plates() -> RenderTarget {
    paint_k(1024.0, 384.0, 1.0, |p| {
        for (i, label) in ["ENEMY WATERS", "FIRE CONTROL", "RADAR LINK"].iter().enumerate() {
            let y = i as f32 * 128.0;
            p.vgrad(0.0, y, 1024.0, 128.0, rgb(214, 178, 100), rgb(142, 108, 48));
            p.brushed(0.0, y, 1024.0, 128.0, 260, true);
            p.bevel(5.0, y + 5.0, 1014.0, 118.0, 5.0, rgb(250, 226, 162), rgb(80, 58, 22));
            p.bevel(20.0, y + 20.0, 984.0, 88.0, 3.0, rgb(80, 58, 22), rgb(250, 226, 162));
            p.text(label, 514.0, y + 66.0, 82.0, rgb(255, 236, 180));
            p.text(label, 512.0, y + 63.0, 82.0, rgb(48, 32, 10));
            for x in [52.0f32, 972.0] {
                p.screw(x, y + 64.0, 17.0, x * 0.01 + i as f32);
            }
        }
    })
}

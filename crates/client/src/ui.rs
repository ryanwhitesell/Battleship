//! Pointer input (mouse and touch unified) and tiny immediate-mode widgets.

use macroquad::prelude::*;

#[derive(Clone, Copy, Default)]
pub struct Input {
    pub pos: Vec2,
    pub down: bool,
    pub pressed: bool,
    pub released: bool,
    pub press_pos: Vec2,
}

impl Input {
    /// Touch and mouse feed the same struct, so no game code cares which it is.
    pub fn poll(prev: &Input) -> Input {
        let (mx, my) = mouse_position();
        let mut i = Input {
            pos: vec2(mx, my),
            down: is_mouse_button_down(MouseButton::Left),
            pressed: is_mouse_button_pressed(MouseButton::Left),
            released: is_mouse_button_released(MouseButton::Left),
            press_pos: prev.press_pos,
        };
        if let Some(t) = touches().first() {
            i.pos = t.position;
            match t.phase {
                TouchPhase::Started => {
                    i.pressed = true;
                    i.down = true;
                }
                TouchPhase::Moved | TouchPhase::Stationary => i.down = true,
                TouchPhase::Ended | TouchPhase::Cancelled => i.released = true,
            }
        }
        if i.pressed {
            i.press_pos = i.pos;
        }
        i
    }

    pub fn tapped_in(&self, r: Rect) -> bool {
        self.released && r.contains(self.press_pos) && r.contains(self.pos)
    }
}

pub fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgba(r, g, b, 255)
}

pub fn alpha(c: Color, a: f32) -> Color {
    Color::new(c.r, c.g, c.b, c.a * a)
}

pub fn lerp_c(a: Color, b: Color, t: f32) -> Color {
    Color::new(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t, a.a + (b.a - a.a) * t)
}

pub fn fill_round(x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
    let r = r.min(w / 2.0).min(h / 2.0);
    draw_rectangle(x + r, y, w - 2.0 * r, h, c);
    draw_rectangle(x, y + r, r, h - 2.0 * r, c);
    draw_rectangle(x + w - r, y + r, r, h - 2.0 * r, c);
    draw_circle(x + r, y + r, r, c);
    draw_circle(x + w - r, y + r, r, c);
    draw_circle(x + r, y + h - r, r, c);
    draw_circle(x + w - r, y + h - r, r, c);
}

pub fn grad_v(x: f32, y: f32, w: f32, h: f32, top: Color, bot: Color) {
    let n = 48;
    let sh = h / n as f32;
    for i in 0..n {
        let t = (i as f32 + 0.5) / n as f32;
        draw_rectangle(x, y + sh * i as f32, w, sh + 1.0, lerp_c(top, bot, t));
    }
}

/// Sizes glyphs are actually rasterised at. Anything else is a scaled copy of one of these.
///
/// The font atlas is rebuilt whenever it meets a new size, and rebuilding it part-way through
/// a frame corrupts the text already queued. Sizes here follow the window, zoom and animation,
/// so without this the interface would glitch whenever one of them moved.
const RASTER: [u16; 6] = [16, 22, 30, 42, 58, 80];

fn raster(size: f32) -> (u16, f32) {
    let base = RASTER.iter().copied().find(|r| *r as f32 >= size * 0.92).unwrap_or(RASTER[RASTER.len() - 1]);
    (base, size.max(1.0) / base as f32)
}

/// Fills the font atlas with every glyph the interface uses. Call before anything is drawn.
pub fn warm_font() {
    let mut chars: String = (32u8..127).map(|c| c as char).collect();
    chars.push_str("\u{b7}\u{2014}\u{2026}\u{2019}");
    for size in RASTER {
        measure_text(&chars, None, size, 1.0);
    }
}

pub fn measure(s: &str, size: f32) -> TextDimensions {
    let (base, scale) = raster(size);
    measure_text(s, None, base, scale)
}

pub fn label(s: &str, x: f32, y: f32, size: f32, col: Color) {
    let (base, scale) = raster(size);
    draw_text_ex(s, x, y, TextParams { font_size: base, font_scale: scale, color: col, ..Default::default() });
}

pub fn text_c(s: &str, cx: f32, cy: f32, size: f32, col: Color) {
    let d = measure(s, size);
    let (x, y) = ((cx - d.width / 2.0).round(), (cy + size * 0.32).round());
    if size >= 22.0 {
        // soft shadow keeps headings readable over clouds and bright water
        label(s, x + 1.5, y + 1.5, size, Color::new(0.0, 0.0, 0.0, 0.4 * col.a));
    }
    label(s, x, y, size, col);
}

pub fn text_l(s: &str, x: f32, cy: f32, size: f32, col: Color) {
    label(s, x.round(), (cy + size * 0.32).round(), size, col);
}

pub struct Btn {
    pub fill: Color,
    pub text: Color,
}

pub fn button(inp: &Input, r: Rect, label: &str, enabled: bool, style: &Btn, size: f32) -> bool {
    let hot = enabled && inp.down && r.contains(inp.press_pos) && r.contains(inp.pos);
    let base = if enabled { style.fill } else { Color::new(0.35, 0.38, 0.42, 0.85) };
    let body = if hot { lerp_c(base, BLACK, 0.25) } else { base };
    fill_round(r.x, r.y + 3.0, r.w, r.h, 12.0, Color::new(0.0, 0.0, 0.0, 0.35));
    fill_round(r.x, r.y, r.w, r.h, 12.0, body);
    fill_round(r.x + 2.0, r.y + 2.0, r.w - 4.0, r.h * 0.45, 10.0, Color::new(1.0, 1.0, 1.0, 0.10));
    let tc = if enabled { style.text } else { Color::new(0.8, 0.82, 0.85, 0.8) };
    text_c(label, r.x + r.w / 2.0, r.y + r.h / 2.0, size, tc);
    enabled && inp.tapped_in(r)
}

/// A colour for each seat of an arena.
pub fn slot_col(i: usize) -> Color {
    [
        rgb(235, 84, 84),
        rgb(84, 160, 240),
        rgb(98, 210, 120),
        rgb(245, 200, 70),
        rgb(190, 110, 235),
        rgb(70, 215, 215),
        rgb(245, 140, 60),
        rgb(236, 130, 190),
    ][i % 8]
}

/// A colour for each arena team.
pub fn team_col(t: u8) -> Color {
    [rgb(190, 60, 60), rgb(50, 110, 200), rgb(50, 150, 90), rgb(190, 150, 40)][t as usize % 4]
}

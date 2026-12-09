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
        if let Some(t) = screen_touches().first() {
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

/// Active touches in the same units as `mouse_position` and `screen_width`.
/// Macroquad reports them in physical pixels, which is off by the display scale on tablets.
pub fn screen_touches() -> Vec<Touch> {
    let scale = screen_dpi_scale();
    let mut ts = touches();
    for t in &mut ts {
        t.position /= scale;
    }
    ts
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
    // three rectangles and four corner fans that only touch at their edges, so translucent
    // colours never double up where shapes would overlap
    draw_rectangle(x + r, y, w - 2.0 * r, h, c);
    draw_rectangle(x, y + r, r, h - 2.0 * r, c);
    draw_rectangle(x + w - r, y + r, r, h - 2.0 * r, c);
    let steps = ((r * 0.6) as usize).clamp(4, 10);
    for (cx, cy, a0) in [
        (x + r, y + r, std::f32::consts::PI),
        (x + w - r, y + r, std::f32::consts::PI * 1.5),
        (x + w - r, y + h - r, 0.0),
        (x + r, y + h - r, std::f32::consts::PI * 0.5),
    ] {
        for i in 0..steps {
            let (t0, t1) = (a0 + std::f32::consts::FRAC_PI_2 * i as f32 / steps as f32, a0 + std::f32::consts::FRAC_PI_2 * (i + 1) as f32 / steps as f32);
            draw_triangle(vec2(cx, cy), vec2(cx + r * t0.cos(), cy + r * t0.sin()), vec2(cx + r * t1.cos(), cy + r * t1.sin()), c);
        }
    }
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
    let base = if enabled { style.fill } else { Color::new(0.24, 0.27, 0.32, 0.9) };
    let body = if hot { lerp_c(base, BLACK, 0.22) } else { base };
    let dy = if hot { 1.5 } else { 0.0 };
    let rad = (r.h * 0.28).clamp(8.0, 18.0);
    fill_round(r.x, r.y + 4.0, r.w, r.h, rad, Color::new(0.0, 0.0, 0.0, 0.28));
    // a hairline edge in a lighter tint of the fill, then the face and a soft sheen on its upper half
    fill_round(r.x, r.y + dy, r.w, r.h, rad, lerp_c(body, WHITE, if enabled { 0.30 } else { 0.10 }));
    fill_round(r.x + 1.5, r.y + 1.5 + dy, r.w - 3.0, r.h - 3.0, rad - 1.0, body);
    fill_round(r.x + 3.0, r.y + 3.0 + dy, r.w - 6.0, (r.h - 6.0) * 0.46, (rad - 3.0).max(4.0), Color::new(1.0, 1.0, 1.0, if enabled { 0.09 } else { 0.04 }));
    let tc = if enabled { style.text } else { Color::new(0.7, 0.73, 0.78, 0.8) };
    text_c(label, r.x + r.w / 2.0, r.y + r.h / 2.0 + dy, size, tc);
    enabled && inp.tapped_in(r)
}

/// A frosted dark panel: the common background for lists, dialogs and chips.
pub fn panel(x: f32, y: f32, w: f32, h: f32, r: f32) {
    let r = r.max(6.0);
    fill_round(x, y + 3.0, w, h, r, Color::new(0.0, 0.0, 0.0, 0.22));
    fill_round(x, y, w, h, r, Color::new(0.55, 0.75, 1.0, 0.16));
    fill_round(x + 1.0, y + 1.0, w - 2.0, h - 2.0, r - 1.0, Color::new(0.02, 0.06, 0.12, 0.74));
}

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Menu,
    Sound(bool),
    View,
}

/// A round icon button drawn from simple shapes (no font or image needed).
pub fn icon_button(inp: &Input, r: Rect, icon: Icon, active: bool) -> bool {
    let hot = inp.down && r.contains(inp.press_pos) && r.contains(inp.pos);
    let c = vec2(r.x + r.w / 2.0, r.y + r.h / 2.0);
    let rad = r.w.min(r.h) / 2.0;
    let base = if active { Color::new(0.14, 0.40, 0.60, 0.92) } else { Color::new(0.03, 0.07, 0.13, 0.74) };
    draw_circle(c.x, c.y + 2.0, rad, Color::new(0.0, 0.0, 0.0, 0.25));
    draw_circle(c.x, c.y, rad, Color::new(0.6, 0.8, 1.0, 0.28));
    draw_circle(c.x, c.y, rad - 1.5, if hot { lerp_c(base, WHITE, 0.16) } else { base });
    let ink = Color::new(0.94, 0.97, 1.0, 0.95);
    let u = rad * 0.5;
    match icon {
        Icon::Menu => {
            for dy in [-0.55f32, 0.0, 0.55] {
                draw_rectangle(c.x - u, c.y + dy * u - u * 0.09, u * 2.0, u * 0.18, ink);
            }
        }
        Icon::Sound(on) => {
            draw_rectangle(c.x - u * 0.95, c.y - u * 0.3, u * 0.55, u * 0.6, ink);
            draw_triangle(vec2(c.x - u * 0.4, c.y - u * 0.3), vec2(c.x - u * 0.4, c.y + u * 0.3), vec2(c.x + u * 0.15, c.y), ink);
            draw_triangle(vec2(c.x - u * 0.4, c.y - u * 0.3), vec2(c.x + u * 0.15, c.y - u * 0.75), vec2(c.x + u * 0.15, c.y), ink);
            draw_triangle(vec2(c.x - u * 0.4, c.y + u * 0.3), vec2(c.x + u * 0.15, c.y + u * 0.75), vec2(c.x + u * 0.15, c.y), ink);
            if on {
                draw_circle_lines(c.x + u * 0.1, c.y, u * 0.9, 1.8, ink);
            } else {
                draw_line(c.x + u * 0.4, c.y - u * 0.6, c.x + u * 1.2, c.y + u * 0.6, 2.2, Color::new(1.0, 0.45, 0.4, 1.0));
            }
        }
        Icon::View => {
            draw_rectangle_lines(c.x - u, c.y - u * 0.75, u * 1.3, u * 1.2, 1.8, ink);
            draw_rectangle_lines(c.x - u * 0.3, c.y - u * 0.45, u * 1.3, u * 1.2, 1.8, ink);
        }
    }
    inp.tapped_in(r)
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

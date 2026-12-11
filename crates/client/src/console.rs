//! The electronic-battleship console: painted textures and the case, lid, control console,
//! peg bins and room around it.
//!
//! Textures are painted once at start-up into render targets with macroquad's 2D drawing,
//! then applied to quads, so the printed panels, decals and wood grain cost almost nothing per frame.

use crate::fx::{Shaders, Water};
use crate::world3d::{swells, vnoise, basis, frame, Frame, lid_hinge, lid_up, lit, mix, rgb, Cam, Mb, Side, LID_TILT};
use battleship_core::{Coord, Orient, ShipKind};
use crate::scheme::shell;
use macroquad::prelude::*;
use macroquad::rand::gen_range;
use std::f32::consts::{PI, TAU};

// ------------------------------------------------------------------ painting helpers

/// Flip the V coordinate if render-target textures come out upside down on this backend.
const FLIP_V: bool = false;

pub fn uv(u: f32, v: f32) -> Vec2 {
    if FLIP_V {
        vec2(u, 1.0 - v)
    } else {
        vec2(u, v)
    }
}

fn paint(w: u32, h: u32, f: impl FnOnce(f32, f32)) -> RenderTarget {
    let rt = render_target(w, h);
    rt.texture.set_filter(FilterMode::Linear);
    let cam = Camera2D {
        zoom: vec2(2.0 / w as f32, 2.0 / h as f32),
        target: vec2(w as f32 * 0.5, h as f32 * 0.5),
        render_target: Some(rt.clone()),
        ..Default::default()
    };
    set_camera(&cam);
    clear_background(BLACK);
    f(w as f32, h as f32);
    set_default_camera();
    rt
}

fn ptext(s: &str, cx: f32, cy: f32, size: f32, col: Color) {
    let d = measure_text(s, None, size as u16, 1.0);
    draw_text(s, (cx - d.width / 2.0).round(), (cy + d.height / 2.0 - d.offset_y * 0.0).round(), size, col);
}

fn speckle(x: f32, y: f32, w: f32, h: f32, n: usize, lo: Color, hi: Color) {
    for _ in 0..n {
        let (px, py) = (gen_range(x, x + w), gen_range(y, y + h));
        let c = mix(lo, hi, gen_range(0.0, 1.0));
        draw_rectangle(px, py, gen_range(1.0, 2.6), gen_range(1.0, 2.6), Color::new(c.r, c.g, c.b, gen_range(0.15, 0.5)));
    }
}

fn vgrad(x: f32, y: f32, w: f32, h: f32, top: Color, bot: Color) {
    let n = (h / 4.0).max(2.0) as i32;
    for i in 0..n {
        let t = i as f32 / n as f32;
        draw_rectangle(x, y + t * h, w, h / n as f32 + 1.0, mix(top, bot, t));
    }
}

fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
    draw_rectangle(x + r, y, w - 2.0 * r, h, c);
    draw_rectangle(x, y + r, w, h - 2.0 * r, c);
    for (cx, cy) in [(x + r, y + r), (x + w - r, y + r), (x + r, y + h - r), (x + w - r, y + h - r)] {
        draw_circle(cx, cy, r, c);
    }
}

// ------------------------------------------------------------------ assets

/// The render targets must stay alive: dropping one deletes its texture.
pub struct Assets {
    pub board: RenderTarget,
    pub decal_l: RenderTarget,
    pub decal_r: RenderTarget,
    pub face: RenderTarget,
    pub wood: RenderTarget,
    pub chart: RenderTarget,
    pub tape: RenderTarget,
    pub tape_sea: RenderTarget,
    pub plates: RenderTarget,
    pub shaders: Shaders,
    /// Square count the board art was painted for.
    squares: i32,
    /// Enemy classes listed on the status panel.
    pub enemy: Vec<ShipKind>,
}

pub const NAVY: (u8, u8, u8) = (22, 32, 58);


/// Wooden table: long grain with plank seams. Tiled across the table.
fn paint_wood() -> RenderTarget {
    paint(1024, 1024, |w, h| {
        draw_rectangle(0.0, 0.0, w, h, rgb(92, 56, 34));
        for i in 0..520 {
            let y = gen_range(0.0, h);
            let c = mix(rgb(40, 22, 12), rgb(150, 94, 56), gen_range(0.0, 1.0));
            let wave = gen_range(0.0, 6.0);
            let (mut x0, mut y0) = (0.0f32, y);
            for k in 1..=16 {
                let x1 = k as f32 / 16.0 * w;
                let y1 = y + (k as f32 * 0.6 + i as f32).sin() * wave;
                draw_line(x0, y0, x1, y1, gen_range(1.0, 3.2), Color::new(c.r, c.g, c.b, gen_range(0.15, 0.45)));
                x0 = x1;
                y0 = y1;
            }
        }
        for k in 0..4 {
            let y = k as f32 * 256.0;
            draw_line(0.0, y, w, y, 5.0, rgb(52, 30, 14));
            draw_line(0.0, y + 3.0, w, y + 3.0, 2.0, Color::new(1.0, 0.85, 0.6, 0.25));
        }
        for _ in 0..5 {
            let (x, y) = (gen_range(60.0, w - 60.0), gen_range(40.0, h - 40.0));
            for r in 0..6 {
                draw_ellipse(x, y, 40.0 - r as f32 * 6.0, 12.0 - r as f32 * 1.7, 0.0, Color::new(0.25, 0.13, 0.05, 0.16));
            }
        }
        // darken the seams at the left/right edges slightly so the tiling hides
        for i in 0..8 {
            let a = 0.05 * (1.0 - i as f32 / 8.0);
            draw_rectangle(i as f32 * 2.0, 0.0, 2.0, h, Color::new(0.0, 0.0, 0.0, a));
            draw_rectangle(w - i as f32 * 2.0 - 2.0, 0.0, 2.0, h, Color::new(0.0, 0.0, 0.0, a));
        }
    })
}

impl Assets {
    /// Repaints whatever depends on the match: the board legends and the enemy fleet panel.
    /// Call at the start of a frame, before anything is queued for drawing.
    pub fn sync(&mut self, enemy: &[ShipKind]) {
        let squares = crate::world3d::board();
        if squares != self.squares {
            self.board = crate::paint::board(squares as usize);
            self.squares = squares;
        }
        if enemy != self.enemy.as_slice() {
            self.decal_r = crate::paint::decal_right(enemy);
            self.enemy = enemy.to_vec();
        }
    }

    pub fn new() -> Self {
        let squares = crate::world3d::board();
        let enemy = ShipKind::CLASSIC.to_vec();
        Assets { squares, board: crate::paint::board(squares as usize), decal_l: crate::paint::decal_left(), decal_r: crate::paint::decal_right(&enemy), enemy, face: crate::paint::face(), wood: paint_wood(), chart: crate::paint::chart(), tape: crate::paint::tape(crate::scheme::console_tape()), tape_sea: crate::paint::tape(crate::scheme::sea_tape()), plates: crate::paint::plates(), shaders: Shaders::new() }
    }
}

// ------------------------------------------------------------------ the strip

/// What the lid's instruments are showing.
#[derive(Default)]
pub struct Telemetry {
    /// Every shot you have taken: target and whether it hit.
    pub shots: Vec<(Coord, bool)>,
    /// The square being aimed at.
    pub aim: Option<Coord>,
    /// Flight progress of the nearest incoming shot.
    pub incoming: Option<f32>,
    /// Needles and bars, each 0..1: enemy hull, your hull, accuracy, readiness.
    pub gauges: [f32; 4],
    /// Your fleet, for the rack beside the tray.
    pub fleet: Vec<ShipKind>,
}

pub enum StripHit {
    Button(usize),
    Fire,
    On,
}

pub struct Strip {
    pub btn: [Vec2; 10],
    pub fire: Vec2,
    pub on: Vec2,
    pub disp: Vec2,
    pub disp_size: Vec2,
}

/// Height of the console top, where the buttons sit.
pub const STRIP_Y: f32 = 0.98;

pub fn strip() -> Strip {
    let mut btn = [Vec2::ZERO; 10];
    for (i, b) in btn.iter_mut().enumerate() {
        *b = vec2(-4.2 + i as f32 * 0.95, 2.75);
    }
    Strip { btn, fire: vec2(8.5, 2.65), on: vec2(6.3, 2.75), disp: vec2(-8.2, 2.6), disp_size: vec2(4.6, 2.3) }
}

impl Strip {
    pub fn pick(&self, cam: &Cam, s: Vec2) -> Option<StripHit> {
        let p = cam.plane_hit(s, vec3(0.0, STRIP_Y, 0.0), Vec3::Y)?;
        let g = vec2(p.x, p.z);
        if g.distance(self.fire) < 0.8 {
            return Some(StripHit::Fire);
        }
        if g.distance(self.on) < 0.5 {
            return Some(StripHit::On);
        }
        for (i, b) in self.btn.iter().enumerate() {
            if g.distance(*b) < 0.48 {
                return Some(StripHit::Button(i));
            }
        }
        None
    }
}

// ------------------------------------------------------------------ geometry helpers

/// Deterministic hash noise, so scenery doesn't flicker from frame to frame.
fn hr(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B1) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x & 0xFFFF) as f32 / 65535.0
}

/// Oriented box (no bottom face): centre, unit axes and half sizes.
fn obox(mb: &mut Mb, c: Vec3, ax: Vec3, ay: Vec3, az: Vec3, h: Vec3, col: Color) {
    let p = |sx: f32, sy: f32, sz: f32| c + ax * (h.x * sx) + ay * (h.y * sy) + az * (h.z * sz);
    mb.quad_n([p(-1.0, 1.0, -1.0), p(1.0, 1.0, -1.0), p(1.0, 1.0, 1.0), p(-1.0, 1.0, 1.0)], col, 0.0, ay);
    mb.quad_n([p(-1.0, -1.0, 1.0), p(1.0, -1.0, 1.0), p(1.0, 1.0, 1.0), p(-1.0, 1.0, 1.0)], col, 0.0, az);
    mb.quad_n([p(-1.0, -1.0, -1.0), p(1.0, -1.0, -1.0), p(1.0, 1.0, -1.0), p(-1.0, 1.0, -1.0)], mix(col, BLACK, 0.12), 0.0, -az);
    mb.quad_n([p(1.0, -1.0, -1.0), p(1.0, -1.0, 1.0), p(1.0, 1.0, 1.0), p(1.0, 1.0, -1.0)], mix(col, BLACK, 0.06), 0.0, ax);
    mb.quad_n([p(-1.0, -1.0, -1.0), p(-1.0, -1.0, 1.0), p(-1.0, 1.0, 1.0), p(-1.0, 1.0, -1.0)], mix(col, BLACK, 0.2), 0.0, -ax);
}

fn tex_quad(mb: &mut Mb, id: u32, tex: &Texture2D, p: [Vec3; 4], n: Vec3, uv0: Vec2, uv1: Vec2) {
    let col = lit(WHITE, n, 0.0);
    let col = Color::new(col.r.min(1.0), col.g.min(1.0), col.b.min(1.0), 1.0);
    // uv0 = top-left, uv1 = bottom-right of the texture region
    let uvs = [uv(uv0.x, uv0.y), uv(uv1.x, uv0.y), uv(uv1.x, uv1.y), uv(uv0.x, uv1.y)];
    mb.quad_uv(id, tex, p, uvs, col);
}

// ------------------------------------------------------------------ the scene

/// Everything static-ish: room, case, lid, console, bins and trays. Call once per frame.
pub fn draw_scene(mb: &mut Mb, cam: &Cam, a: &Assets, t: f32, lit_row: Option<usize>, lit_col: Option<usize>, sunk: &[f32], detail: bool, grid: bool, tel: &Telemetry) {

    crate::table::draw(mb, cam, a, t);

    // ---- case base: stepped body, rim lines, feet
    let navy = shell(NAVY.0, NAVY.1, NAVY.2);
    let navy2 = shell(30, 42, 74);
    mb.cuboid(vec3(0.0, -0.4, 7.6), vec3(13.4, 0.4, 9.0), navy);
    mb.cuboid(vec3(0.0, 0.2, 7.6), vec3(13.2, 0.2, 8.8), navy2);
    let rim = shell(60, 76, 116);
    for (cx, cz, hx, hz) in [(0.0, -1.1, 13.0, 0.12), (0.0, 16.3, 13.0, 0.12), (-12.9, 7.6, 0.12, 8.7), (12.9, 7.6, 0.12, 8.7)] {
        mb.cuboid(vec3(cx, 0.43, cz), vec3(hx, 0.02, hz), rim);
    }
    for (fx, fz) in [(-12.2, -0.4), (12.2, -0.4), (-12.2, 15.6), (12.2, 15.6)] {
        mb.prism(vec3(fx, -1.0, fz), 0.55, 0.5, 0.25, 14, rgb(14, 14, 18), 0.0);
    }
    // vents and a carry-handle recess on the front
    for k in 0..12 {
        mb.cuboid(vec3(-8.0 + k as f32 * 0.45, 0.05, 16.62), vec3(0.12, 0.2, 0.02), shell(6, 8, 14));
    }
    mb.cuboid(vec3(9.0, 0.05, 16.62), vec3(2.2, 0.22, 0.03), shell(12, 16, 30));
    mb.cuboid(vec3(9.0, 0.05, 16.66), vec3(2.0, 0.1, 0.02), shell(40, 50, 80));

    // ---- own tray: a textured panel in a navy rim
    let tray = frame(true, cam.portrait, Side::Own);
    let corners = [tray.point(-1.0, -1.0), tray.point(11.0, -1.0), tray.point(11.0, 11.0), tray.point(-1.0, 11.0)];
    tex_quad(mb, 2, &a.board.texture, corners, Vec3::Y, vec2(0.0, 0.0), vec2(1.0, 1.0));
    pool(a, cam, &tray, 0.015, t, grid, detail);
    if detail {
        draw_relief(mb, &tray, 0.0);
    }
    // rim of the tray
    let rimc = shell(26, 36, 64);
    let rh = 0.14;
    for (c, h) in [
        (tray.point(5.0, -1.25), vec3(6.4, rh, 0.25)),
        (tray.point(5.0, 11.25), vec3(6.4, rh, 0.25)),
        (tray.point(-1.25, 5.0), vec3(0.25, rh, 6.0)),
        (tray.point(11.25, 5.0), vec3(0.25, rh, 6.0)),
    ] {
        mb.cuboid(c + vec3(0.0, rh - 0.06, 0.0), h, rimc);
    }
    rim_dressing(mb, &a.tape.texture, 7, &tray, 1.25, 0.225, 1.0);
    if detail {
        border_trim(mb, cam, &tray, 1.25, 0.225, 0.0, t, None, None);
    }

    // ---- peg bins and the ship dock beside the tray
    draw_bins(mb);
    draw_dock(mb, &tel.fleet);

    // ---- control console
    draw_console(mb, cam, a, t, lit_row, lit_col, detail);

    // ---- lid with the upright enemy board
    if detail {
        case_trim(mb, t);
    }
    draw_lid(mb, a, t, sunk, cam, detail, grid, lit_row, lit_col);
    instruments(mb, cam, t, tel);
}

/// Studs along the rim, a lamp beside every row and column, and filigree at the corners.
#[allow(clippy::too_many_arguments)]
fn border_trim(mb: &mut Mb, cam: &Cam, fr: &Frame, mid: f32, top: f32, face: f32, t: f32, lit_col: Option<usize>, lit_row: Option<usize>) {
    let n = fr.n;
    let (cr, cu) = cam.axes();
    let brass = rgb(198, 158, 76);
    let steel = rgb(168, 176, 192);
    let out = mid + 0.225;
    for i in 0..23 {
        let s = -0.65 + i as f32 * 0.515;
        for (x, y) in [(s, -out), (s, 10.0 + out), (-out, s), (10.0 + out, s)] {
            let c = fr.point(x, y) + n * (top - 0.01);
            mb.lathe(c, n, &[(0.0, 0.052), (0.035, 0.046), (0.055, 0.022)], 8, &|_, _| if i % 2 == 0 { brass } else { steel }, 0.12);
        }
    }
    // indicator lamps on the margin: the aimed row and column light up
    for i in 0..crate::world3d::board() as usize {
        let m = (i as f32 + 0.5) * crate::world3d::square();
        for (x, y, lit) in [(-0.9, m, lit_row == Some(i)), (10.9, m, lit_row == Some(i)), (m, -0.9, lit_col == Some(i)), (m, 10.9, lit_col == Some(i))] {
            let c = fr.point(x, y) + n * (face + 0.01);
            mb.lathe(c, n, &[(0.0, 0.085), (0.04, 0.085), (0.042, 0.06)], 10, &|_, _| rgb(120, 128, 146), 0.0);
            let col = if lit { rgb(255, 214, 80) } else { rgb(18, 58, 66) };
            mb.lathe(c + n * 0.035, n, &[(0.0, 0.05), (0.025, 0.042), (0.036, 0.022)], 10, &|_, _| col, if lit { 0.8 } else { 0.0 });
            if lit {
                mb.puff(c + n * 0.12, cr, cu, 0.3, Color::new(1.0, 0.8, 0.3, 0.55));
            }
        }
    }
    // brass filigree stepping in from every corner
    for (cx, cy, sx, sy) in [(-mid, -mid, 1.0, 1.0), (10.0 + mid, -mid, -1.0, 1.0), (-mid, 10.0 + mid, 1.0, -1.0), (10.0 + mid, 10.0 + mid, -1.0, -1.0)] {
        for k in 1..=4 {
            let d = 0.26 + k as f32 * 0.17;
            let r = 0.075 - k as f32 * 0.011;
            for (x, y) in [(cx + sx * d, cy), (cx, cy + sy * d)] {
                mb.lathe(fr.point(x, y) + n * (top + 0.025), n, &[(0.0, r), (0.03, r * 0.85), (0.05, r * 0.35)], 8, &|_, _| brass, 0.15);
            }
        }
    }
}

/// A rounded bead running from `a` to `b`.
fn piping(mb: &mut Mb, a: Vec3, b: Vec3, r: f32, col: Color) {
    mb.cyl(a, b, r, r, 10, col, 0.03);
    mb.blob(a, r, col);
    mb.blob(b, r, col);
}

/// A row of saddle stitches along a seam.
fn stitches(mb: &mut Mb, a: Vec3, b: Vec3, lift: Vec3, count: usize) {
    let thread = rgb(206, 178, 128);
    for k in 0..count {
        let (u0, u1) = (k as f32 / count as f32, (k as f32 + 0.56) / count as f32);
        mb.cyl(a.lerp(b, u0) + lift, a.lerp(b, u1) + lift, 0.018, 0.018, 4, thread, 0.0);
    }
}

fn screw_head(mb: &mut Mb, p: Vec3, n: Vec3, r: f32, turn: f32) {
    mb.lathe(p, n, &[(0.0, r), (r * 0.35, r * 0.9), (r * 0.55, r * 0.45)], 12, &|_, _| rgb(206, 170, 96), 0.1);
    let (u, v) = basis(n);
    let d = u * turn.cos() + v * turn.sin();
    mb.cyl(p + n * (r * 0.6) - d * (r * 0.7), p + n * (r * 0.6) + d * (r * 0.7), r * 0.13, r * 0.13, 4, rgb(72, 54, 24), 0.0);
}

/// The lower half of the attaché case: beaded edges, stitched leather bands, metal corner guards,
/// hasp latches, a key lock, side grips and the carry handle.
fn case_trim(mb: &mut Mb, _t: f32) {
    let brass = rgb(188, 150, 74);
    let steel = rgb(152, 160, 176);
    let bead = shell(70, 88, 130);
    let leather = shell(16, 22, 40);
    let black = rgb(16, 16, 20);
    let (x0, x1, z0, z1) = (-13.4f32, 13.4f32, -1.4f32, 16.6f32);
    // beads round the top edge and the foot
    for (y, r) in [(0.4f32, 0.13f32), (-0.76, 0.1)] {
        piping(mb, vec3(x0, y, z1), vec3(x1, y, z1), r, bead);
        piping(mb, vec3(x0, y, z0), vec3(x1, y, z0), r, bead);
        piping(mb, vec3(x0, y, z0), vec3(x0, y, z1), r, bead);
        piping(mb, vec3(x1, y, z0), vec3(x1, y, z1), r, bead);
    }
    // the parting line between the shells, in bright metal
    piping(mb, vec3(x0, 0.0, z1 + 0.015), vec3(x1, 0.0, z1 + 0.015), 0.032, steel);
    // stitched leather bands wrapped over the case
    for x in [-9.6f32, 9.6] {
        mb.cuboid(vec3(x, -0.18, z1 + 0.035), vec3(0.5, 0.52, 0.035), leather);
        mb.cuboid(vec3(x, 0.425, 16.35), vec3(0.5, 0.02, 0.27), leather);
        for sx in [-0.4f32, 0.4] {
            stitches(mb, vec3(x + sx, -0.65, z1 + 0.075), vec3(x + sx, 0.33, z1 + 0.075), Vec3::ZERO, 8);
        }
        for y in [-0.52f32, 0.24] {
            screw_head(mb, vec3(x, y, z1 + 0.07), Vec3::Z, 0.09, x + y * 3.0);
        }
    }
    stitches(mb, vec3(-12.5, 0.33, z1 + 0.012), vec3(-10.3, 0.33, z1 + 0.012), Vec3::ZERO, 14);
    stitches(mb, vec3(10.3, 0.33, z1 + 0.012), vec3(12.5, 0.33, z1 + 0.012), Vec3::ZERO, 14);
    stitches(mb, vec3(-8.9, -0.62, z1 + 0.012), vec3(8.9, -0.62, z1 + 0.012), Vec3::ZERO, 96);
    // folded metal guards on every corner
    for (x, z, sx, sz) in [(x0, z0, 1.0f32, 1.0f32), (x1, z0, -1.0, 1.0), (x0, z1, 1.0, -1.0), (x1, z1, -1.0, -1.0)] {
        mb.cuboid(vec3(x + sx * 0.46, 0.5, z + sz * 0.46), vec3(0.52, 0.04, 0.52), brass);
        mb.cuboid(vec3(x + sx * 0.46, -0.16, z), vec3(0.52, 0.64, 0.075), mix(brass, BLACK, 0.12));
        mb.cuboid(vec3(x, -0.16, z + sz * 0.46), vec3(0.075, 0.64, 0.52), mix(brass, BLACK, 0.2));
        piping(mb, vec3(x, -0.8, z), vec3(x, 0.5, z), 0.16, brass);
        mb.blob(vec3(x, 0.52, z), 0.2, rgb(222, 188, 112));
        for (dx, dz) in [(0.74f32, 0.28f32), (0.28, 0.74), (0.7, 0.7)] {
            screw_head(mb, vec3(x + sx * dx, 0.54, z + sz * dz), Vec3::Y, 0.085, dx * 7.0 + x);
        }
        mb.lathe(vec3(x + sx * 0.55, -1.0, z + sz * 0.55), Vec3::Y, &[(0.0, 0.32), (0.2, 0.36)], 14, &|_, _| black, 0.0);
    }
    // two hasp latches: back plate, hinged tongue, keeper and four screws each
    for x in [-5.2f32, 5.2] {
        mb.cuboid(vec3(x, -0.08, z1 + 0.05), vec3(0.72, 0.42, 0.05), mix(steel, BLACK, 0.18));
        mb.cuboid(vec3(x, -0.16, z1 + 0.13), vec3(0.46, 0.27, 0.045), steel);
        mb.cuboid(vec3(x, 0.2, z1 + 0.15), vec3(0.34, 0.16, 0.055), brass);
        piping(mb, vec3(x - 0.5, 0.08, z1 + 0.18), vec3(x + 0.5, 0.08, z1 + 0.18), 0.055, steel);
        piping(mb, vec3(x - 0.2, -0.32, z1 + 0.2), vec3(x + 0.2, -0.32, z1 + 0.2), 0.045, brass);
        for (dx, dy) in [(-0.6f32, -0.38f32), (0.6, -0.38), (-0.6, 0.24), (0.6, 0.24)] {
            screw_head(mb, vec3(x + dx, dy, z1 + 0.1), Vec3::Z, 0.065, dx * 5.0 + dy);
        }
    }
    // key lock beside the right latch
    mb.lathe(vec3(7.0, -0.1, z1), Vec3::Z, &[(0.0, 0.3), (0.09, 0.28), (0.13, 0.2), (0.14, 0.09)], 22, &|_, _| brass, 0.08);
    mb.cuboid(vec3(7.0, -0.12, z1 + 0.15), vec3(0.022, 0.09, 0.008), black);
    // carry handle: stepped mounts, shackles and a ribbed grip
    for x in [-2.35f32, 2.35] {
        mb.cuboid(vec3(x, -0.04, z1 + 0.08), vec3(0.42, 0.3, 0.08), steel);
        mb.cuboid(vec3(x, -0.04, z1 + 0.19), vec3(0.24, 0.17, 0.05), brass);
        for dy in [-0.22f32, 0.16] {
            for dx in [-0.31f32, 0.31] {
                screw_head(mb, vec3(x + dx, dy, z1 + 0.16), Vec3::Z, 0.048, dx * 9.0 + dy);
            }
        }
        piping(mb, vec3(x, -0.06, z1 + 0.2), vec3(x * 0.86, -0.3, z1 + 0.76), 0.095, steel);
    }
    for k in 0..28 {
        let (u0, u1) = (k as f32 / 28.0, (k + 1) as f32 / 28.0);
        let q = |u: f32| vec3(-2.02 + u * 4.04, -0.3 - (u * PI).sin() * 0.06, z1 + 0.76 + (u * PI).sin() * 0.14);
        let fat = |u: f32| 0.15 + (u * PI).sin() * 0.07;
        mb.cyl(q(u0), q(u1), fat(u0), fat(u1), 14, if k % 2 == 0 { black } else { rgb(34, 34, 40) }, 0.0);
    }
    for u in [0.0f32, 1.0] {
        piping(mb, vec3(-2.12 + u * 4.04, -0.3, z1 + 0.76), vec3(-1.92 + u * 4.04, -0.3, z1 + 0.76), 0.19, brass);
    }
    // louvred vents and a moulded grip on each flank
    for (x, d) in [(x0 - 0.03, -1.0f32), (x1 + 0.03, 1.0)] {
        for k in 0..11 {
            let z = 1.0 + k as f32 * 0.34;
            mb.cuboid(vec3(x, -0.18, z), vec3(0.04, 0.34, 0.07), black);
            mb.cuboid(vec3(x + d * 0.03, 0.14, z), vec3(0.04, 0.03, 0.1), bead);
        }
        piping(mb, vec3(x + d * 0.2, -0.25, 7.2), vec3(x + d * 0.2, -0.25, 11.0), 0.15, black);
        for z in [7.2f32, 11.0] {
            piping(mb, vec3(x, -0.25, z), vec3(x + d * 0.2, -0.25, z), 0.13, steel);
        }
    }
    // a single steady power lamp
    mb.lathe(vec3(-12.0, 0.03, z1), Vec3::Z, &[(0.0, 0.16), (0.05, 0.15), (0.06, 0.1)], 14, &|_, _| steel, 0.0);
    mb.lathe(vec3(-12.0, 0.03, z1 + 0.06), Vec3::Z, &[(0.0, 0.085), (0.05, 0.07), (0.08, 0.03)], 12, &|_, _| rgb(70, 230, 124), 0.5);
}

/// Name plate, piano hinge, folding stays, beaded and stitched edges, corner guards and cables on the lid.
fn lid_trim(mb: &mut Mb, a: &Assets, _cam: &Cam, _t: f32) {
    let h = lid_hinge();
    let up = lid_up();
    let n = vec3(0.0, LID_TILT.sin(), LID_TILT.cos());
    let x = Vec3::X;
    let lp = |lx: f32, s: f32, off: f32| h + x * lx + up * s + n * off;
    let brass = rgb(188, 150, 74);
    let steel = rgb(150, 158, 174);
    let bead = shell(70, 88, 130);
    let mut plate = |mb: &mut Mb, lx: f32, s: f32, hw: f32, hh: f32, row: f32| {
        let q = [lp(lx - hw, s + hh, 0.7), lp(lx + hw, s + hh, 0.7), lp(lx + hw, s - hh, 0.7), lp(lx - hw, s - hh, 0.7)];
        obox(mb, lp(lx, s, 0.6), x, up, n, vec3(hw + 0.16, hh + 0.12, 0.05), mix(brass, BLACK, 0.45));
        obox(mb, lp(lx, s, 0.64), x, up, n, vec3(hw + 0.07, hh + 0.05, 0.045), brass);
        tex_quad(mb, 9, &a.plates.texture, q, n, vec2(0.0, row / 3.0), vec2(1.0, (row + 1.0) / 3.0));
    };
    plate(mb, 0.0, 13.98, 3.3, 0.4, 0.0);
    plate(mb, -9.4, 13.98, 1.9, 0.25, 2.0);
    plate(mb, 9.4, 13.98, 1.9, 0.25, 1.0);
    // beads round the lid and a bright inner lip
    for (s, r) in [(14.24f32, 0.15f32), (-0.05, 0.11)] {
        piping(mb, lp(-13.45, s, 0.5), lp(13.45, s, 0.5), r, bead);
    }
    for sg in [-1.0f32, 1.0] {
        piping(mb, lp(sg * 13.48, -0.05, 0.5), lp(sg * 13.48, 14.24, 0.5), 0.15, bead);
        piping(mb, lp(sg * 12.86, 0.55, 0.62), lp(sg * 12.86, 13.5, 0.62), 0.035, steel);
        stitches(mb, lp(sg * 13.18, 0.9, 0.62), lp(sg * 13.18, 13.2, 0.62), Vec3::ZERO, 60);
        // corner guards
        for (s, d) in [(14.22f32, -1.0f32), (0.0, 1.0)] {
            obox(mb, lp(sg * 12.98, s + d * 0.44, 0.64), x, up, n, vec3(0.5, 0.48, 0.045), brass);
            mb.blob(lp(sg * 13.46, s, 0.56), 0.24, rgb(222, 188, 112));
            for (dx, ds) in [(0.28f32, 0.74f32), (0.74, 0.24), (0.28, 0.24)] {
                screw_head(mb, lp(sg * (13.48 - dx), s + d * ds, 0.69), n, 0.085, dx * 11.0 + s);
            }
        }
        // metal straps with screws part way up each side
        for s in [4.6f32, 9.4] {
            obox(mb, lp(sg * 13.2, s, 0.65), x, up, n, vec3(0.28, 0.36, 0.035), steel);
            for ds in [-0.22f32, 0.22] {
                screw_head(mb, lp(sg * 13.2, s + ds, 0.69), n, 0.075, s + ds * 20.0);
            }
        }
        // folding stay holding the lid open
        let foot = vec3(sg * 13.15, 0.55, 4.1);
        let head = lp(sg * 13.15, 5.2, 0.66);
        let knee = foot.lerp(head, 0.5) + vec3(sg * 0.18, 0.0, 0.0);
        piping(mb, foot, knee, 0.075, steel);
        piping(mb, knee, head, 0.075, steel);
        for p in [foot, knee, head] {
            mb.blob(p, 0.14, brass);
        }
    }
    // piano hinge: interleaved knuckles right along the fold
    for k in 0..64 {
        let x0 = -12.8 + k as f32 * 0.4;
        let col = if k % 2 == 0 { steel } else { mix(steel, BLACK, 0.3) };
        mb.cyl(h + vec3(x0, 0.02, 0.5), h + vec3(x0 + 0.37, 0.02, 0.5), 0.1, 0.1, 10, col, 0.03);
    }
    // braided cables looping from the lid down into the console
    for (sg, col) in [(-1.0f32, rgb(26, 26, 30)), (1.0, rgb(118, 34, 30))] {
        let a0 = lp(sg * 6.15, 0.9, 0.1);
        let a1 = vec3(sg * 6.9, STRIP_Y, 1.15);
        let bend = (a0 + a1) * 0.5 + vec3(sg * 0.55, 0.75, 0.75);
        let q = |u: f32| a0 * (1.0 - u) * (1.0 - u) + bend * 2.0 * u * (1.0 - u) + a1 * u * u;
        for k in 0..18 {
            mb.cyl(q(k as f32 / 18.0), q((k + 1) as f32 / 18.0), 0.085, 0.085, 9, if k % 2 == 0 { col } else { mix(col, WHITE, 0.1) }, 0.0);
        }
        for p in [a0, a1] {
            mb.lathe(p - Vec3::Y * 0.12, Vec3::Y, &[(0.0, 0.2), (0.2, 0.17), (0.28, 0.1)], 12, &|_, _| steel, 0.05);
        }
    }
}

/// Tape measures and brackets on the rails of an open-sea board.
pub fn sea_rails(mb: &mut Mb, a: &Assets, o: Vec2) {
    let fr = Frame { o: vec3(o.x, 0.0, o.y), u: Vec3::X, v: Vec3::Z, n: Vec3::Y };
    rim_dressing(mb, &a.tape_sea.texture, 8, &fr, 0.19, 0.303, 0.38);
}

/// The living water that fills a peg board, lit so the lamp glitters back toward the player.
fn pool(a: &Assets, cam: &Cam, fr: &Frame, lift: f32, t: f32, grid: bool, detail: bool) {
    let view = (cam.pos - fr.point(5.0, 5.0)).normalize();
    let mirror = fr.n * (2.0 * fr.n.dot(view)) - view;
    let off = fr.n * lift;
    let w = Water {
        u: fr.u,
        v: fr.v,
        n: fr.n,
        cam: cam.pos,
        light: (mirror - fr.u * 0.2 - fr.v * 0.13).normalize(),
        deep: crate::scheme::water().0,
        shallow: crate::scheme::water().1,
        sky_lo: rgb(16, 42, 66),
        sky_hi: rgb(74, 118, 148),
        sun: rgb(255, 232, 188),
        fog: BLACK,
        focus: cam.target,
        sea: false,
        grid,
        boards: [vec2(0.0, 0.0); 2],
        squares: crate::world3d::board() as f32,
        time: t,
    };
    a.shaders.water_pool(&w, if detail { 48 } else { 24 }, &|x, y| {
        // the surface heaves unevenly and is pinned flat where it meets the walls
        let edge = (x.min(10.0 - x).min(y.min(10.0 - y)) / 0.6).clamp(0.0, 1.0);
        let roll = ((x * 0.62 + y * 0.36 - t * 0.95).sin() * 0.62 + (y * 0.55 - x * 0.28 - t * 0.7 + 2.1).sin() * 0.38) * 0.062;
        let big = swells(x * 1.1, y * 1.1, t * 0.8);
        let lump = (vnoise(x * 0.8 + t * 0.45, y * 0.8 - t * 0.25) - 0.5) * 0.035 + (vnoise(x * 1.9 - t * 0.8, y * 1.8 + t * 0.55) - 0.5) * 0.018;
        // kept shallow so the socket collars always stand clear of the surface
        let h = ((roll + lump + big * 0.05) * 0.22 * edge).clamp(-0.006, 0.016);
        (fr.point(x, y) + off + fr.n * h, big * edge)
    });
}

/// Collars round every peg socket. The grid itself is light projected by the water shader.
fn draw_relief(mb: &mut Mb, fr: &Frame, lift: f32) {
    let n = fr.n;
    let collar = rgb(138, 178, 190);
    let (squares, k) = (crate::world3d::board(), crate::world3d::square());
    for cy in 0..squares {
        for cx in 0..squares {
            let c = fr.point((cx as f32 + 0.5) * k, (cy as f32 + 0.5) * k) + n * (lift + 0.012);
            open_ring(mb, c, n, &[(0.0, 0.2 * k), (0.026, 0.192 * k), (0.046, 0.172 * k), (0.048, 0.156 * k), (0.032, 0.14 * k), (0.008, 0.128 * k)], 24, collar);
        }
    }
}

/// Tape measures laid along all four rims, with brass brackets screwed over the corners.
/// `mid` is how far outside the cells the rim runs, `top` the rim's height and `end` how far
/// past the cells the tapes reach.
fn rim_dressing(mb: &mut Mb, tape: &Texture2D, id: u32, fr: &Frame, mid: f32, top: f32, end: f32) {
    let (s0, s1) = (-end, 10.0 + end);
    let tu = (1.0 - end) / 12.0;
    let n = fr.n;
    let at = |x: f32, y: f32| fr.point(x, y) + n * (top + 0.012);
    let (lo, hi) = (-mid - 0.19, -mid + 0.19); // outer and inner edge on the near side
    let (flo, fhi) = (10.0 + mid - 0.19, 10.0 + mid + 0.19);
    // each strip: start-outer, end-outer, end-inner, start-inner in texture space
    let strips = [
        [at(s0, lo), at(s1, lo), at(s1, hi), at(s0, hi)],
        [at(s0, fhi), at(s1, fhi), at(s1, flo), at(s0, flo)],
        [at(lo, s1), at(lo, s0), at(hi, s0), at(hi, s1)],
        [at(fhi, s0), at(fhi, s1), at(flo, s1), at(flo, s0)],
    ];
    for q in strips {
        tex_quad(mb, id, tape, q, n, vec2(tu, 0.0), vec2(1.0 - tu, 1.0));
    }
    let brass = rgb(190, 148, 66);
    for (cx, cy) in [(-mid, -mid), (10.0 + mid, -mid), (-mid, 10.0 + mid), (10.0 + mid, 10.0 + mid)] {
        let c = fr.point(cx, cy) + n * (top + 0.04);
        obox(mb, c, fr.u, n, fr.v, vec3(0.3, 0.035, 0.3), brass);
        mb.lathe(c + n * 0.03, n, &[(0.0, 0.14), (0.05, 0.13), (0.08, 0.07)], 14, &|_, _| rgb(226, 188, 104), 0.1);
        obox(mb, c + n * 0.115, (fr.u + fr.v).normalize(), n, (fr.v - fr.u).normalize(), vec3(0.09, 0.006, 0.018), rgb(80, 58, 22));
    }
}

/// A revolved profile without end caps (so it leaves the hole in the middle open).
fn open_ring(mb: &mut Mb, o: Vec3, n: Vec3, prof: &[(f32, f32)], sides: usize, col: Color) {
    let (r, u) = basis(n);
    let pt = |k: usize, s: usize| {
        let a = s as f32 / sides as f32 * TAU;
        o + n * prof[k].0 + (r * a.cos() + u * a.sin()) * prof[k].1
    };
    for k in 0..prof.len() - 1 {
        let slope = (prof[k].1 - prof[k + 1].1) / (prof[k + 1].0 - prof[k].0).abs().max(1e-4);
        for s in 0..sides {
            let a0 = s as f32 / sides as f32 * TAU;
            let a1 = (s + 1) as f32 / sides as f32 * TAU;
            let c0 = lit(col, r * a0.cos() + u * a0.sin() + n * slope, 0.05);
            let c1 = lit(col, r * a1.cos() + u * a1.sin() + n * slope, 0.05);
            mb.quad_c([pt(k, s), pt(k, s + 1), pt(k + 1, s + 1), pt(k + 1, s)], [c0, c1, c1, c0]);
        }
    }
}

fn draw_bins(mb: &mut Mb) {
    let wall = shell(24, 34, 60);
    let floor = shell(8, 12, 24);
    for (x0, x1, white) in [(-12.7, -9.9, true), (-9.4, -6.7, false)] {
        let (cx, hx) = ((x0 + x1) * 0.5, (x1 - x0) * 0.5);
        let (z0, z1) = (5.0, 16.0);
        let (cz, hz) = ((z0 + z1) * 0.5, (z1 - z0) * 0.5);
        mb.cuboid(vec3(cx, 0.62, cz), vec3(hx, 0.02, hz), floor);
        for (px, pz, hx2, hz2) in [(cx, z0, hx, 0.1), (cx, z1, hx, 0.1), (x0, cz, 0.1, hz), (x1, cz, 0.1, hz)] {
            mb.cuboid(vec3(px, 0.72, pz), vec3(hx2, 0.14, hz2), wall);
        }
        // a heap of loose pegs
        let n = if white { 58 } else { 40 };
        let col = if white { Color::new(0.96, 0.96, 0.93, 1.0) } else { Color::new(0.88, 0.08, 0.08, 1.0) };
        for k in 0..n {
            let sd = k as u32 * 13 + if white { 0 } else { 1000 };
            let (fx, fz) = (x0 + 0.3 + (x1 - x0 - 0.6) * hr(sd + 1), z0 + 0.4 + (z1 - z0 - 0.8) * hr(sd + 2));
            let ang = hr(sd + 3) * TAU;
            let dir = vec3(ang.cos(), -0.15 + 0.4 * hr(sd + 4), ang.sin()).normalize();
            let y = 0.78 + (k % 3) as f32 * 0.07;
            let c = vec3(fx, y, fz);
            mb.lathe(c - dir * 0.28, dir, &[(0.0, 0.07), (0.03, 0.115), (0.09, 0.115), (0.11, 0.082), (0.46, 0.076), (0.52, 0.068), (0.56, 0.045), (0.575, 0.012)], 12, &|_, _| col, 0.05);
        }
    }
}

fn draw_dock(mb: &mut Mb, fleet: &[ShipKind]) {
    let wall = shell(24, 34, 60);
    let floor = shell(8, 12, 24);
    let (x0, x1, z0, z1) = (6.9, 12.8, 5.0, 16.0);
    mb.cuboid(vec3((x0 + x1) * 0.5, 0.62, (z0 + z1) * 0.5), vec3((x1 - x0) * 0.5, 0.02, (z1 - z0) * 0.5), floor);
    for (px, pz, hx, hz) in [((x0 + x1) * 0.5, z0, (x1 - x0) * 0.5, 0.1), ((x0 + x1) * 0.5, z1, (x1 - x0) * 0.5, 0.1), (x0, (z0 + z1) * 0.5, 0.1, (z1 - z0) * 0.5), (x1, (z0 + z1) * 0.5, 0.1, (z1 - z0) * 0.5)] {
        mb.cuboid(vec3(px, 0.72, pz), vec3(hx, 0.14, hz), wall);
    }
    // your plastic ships racked in their slots; big fleets are racked in two rows
    let per_row = if fleet.len() > 6 { fleet.len().div_ceil(2) } else { fleet.len().max(5) };
    let slot = 5.6 / per_row as f32;
    let scale = (slot / 1.12).min(if fleet.len() > per_row { 0.8 } else { 1.0 });
    for (i, kind) in fleet.iter().enumerate() {
        let o = vec3(x0 + 0.35 + (i % per_row) as f32 * slot, 0.64, z0 + 0.5 + (i / per_row) as f32 * 5.4);
        mb.warp = Some(Mat4::from_translation(o) * Mat4::from_scale(Vec3::splat(scale)) * Mat4::from_translation(-o));
        crate::world3d::draw_ship(mb, o, Coord::new(0, 0), *kind, Orient::V, 0, false, 0.0, i as f32, 1.0, true);
        mb.warp = None;
    }
}

fn draw_console(mb: &mut Mb, cam: &Cam, a: &Assets, t: f32, lit_row: Option<usize>, lit_col: Option<usize>, detail: bool) {
    let s = strip();
    let (z0, z1) = (0.8f32, 4.4f32);
    let navy = shell(NAVY.0, NAVY.1, NAVY.2);
    // raised block under the face; it stops short of the face, or the two fight for the same pixels
    mb.cuboid(vec3(0.0, STRIP_Y - 0.23, (z0 + z1) * 0.5), vec3(13.0, 0.2, (z1 - z0) * 0.5), navy);
    // sloped front lip
    mb.quad_n([vec3(-13.0, 0.58, z1), vec3(13.0, 0.58, z1), vec3(13.0, STRIP_Y, z1), vec3(-13.0, STRIP_Y, z1)], shell(30, 42, 74), 0.0, Vec3::Z);
    let p = [vec3(-13.0, STRIP_Y, z0), vec3(13.0, STRIP_Y, z0), vec3(13.0, STRIP_Y, z1), vec3(-13.0, STRIP_Y, z1)];
    tex_quad(mb, 3, &a.face.texture, p, Vec3::Y, vec2(0.0, 0.0), vec2(1.0, 1.0));

    let (cr, cu) = cam.axes();
    // yellow coordinate buttons with a dark bezel and a glossy cap
    for (i, b) in s.btn.iter().enumerate() {
        let lit = Some(i) == lit_row || Some(i) == lit_col;
        let base = vec3(b.x, STRIP_Y, b.y);
        mb.soft_shadow(base + vec3(0.04, 0.005, 0.06), Vec3::X, Vec3::Z, 0.34, 0.34, 0.16, 0.4);
        mb.lathe(base, Vec3::Y, &[(0.0, 0.43), (0.05, 0.43), (0.05, 0.38)], 32, &|_, _| shell(10, 12, 20), 0.0);
        open_ring(mb, base, Vec3::Y, &[(0.04, 0.44), (0.1, 0.425), (0.115, 0.4), (0.1, 0.38), (0.05, 0.37)], 32, rgb(150, 158, 174));
        let cap = if lit { rgb(255, 242, 140) } else { rgb(218, 172, 28) };
        mb.lathe(base + vec3(0.0, 0.05, 0.0), Vec3::Y, &[(0.0, 0.34), (0.06, 0.345), (0.1, 0.337), (0.13, 0.32), (0.152, 0.29), (0.165, 0.25), (0.172, 0.18)], 32, &|_, _| cap, if lit { 0.5 } else { 0.06 });
        // a dished thumb mark in the top of the cap
        open_ring(mb, base + Vec3::Y * 0.222, Vec3::Y, &[(0.0, 0.17), (0.012, 0.15), (0.0, 0.13)], 28, mix(cap, WHITE, 0.25));
        // the LED above the button
        let led = vec3(b.x, STRIP_Y, b.y - 0.95);
        let lc = if lit { rgb(255, 230, 90) } else { rgb(96, 72, 12) };
        open_ring(mb, led, Vec3::Y, &[(0.0, 0.15), (0.045, 0.138), (0.04, 0.108)], 18, rgb(150, 158, 174));
        mb.lathe(led, Vec3::Y, &[(0.0, 0.1), (0.04, 0.1), (0.075, 0.085), (0.095, 0.055), (0.105, 0.02)], 18, &|_, _| lc, if lit { 0.7 } else { 0.0 });
        if lit {
            mb.puff(led + vec3(0.0, 0.12, 0.0), cr, cu, 0.5, Color::new(1.0, 0.85, 0.3, 0.35));
            mb.puff(base + vec3(0.0, 0.25, 0.0), cr, cu, 0.7, Color::new(1.0, 0.9, 0.4, 0.25));
        }
    }
    // ON lamp
    let on = vec3(s.on.x, STRIP_Y, s.on.y);
    mb.lathe(on, Vec3::Y, &[(0.0, 0.36), (0.05, 0.36), (0.05, 0.3)], 18, &|_, _| shell(10, 12, 20), 0.0);
    mb.lathe(on + vec3(0.0, 0.05, 0.0), Vec3::Y, &[(0.0, 0.28), (0.06, 0.28), (0.12, 0.24), (0.14, 0.18)], 18, &|_, _| rgb(40, 196, 84), 0.45);
    mb.puff(on + vec3(0.0, 0.22, 0.0), cr, cu, 0.55, Color::new(0.3, 1.0, 0.5, 0.3 + 0.1 * (t * 3.0).sin()));
    // FIRE / ENTER: big red button in a yellow ring
    let f = vec3(s.fire.x, STRIP_Y, s.fire.y);
    mb.soft_shadow(f + vec3(0.05, 0.005, 0.08), Vec3::X, Vec3::Z, 0.62, 0.62, 0.25, 0.4);
    mb.lathe(f, Vec3::Y, &[(0.0, 0.74), (0.06, 0.74), (0.06, 0.66)], 28, &|_, _| shell(10, 12, 20), 0.0);
    mb.lathe(f + vec3(0.0, 0.06, 0.0), Vec3::Y, &[(0.0, 0.64), (0.1, 0.64), (0.1, 0.55)], 28, &|_, _| rgb(236, 190, 40), 0.1);
    mb.lathe(f + vec3(0.0, 0.1, 0.0), Vec3::Y, &[(0.0, 0.54), (0.08, 0.55), (0.13, 0.535), (0.18, 0.5), (0.21, 0.455), (0.232, 0.39), (0.248, 0.3), (0.256, 0.18)], 40, &|_, _| rgb(214, 34, 28), 0.2);
    if detail {
        open_ring(mb, f, Vec3::Y, &[(0.0, 0.86), (0.09, 0.83), (0.11, 0.78), (0.07, 0.745)], 44, rgb(150, 158, 174));
        for k in 0..40 {
            let a = k as f32 / 40.0 * TAU;
            let out = vec3(a.cos(), 0.0, a.sin());
            mb.cyl(f + out * 0.645 + Vec3::Y * 0.07, f + out * 0.645 + Vec3::Y * 0.17, 0.022, 0.018, 6, rgb(190, 150, 40), 0.1);
        }
        for k in 0..4 {
            let a = k as f32 * PI * 0.5 + PI * 0.25;
            screw_head(mb, f + vec3(a.cos() * 0.96, 0.0, a.sin() * 0.96), Vec3::Y, 0.075, a * 2.0);
        }
    }

    // the red display window: bezel, glowing glass, grey ship silhouette
    let (dx, dz) = (s.disp.x, s.disp.y);
    let (hw, hd) = (s.disp_size.x * 0.5, s.disp_size.y * 0.5);
    let glow = 0.8 + 0.2 * (t * 1.7).sin();
    let a1 = Color::new(0.8 * glow, 0.06, 0.05, 1.0);
    let b1 = Color::new(0.4 * glow, 0.02, 0.02, 1.0);
    mb.quad_c([vec3(dx - hw, STRIP_Y + 0.02, dz - hd), vec3(dx + hw, STRIP_Y + 0.02, dz - hd), vec3(dx + hw, STRIP_Y + 0.02, dz + hd), vec3(dx - hw, STRIP_Y + 0.02, dz + hd)], [b1, b1, a1, a1]);
    for (cx, cz, ax, az) in [(dx, dz - hd - 0.09, hw + 0.18, 0.09), (dx, dz + hd + 0.09, hw + 0.18, 0.09), (dx - hw - 0.09, dz, 0.09, hd), (dx + hw + 0.09, dz, 0.09, hd)] {
        mb.cuboid(vec3(cx, STRIP_Y + 0.05, cz), vec3(ax, 0.07, az), rgb(122, 130, 146));
        mb.cuboid(vec3(cx, STRIP_Y + 0.13, cz), vec3(ax - 0.04, 0.012, az - 0.04), rgb(168, 176, 192));
    }
    for (sx, sz) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        screw_head(mb, vec3(dx + sx * (hw + 0.09), STRIP_Y + 0.145, dz + sz * (hd + 0.09)), Vec3::Y, 0.065, sx * 3.0 + sz);
    }
    // faint reflection across the glass
    let refl = Color::new(1.0, 0.8, 0.8, 0.10);
    let none = Color::new(1.0, 0.8, 0.8, 0.0);
    mb.quad_c([vec3(dx - hw, STRIP_Y + 0.03, dz - hd), vec3(dx - hw * 0.1, STRIP_Y + 0.03, dz - hd), vec3(dx - hw * 0.55, STRIP_Y + 0.03, dz + hd), vec3(dx - hw, STRIP_Y + 0.03, dz + hd)], [refl, none, none, refl]);
    let sil = rgb(176, 178, 184);
    let y = STRIP_Y + 0.06;
    mb.cuboid(vec3(dx, y, dz + hd * 0.35), vec3(hw * 0.66, 0.02, hd * 0.1), sil);
    mb.cuboid(vec3(dx - hw * 0.05, y + 0.03, dz + hd * 0.22), vec3(hw * 0.22, 0.03, hd * 0.1), sil);
    mb.cuboid(vec3(dx + hw * 0.28, y + 0.05, dz + hd * 0.2), vec3(hw * 0.07, 0.04, hd * 0.22), sil);
    mb.cuboid(vec3(dx - hw * 0.4, y + 0.04, dz + hd * 0.2), vec3(hw * 0.03, 0.03, hd * 0.3), sil);

    draw_compass(mb, t, lit_row, lit_col);

    // speaker slats over the grille, in a metal surround
    if detail {
        for k in 0..7 {
            let z = 1.28 + k as f32 * 0.2;
            piping(mb, vec3(9.85, STRIP_Y + 0.05, z), vec3(12.8, STRIP_Y + 0.05, z), 0.035, shell(40, 50, 78));
        }
        for x in [9.72f32, 11.32, 12.93] {
            piping(mb, vec3(x, STRIP_Y + 0.08, 1.12), vec3(x, STRIP_Y + 0.08, 2.64), 0.05, rgb(150, 158, 174));
        }
    }

    // two chunky knobs
    for (kx, kz, ang) in [(9.9, 3.4, 0.6f32), (11.6, 3.4, 2.3)] {
        let k = vec3(kx, STRIP_Y, kz);
        open_ring(mb, k, Vec3::Y, &[(0.0, 0.52), (0.05, 0.5), (0.04, 0.44)], 32, rgb(150, 158, 174));
        mb.lathe(k, Vec3::Y, &[(0.0, 0.42), (0.07, 0.415), (0.27, 0.385), (0.31, 0.36), (0.325, 0.31)], 32, &|_, s| if s % 2 == 0 { shell(18, 22, 36) } else { shell(34, 42, 66) }, 0.0);
        if detail {
            for r in 0..28 {
                let a = r as f32 / 28.0 * TAU;
                let out = vec3(a.cos(), 0.0, a.sin());
                mb.cyl(k + out * 0.418 + Vec3::Y * 0.04, k + out * 0.39 + Vec3::Y * 0.28, 0.018, 0.015, 5, shell(46, 56, 84), 0.0);
            }
        }
        mb.lathe(k + Vec3::Y * 0.325, Vec3::Y, &[(0.0, 0.25), (0.025, 0.235), (0.045, 0.16), (0.052, 0.05)], 28, &|_, _| rgb(168, 176, 192), 0.12);
        let dir = vec3(ang.cos(), 0.0, ang.sin());
        mb.cyl(k + dir * 0.04 + Vec3::Y * 0.385, k + dir * 0.31 + Vec3::Y * 0.36, 0.028, 0.022, 8, rgb(232, 232, 220), 0.2);
    }
}

/// Where the compass sits, at the left end of the console.
pub const COMPASS: (f32, f32) = (-11.9, 2.6);

/// A brass compass: the card is painted on the console face; bezel, needle and glass are solid.
/// The needle swings to the bearing of the square being aimed at, and idles near north otherwise.
fn draw_compass(mb: &mut Mb, t: f32, lit_row: Option<usize>, lit_col: Option<usize>) {
    let c = vec3(COMPASS.0, STRIP_Y, COMPASS.1);
    let brass = rgb(198, 158, 76);
    mb.soft_shadow(c + vec3(0.08, 0.004, 0.12), Vec3::X, Vec3::Z, 1.2, 1.2, 0.3, 0.45);
    open_ring(mb, c, Vec3::Y, &[(0.0, 1.38), (0.14, 1.34), (0.24, 1.24), (0.22, 1.14), (0.1, 1.08), (0.03, 1.06)], 48, brass);
    open_ring(mb, c + Vec3::Y * 0.235, Vec3::Y, &[(0.0, 1.23), (0.035, 1.19), (0.0, 1.15)], 48, rgb(240, 208, 132));
    for k in 0..4 {
        let a = k as f32 * PI * 0.5 + PI * 0.25;
        screw_head(mb, c + vec3(a.cos() * 1.34, 0.12, a.sin() * 1.34), Vec3::Y, 0.075, a * 3.0);
    }
    let wobble = (t * 0.9).sin() * 0.07 + (t * 2.3).sin() * 0.025;
    let bearing = match (lit_row, lit_col) {
        (Some(row), Some(col)) => {
            let mid = crate::world3d::board() as f32 * 0.5;
            (col as f32 + 0.5 - mid).atan2(mid - (row as f32 + 0.5)) + wobble * 0.3
        }
        _ => wobble,
    };
    // bearing 0 points away from the player (north on the card), turning clockwise
    let dir = vec3(bearing.sin(), 0.0, -bearing.cos());
    let side = vec3(-dir.z, 0.0, dir.x);
    let hub = c + Vec3::Y * 0.13;
    mb.soft_shadow(c + vec3(0.06, 0.006, 0.08) + dir * 0.25, side, dir, 0.1, 0.6, 0.12, 0.35);
    for (sign, light, dark) in [(1.0f32, rgb(232, 64, 48), rgb(150, 30, 24)), (-1.0, rgb(236, 236, 228), rgb(150, 156, 166))] {
        let tip = hub + dir * (0.86 * sign);
        let ridge = hub + Vec3::Y * 0.06;
        mb.tri_c([tip, hub + side * 0.15, ridge], [light; 3]);
        mb.tri_c([tip, ridge, hub - side * 0.15], [dark; 3]);
    }
    mb.lathe(hub, Vec3::Y, &[(0.0, 0.15), (0.08, 0.13), (0.14, 0.07), (0.16, 0.02)], 20, &|_, _| brass, 0.2);
    // a soft reflection across the glass
    let at = |a: f32, r: f32| c + vec3(a.cos() * r, 0.24, a.sin() * r);
    for k in 0..16 {
        let (a0, a1) = (PI * 1.02 + k as f32 / 16.0 * PI * 0.5, PI * 1.02 + (k + 1) as f32 / 16.0 * PI * 0.5);
        let fade = |k: usize| Color::new(1.0, 1.0, 1.0, (k as f32 / 16.0 * PI).sin().max(0.0) * 0.2);
        mb.tri_c([at(a0, 1.0), at(a1, 1.0), at(a1, 0.8)], [fade(k), fade(k + 1), fade(k + 1)]);
        mb.tri_c([at(a0, 1.0), at(a1, 0.8), at(a0, 0.8)], [fade(k), fade(k + 1), fade(k)]);
    }
}

fn draw_lid(mb: &mut Mb, a: &Assets, t: f32, sunk: &[f32], cam: &Cam, detail: bool, grid: bool, lit_row: Option<usize>, lit_col: Option<usize>) {
    let h = lid_hinge();
    let up = lid_up();
    let n = vec3(0.0, LID_TILT.sin(), LID_TILT.cos());
    let x = Vec3::X;
    let lp = |lx: f32, s: f32, off: f32| h + x * lx + up * s + n * off;
    let navy = shell(NAVY.0, NAVY.1, NAVY.2);
    // the lid slab, seen from the front and the back
    obox(mb, lp(0.0, 7.07, -0.4), x, up, n, vec3(13.4, 7.07, 0.4), navy);
    // front fascia recess: a darker inner panel
    let face = |x0: f32, x1: f32, s0: f32, s1: f32, off: f32| [lp(x0, s0, off), lp(x1, s0, off), lp(x1, s1, off), lp(x0, s1, off)];
    mb.quad_n(face(-13.0, 13.0, 0.4, 13.8, 0.02), shell(12, 18, 34), 0.0, n);
    // top and bottom lips
    obox(mb, lp(0.0, 14.0, 0.0), x, up, n, vec3(13.5, 0.22, 0.6), shell(30, 42, 74));
    obox(mb, lp(0.0, 0.1, 0.0), x, up, n, vec3(13.5, 0.3, 0.6), shell(30, 42, 74));
    for sgn in [-1.0f32, 1.0] {
        obox(mb, lp(sgn * 13.2, 7.1, 0.0), x, up, n, vec3(0.3, 7.1, 0.6), shell(30, 42, 74));
    }
    // the upright board in the middle: -1..11 cells (12 x 12 units), top row at s = 12
    let fr = frame(true, cam.portrait, Side::Enemy);
    let q = [fr.point(-1.0, -1.0), fr.point(11.0, -1.0), fr.point(11.0, 11.0), fr.point(-1.0, 11.0)];
    let off = n * 0.03;
    tex_quad(mb, 2, &a.board.texture, [q[0] + off, q[1] + off, q[2] + off, q[3] + off], n, vec2(0.0, 0.0), vec2(1.0, 1.0));
    pool(a, cam, &fr, 0.045, t + 37.0, grid, detail);
    if detail {
        draw_relief(mb, &fr, 0.03);
    }
    // raised rim around the board
    let rimc = shell(26, 36, 64);
    for (c, hs) in [
        (fr.point(5.0, -1.2), vec3(6.4, 0.22, 0.14)),
        (fr.point(5.0, 11.2), vec3(6.4, 0.22, 0.14)),
        (fr.point(-1.2, 5.0), vec3(0.22, 6.0, 0.14)),
        (fr.point(11.2, 5.0), vec3(0.22, 6.0, 0.14)),
    ] {
        let _ = hs;
        let ctr = c + n * 0.08;
        if (c - fr.point(5.0, -1.2)).length() < 0.01 || (c - fr.point(5.0, 11.2)).length() < 0.01 {
            obox(mb, ctr, x, up, n, vec3(6.42, 0.22, 0.14), rimc);
        } else {
            obox(mb, ctr, x, up, n, vec3(0.22, 6.0, 0.14), rimc);
        }
    }
    rim_dressing(mb, &a.tape.texture, 7, &fr, 1.2, 0.225, 1.0);
    if detail {
        border_trim(mb, cam, &fr, 1.2, 0.225, 0.03, t, lit_col, lit_row);
        lid_trim(mb, a, cam, t);
    }
    // decals either side
    let dl = [lp(-12.6, 13.0, 0.03), lp(-6.4, 13.0, 0.03), lp(-6.4, 1.0, 0.03), lp(-12.6, 1.0, 0.03)];
    tex_quad(mb, 4, &a.decal_l.texture, dl, n, vec2(0.0, 0.0), vec2(1.0, 1.0));
    let dr = [lp(6.4, 13.0, 0.03), lp(12.6, 13.0, 0.03), lp(12.6, 1.0, 0.03), lp(6.4, 1.0, 0.03)];
    tex_quad(mb, 5, &a.decal_r.texture, dr, n, vec2(0.0, 0.0), vec2(1.0, 1.0));
    // sunk-ship lamps on the right panel, beside each class in the enemy fleet
    let (cr, cu) = cam.axes();
    let count = a.enemy.len();
    for (i, kind) in a.enemy.iter().enumerate() {
        for k in 0..kind.len() as usize {
            let (px, py) = crate::paint::fleet_lamp(count, i, k);
            let pos = lp(6.4 + px / 100.0, 13.0 - py / 100.0, 0.08);
            // a lamp per square of the class; with several foes they light in proportion to how many have lost it
            let on = (k as f32) < sunk.get(i).copied().unwrap_or(0.0) * kind.len() as f32 - 1e-3;
            let col = if on { rgb(255, 60, 40) } else { rgb(70, 18, 16) };
            mb.lathe(pos, n, &[(0.0, 0.14), (0.05, 0.14), (0.09, 0.1)], 12, &|_, _| col, if on { 0.8 } else { 0.0 });
            if on {
                mb.puff(pos + n * 0.1, cr, cu, 0.5, Color::new(1.0, 0.3, 0.2, 0.35 + 0.1 * (t * 6.0 + i as f32).sin()));
            }
        }
    }
    // hinges at the foot of the lid
    for hx in [-10.0f32, 0.0, 10.0] {
        mb.cyl(h + vec3(hx - 1.4, 0.0, 0.1), h + vec3(hx + 1.4, 0.0, 0.1), 0.36, 0.36, 14, shell(60, 70, 96), 0.0);
        mb.cyl(h + vec3(hx - 1.5, 0.0, 0.1), h + vec3(hx - 1.4, 0.0, 0.1), 0.4, 0.4, 14, rgb(100, 110, 136), 0.0);
        mb.cyl(h + vec3(hx + 1.4, 0.0, 0.1), h + vec3(hx + 1.5, 0.0, 0.1), 0.4, 0.4, 14, rgb(100, 110, 136), 0.0);
    }
    // back of the lid: ribs and a latch, for when you orbit round
    for k in 0..6 {
        let s = 2.0 + k as f32 * 2.1;
        obox(mb, lp(0.0, s, -0.9), x, up, n, vec3(12.5, 0.12, 0.1), shell(30, 42, 74));
    }
    let (_, _) = basis(n);
    let _ = (cr, cu);
}

// ------------------------------------------------------------------ instruments

/// Radar scope, two hull dials, two bar meters and the target lamps on the left of the lid.
fn instruments(mb: &mut Mb, cam: &Cam, t: f32, tel: &Telemetry) {
    let h = lid_hinge();
    let up = lid_up();
    let n = vec3(0.0, LID_TILT.sin(), LID_TILT.cos());
    // a point given in the left panel's own artwork coordinates
    let at = |px: f32, py: f32, off: f32| h + Vec3::X * (-12.6 + px / 100.0) + up * (13.0 - py / 100.0) + n * off;
    let (cr, cu) = cam.axes();

    // ---- radar: a turning sweep that wakes the contacts it passes over
    let (cx, cy, r) = (310.0f32, 310.0f32, 243.0f32);
    let sweep = (t * 1.9).rem_euclid(TAU);
    let polar = |ang: f32, d: f32, off: f32| at(cx + ang.cos() * d, cy + ang.sin() * d, off);
    let centre = at(cx, cy, 0.075);
    for k in 0..30 {
        let (a0, a1) = (sweep - k as f32 * 0.04, sweep - (k + 1) as f32 * 0.04);
        let fade = |i: i32| Color::new(0.3, 1.0, 0.5, 0.42 * (1.0 - i as f32 / 30.0).powi(2));
        mb.tri_c([centre, polar(a0, r * 0.97, 0.075), polar(a1, r * 0.97, 0.075)], [fade(k), fade(k), fade(k + 1)]);
    }
    let tip = polar(sweep, r * 0.98, 0.09);
    mb.cyl(at(cx, cy, 0.09), tip, 0.022, 0.012, 6, rgb(190, 255, 200), 0.9);
    let mut blip = |mb: &mut Mb, dx: f32, dy: f32, col: Color, size: f32| {
        // brightest just after the beam has crossed it
        let since = (sweep - dy.atan2(dx)).rem_euclid(TAU) / TAU;
        let glow = 0.55 + 0.45 * (1.0 - since).powi(3);
        let p = at(cx + dx, cy + dy, 0.095);
        mb.lathe(p - n * 0.02, n, &[(0.0, size), (0.03, size * 0.7), (0.045, size * 0.25)], 10, &|_, _| mix(BLACK, col, 0.35 + 0.65 * glow), glow * 0.7);
        mb.puff(p + n * 0.05, cr, cu, size * 3.2 * glow, Color::new(col.r, col.g, col.b, 0.5 * glow));
    };
    // the scope covers the enemy board: each shot sits where it landed
    let half = crate::world3d::board() as f32 * 0.5;
    let spot = |c: Coord| ((c.x as f32 + 0.5 - half) / half * r * 0.7, (c.y as f32 + 0.5 - half) / half * r * 0.7);
    for &(c, hit) in &tel.shots {
        let (dx, dy) = spot(c);
        if hit {
            blip(mb, dx, dy, rgb(255, 96, 40), 0.16);
        } else {
            blip(mb, dx, dy, rgb(140, 255, 180), 0.095);
        }
    }
    if let Some(c) = tel.aim {
        let (dx, dy) = spot(c);
        let col = rgb(255, 236, 150);
        for (ox, oy) in [(1.0f32, 0.0f32), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            mb.cyl(at(cx + dx + ox * 12.0, cy + dy + oy * 12.0, 0.11), at(cx + dx + ox * 30.0, cy + dy + oy * 30.0, 0.11), 0.018, 0.018, 5, col, 0.9);
        }
    }
    if let Some(u) = tel.incoming {
        // an incoming shell closes on the middle of the scope while the warning ring pulses
        let (dx, dy) = ((-2.2f32).cos() * r * (1.0 - u), (-2.2f32).sin() * r * (1.0 - u));
        let p = at(cx + dx, cy + dy, 0.12);
        mb.blob(p, 0.14, rgb(255, 40, 30));
        mb.puff(p + n * 0.08, cr, cu, 0.6, Color::new(1.0, 0.2, 0.1, 0.8));
        let ring = r * (0.2 + 0.8 * (t * 1.6).fract());
        for k in 0..48 {
            let (a0, a1) = (k as f32 / 48.0 * TAU, (k + 1) as f32 / 48.0 * TAU);
            mb.cyl(polar(a0, ring, 0.085), polar(a1, ring, 0.085), 0.016, 0.016, 4, rgb(255, 70, 50), 0.8);
        }
    }

    // ---- dials
    for (i, dx) in [160.0f32, 460.0].iter().enumerate() {
        let v = tel.gauges[i].clamp(0.0, 1.0);
        let jitter = (t * 11.0 + i as f32 * 3.0).sin() * 0.006 + (t * 4.3 + i as f32).sin() * 0.008;
        let ang = PI * 0.8 + (v + jitter) * PI * 1.4;
        let (dir, side) = ((ang.cos(), ang.sin()), (-ang.sin(), ang.cos()));
        let q = |along: f32, across: f32, off: f32| at(dx + dir.0 * along + side.0 * across, 735.0 + dir.1 * along + side.1 * across, off);
        mb.tri_c([q(-18.0, 8.0, 0.09), q(-18.0, -8.0, 0.09), q(68.0, 0.0, 0.09)], [rgb(244, 76, 52); 3]);
        mb.lathe(at(*dx, 735.0, 0.07), n, &[(0.0, 0.13), (0.05, 0.11), (0.09, 0.05)], 16, &|_, _| rgb(206, 210, 222), 0.15);
    }

    // ---- bar meters
    for row in 0..2 {
        let v = tel.gauges[2 + row].clamp(0.0, 1.0);
        let lit = (v * 18.0).round() as i32;
        for s in 0..lit {
            let col = if row == 1 {
                if v >= 0.999 { rgb(70, 240, 120) } else { rgb(250, 170, 40) }
            } else if s < 4 {
                rgb(240, 80, 56)
            } else if s < 9 {
                rgb(250, 200, 50)
            } else {
                rgb(70, 230, 110)
            };
            let x = 113.0 + s as f32 * 25.0;
            let y = 885.0 + row as f32 * 18.0;
            mb.quad_c([at(x, y, 0.07), at(x + 18.0, y, 0.07), at(x + 18.0, y + 9.0, 0.07), at(x, y + 9.0, 0.07)], [col; 4]);
        }
    }

    // ---- one lamp per hit
    let found = tel.shots.iter().filter(|(_, hit)| *hit).count();
    let total = found;
    for k in 0..total.min(18) {
        let (x, y) = (95.0 + (k % 6) as f32 * 86.0, 978.0 + (k / 6) as f32 * 46.0);
        let p = at(x, y, 0.05);
        mb.lathe(p, n, &[(0.0, 0.12), (0.04, 0.1), (0.07, 0.05)], 12, &|_, _| rgb(255, 186, 50), 0.75);
        mb.puff(p + n * 0.09, cr, cu, 0.3, Color::new(1.0, 0.7, 0.2, 0.4));
    }
}

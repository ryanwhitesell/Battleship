//! The 3D world: camera, ocean, boards, ships, pegs, missiles and particle effects.
//!
//! macroquad has no lighting, so everything is built into vertex-coloured
//! meshes with a fake directional light baked into each face colour.

use crate::theme::Theme;
use battleship_core::{Coord, Orient, ShipKind};
use macroquad::models::{draw_mesh, Mesh, Vertex};
use crate::fx::{Blast, Shaders, Water};
use std::sync::atomic::{AtomicBool, Ordering};
use macroquad::prelude::*;
use macroquad::rand::gen_range;
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Own,
    Enemy,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum View {
    Overview,
    Enemy,
    Fleet,
}

impl View {
    pub fn next(self) -> View {
        match self {
            View::Overview => View::Enemy,
            View::Enemy => View::Fleet,
            View::Fleet => View::Overview,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            View::Overview => "BOTH",
            View::Enemy => "ENEMY",
            View::Fleet => "FLEET",
        }
    }
}

/// Height of the floating grid lines above the mean sea level.
pub const LINE_Y: f32 = 0.06;
/// Height at which aim tiles and markers float (above the highest crest).
pub const TILE_Y: f32 = 0.15;

// ------------------------------------------------------------------ layout

static BOARD_SQUARES: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(10);

/// Squares along each side of the current match's boards.
pub fn board() -> i32 {
    BOARD_SQUARES.load(Ordering::Relaxed)
}

pub fn set_board(n: i32) {
    BOARD_SQUARES.store(n.clamp(8, 16), Ordering::Relaxed);
}

/// World units per square: every board covers the same ten units, whatever its square count.
pub fn square() -> f32 {
    10.0 / board() as f32
}

/// Uniform scaling about `o`, used to fit models built for unit squares onto the current board.
pub fn scaled(o: Vec3) -> Mat4 {
    Mat4::from_translation(o) * Mat4::from_scale(Vec3::splat(square())) * Mat4::from_translation(-o)
}

/// World position (x, z) of the corner of cell (0,0) of a board. Boards are 10x10 units.
/// (Sea style only; the console style uses `frame`.)
pub fn board_origin(portrait: bool, side: Side) -> Vec2 {
    match (portrait, side) {
        (false, Side::Own) => vec2(-11.0, -5.0),
        (false, Side::Enemy) => vec2(1.0, -5.0),
        // enemy near the camera so it is the bigger target in portrait
        (true, Side::Own) => vec2(-5.0, -11.5),
        (true, Side::Enemy) => vec2(-5.0, 1.5),
    }
}

fn view_box(portrait: bool, view: View) -> (Vec2, Vec2) {
    let o = board_origin(portrait, Side::Own);
    let e = board_origin(portrait, Side::Enemy);
    let (mn, mx) = match view {
        View::Overview => (o.min(e), o.max(e) + Vec2::splat(10.0)),
        View::Enemy => (e, e + Vec2::splat(10.0)),
        View::Fleet => (o, o + Vec2::splat(10.0)),
    };
    (mn - Vec2::splat(0.3), mx + Vec2::splat(0.3))
}

// ------------------------------------------------------------------ board frames

/// A board's coordinate frame: cell (0,0)'s corner, the directions of +x and +y cells, and the
/// normal pointing out of the board toward the player.
#[derive(Clone, Copy)]
pub struct Frame {
    pub o: Vec3,
    pub u: Vec3,
    pub v: Vec3,
    pub n: Vec3,
}

impl Frame {
    pub fn point(&self, fx: f32, fy: f32) -> Vec3 {
        self.o + self.u * fx + self.v * fy
    }
    pub fn cell(&self, c: Coord) -> Vec3 {
        self.point(c.x as f32 + 0.5, c.y as f32 + 0.5)
    }
    pub fn local(&self, p: Vec3) -> Vec2 {
        let d = p - self.o;
        vec2(d.dot(self.u) / self.u.length_squared(), d.dot(self.v) / self.v.length_squared())
    }
}

/// Height of the own-fleet tray's surface on the console.
pub const TRAY_Y: f32 = 0.72;
/// How far the upright lid leans back from vertical.
pub const LID_TILT: f32 = 0.24;

/// The hinge line where the lid meets the base.
pub fn lid_hinge() -> Vec3 {
    vec3(0.0, 1.0, 0.6)
}

/// Direction up along the lid.
pub fn lid_up() -> Vec3 {
    vec3(0.0, LID_TILT.cos(), -LID_TILT.sin())
}

pub fn frame(console: bool, portrait: bool, side: Side) -> Frame {
    if !console {
        let o = board_origin(portrait, side);
        return Frame { o: vec3(o.x, 0.0, o.y), u: Vec3::X, v: Vec3::Z, n: Vec3::Y };
    }
    match side {
        // the tray lies flat in front; row A is nearest the console, row J nearest you
        Side::Own => Frame { o: vec3(-5.0, TRAY_Y, 5.2), u: Vec3::X, v: Vec3::Z, n: Vec3::Y },
        // the enemy board stands upright in the lid; row A at the top
        Side::Enemy => {
            let up = lid_up();
            Frame { o: lid_hinge() + up * 12.0 + Vec3::X * -5.0, u: Vec3::X, v: -up, n: vec3(0.0, LID_TILT.sin(), LID_TILT.cos()) }
        }
    }
}

/// Points the camera should keep in view for each preset.
fn view_points(console: bool, portrait: bool, view: View) -> Vec<Vec3> {
    if !console {
        let (mn, mx) = view_box(portrait, view);
        return vec![
            vec3(mn.x, 0.0, mn.y),
            vec3(mx.x, 0.0, mn.y),
            vec3(mn.x, 0.0, mx.y),
            vec3(mx.x, 0.0, mx.y),
            vec3(mn.x, 0.4, mn.y),
            vec3(mx.x, 0.4, mn.y),
        ];
    }
    let tray = frame(true, portrait, Side::Own);
    let lid = frame(true, portrait, Side::Enemy);
    let mut tray_pts = vec![tray.point(-1.3, -1.3), tray.point(11.3, -1.3), tray.point(-1.3, 11.3), tray.point(11.3, 11.3)];
    let mut lid_pts = vec![lid.point(-1.5, -2.6), lid.point(11.5, -2.6), lid.point(-1.5, 11.4), lid.point(11.5, 11.4)];
    let strip = vec![vec3(-6.0, 1.0, 1.0), vec3(6.0, 1.0, 1.0), vec3(-6.0, 1.0, 4.4), vec3(6.0, 1.0, 4.4)];
    match view {
        View::Overview => {
            let up = lid_up();
            let top = lid_hinge() + up * 12.7;
            let mut v = vec![
                vec3(-13.0, 0.3, -1.0),
                vec3(13.0, 0.3, -1.0),
                vec3(-13.0, 0.5, 16.4),
                vec3(13.0, 0.5, 16.4),
                vec3(-13.6, top.y, top.z),
                vec3(13.6, top.y, top.z),
            ];
            v.extend(strip);
            v
        }
        View::Enemy => {
            lid_pts.extend(strip);
            lid_pts
        }
        View::Fleet => {
            tray_pts.extend(strip);
            tray_pts
        }
    }
}

// ------------------------------------------------------------------ camera

#[derive(Clone, Copy)]
pub struct Cam {
    pub pos: Vec3,
    pub target: Vec3,
    pub w: f32,
    pub h: f32,
    pub portrait: bool,
    pub console: bool,
    vp: Mat4,
    inv: Mat4,
}

pub const FOVY: f32 = 0.62;

impl Cam {
    fn make(pos: Vec3, target: Vec3, w: f32, h: f32, portrait: bool, console: bool) -> Cam {
        let c = Camera3D { position: pos, target, up: Vec3::Y, fovy: FOVY, z_near: 3.0, z_far: 300.0, ..Default::default() };
        let vp = c.matrix();
        Cam { pos, target, w, h, portrait, console, vp, inv: vp.inverse() }
    }

    /// Projection only (no inverse): cheap enough for the fitting search.
    fn light(pos: Vec3, target: Vec3, w: f32, h: f32, portrait: bool, console: bool) -> Cam {
        let c = Camera3D { position: pos, target, up: Vec3::Y, fovy: FOVY, z_near: 3.0, z_far: 300.0, ..Default::default() };
        Cam { pos, target, w, h, portrait, console, vp: c.matrix(), inv: Mat4::IDENTITY }
    }

    /// Frames `view` inside `area` (the part of the screen not covered by the HUD).
    pub fn fit(view: View, area: Rect, w: f32, h: f32, portrait: bool, yaw: f32, pitch_in: f32, console: bool) -> Cam {
        let pts = view_points(console, portrait, view);
        let pitch: f32 = if pitch_in > 0.0 {
            pitch_in
        } else if console {
            if portrait {
                0.8
            } else {
                0.62
            }
        } else if portrait {
            1.0
        } else {
            0.86
        };
        let (mut lo, mut hi3) = (pts[0], pts[0]);
        for p in &pts {
            lo = lo.min(*p);
            hi3 = hi3.max(*p);
        }
        let mut target = (lo + hi3) * 0.5;
        if !console {
            target.y = 0.0;
        }
        let dir = vec3(yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos());
        let inset = area.w.min(area.h) * 0.03;
        let inner = Rect::new(area.x + inset, area.y + inset, area.w - 2.0 * inset, area.h - 2.0 * inset);
        let mut cam = Cam::make(target + dir * 30.0, target, w, h, portrait, console);
        for _ in 0..12 {
            let (mut dlo, mut dhi) = (6.0f32, 200.0f32);
            for _ in 0..22 {
                let mid = (dlo + dhi) * 0.5;
                let c = Cam::light(target + dir * mid, target, w, h, portrait, console);
                if pts.iter().all(|p| inner.contains(c.project(*p))) {
                    dhi = mid;
                } else {
                    dlo = mid;
                }
            }
            cam = Cam::light(target + dir * dhi, target, w, h, portrait, console);
            let sp: Vec<Vec2> = pts.iter().map(|p| cam.project(*p)).collect();
            let (mut a, mut b) = (sp[0], sp[0]);
            for p in &sp {
                a = a.min(*p);
                b = b.max(*p);
            }
            let err = (a + b) * 0.5 - vec2(area.x + area.w * 0.5, area.y + area.h * 0.5);
            let unit = dhi * 2.0 * (FOVY * 0.5).tan() / h;
            if console {
                let (r, u) = cam.axes();
                target += r * err.x * unit * 0.8 - u * err.y * unit * 0.8;
            } else {
                target.x += err.x * unit * 0.8;
                target.z += err.y * unit * 0.8 / pitch.sin().max(0.4);
            }
        }
        Cam::make(cam.pos, cam.target, w, h, portrait, console)
    }

    pub fn lerp(a: &Cam, b: &Cam, t: f32) -> Cam {
        Cam::make(a.pos.lerp(b.pos, t), a.target.lerp(b.target, t), a.w, a.h, a.portrait, a.console)
    }

    pub fn shaken(&self, off: Vec2) -> Cam {
        let d = off * 0.012 * self.pos.distance(self.target) * 0.1;
        Cam::make(self.pos + vec3(d.x, d.y, 0.0), self.target + vec3(d.x, d.y, 0.0), self.w, self.h, self.portrait, self.console)
    }

    /// The user's zoom (1 = framed) and pan (world units on the water plane).
    pub fn zoomed(&self, zoom: f32, pan: Vec2) -> Cam {
        let target = self.target + vec3(pan.x, 0.0, pan.y);
        let off = (self.pos - self.target) / zoom.max(0.1);
        Cam::make(target + off, target, self.w, self.h, self.portrait, self.console)
    }

    /// Orbit around the target: `yaw` turns around the vertical axis, `dpitch` tilts up/down.
    pub fn orbited(&self, yaw: f32, dpitch: f32) -> Cam {
        let o = self.pos - self.target;
        let d = o.length().max(0.01);
        let p = (o.y / d).clamp(-1.0, 1.0).asin();
        let a = o.x.atan2(o.z);
        let p2 = (p + dpitch).clamp(0.22, 1.5);
        let a2 = a + yaw;
        let no = vec3(a2.sin() * p2.cos(), p2.sin(), a2.cos() * p2.cos()) * d;
        Cam::make(self.target + no, self.target, self.w, self.h, self.portrait, self.console)
    }

    /// World units per screen pixel at the focus point.
    pub fn unit_per_px(&self) -> f32 {
        self.pos.distance(self.target) * 2.0 * (FOVY * 0.5).tan() / self.h
    }

    pub fn pitch_sin(&self) -> f32 {
        ((self.pos.y - self.target.y) / self.pos.distance(self.target)).max(0.35)
    }

    /// Camera right and up vectors, for billboards.
    pub fn axes(&self) -> (Vec3, Vec3) {
        let f = (self.target - self.pos).normalize();
        let r = f.cross(Vec3::Y).normalize();
        let u = r.cross(f).normalize();
        (r, u)
    }

    pub fn camera3d(&self) -> Camera3D {
        Camera3D { position: self.pos, target: self.target, up: Vec3::Y, fovy: FOVY, z_near: 3.0, z_far: 300.0, ..Default::default() }
    }

    pub fn project(&self, p: Vec3) -> Vec2 {
        let c = self.vp * p.extend(1.0);
        if c.w.abs() < 1e-5 {
            return vec2(-9999.0, -9999.0);
        }
        let n = c.truncate() / c.w;
        vec2((n.x * 0.5 + 0.5) * self.w, (0.5 - n.y * 0.5) * self.h)
    }

    /// Pixels covered by one board cell at `p` (for sizing 2D effects).
    pub fn cell_px(&self, p: Vec3) -> f32 {
        self.project(p).distance(self.project(p + vec3(1.0, 0.0, 0.0))).max(8.0)
    }

    /// Where a screen point meets the plane through `point` with `normal`.
    pub fn plane_hit(&self, s: Vec2, point: Vec3, normal: Vec3) -> Option<Vec3> {
        let n = vec2(2.0 * s.x / self.w - 1.0, 1.0 - 2.0 * s.y / self.h);
        let a = self.inv.project_point3(vec3(n.x, n.y, -1.0));
        let b = self.inv.project_point3(vec3(n.x, n.y, 1.0));
        let d = b - a;
        let den = d.dot(normal);
        if den.abs() < 1e-6 {
            return None;
        }
        let t = (point - a).dot(normal) / den;
        if t < 0.0 {
            return None;
        }
        Some(a + d * t)
    }

    /// Where a screen point lands on the water plane (x, z).
    pub fn ground(&self, s: Vec2) -> Option<Vec2> {
        self.plane_hit(s, Vec3::ZERO, Vec3::Y).map(|p| vec2(p.x, p.z))
    }

    pub fn frame(&self, side: Side) -> Frame {
        let f = frame(self.console, self.portrait, side);
        Frame { u: f.u * square(), v: f.v * square(), ..f }
    }

    pub fn origin(&self, side: Side) -> Vec2 {
        board_origin(self.portrait, side)
    }

    pub fn cell_center(&self, side: Side, c: Coord) -> Vec3 {
        self.frame(side).cell(c)
    }

    pub fn cell_at(&self, side: Side, s: Vec2) -> Option<Coord> {
        let fr = self.frame(side);
        let p = self.plane_hit(s, fr.o, fr.n)?;
        let l = fr.local(p);
        let n = board() as f32;
        if (0.0..n).contains(&l.x) && (0.0..n).contains(&l.y) {
            Some(Coord::new(l.x as i8, l.y as i8))
        } else {
            None
        }
    }
}

// ------------------------------------------------------------------ meshes

pub struct Mb {
    v: Vec<Vertex>,
    i: Vec<u16>,
    tex: Option<Texture2D>,
    tex_id: Option<u32>,
    /// See-through geometry, held back until everything solid is down.
    glass: Vec<(Vec<Vertex>, Vec<u16>)>,
    /// While set, everything added is scaled by the factor about the point.
    pub grow: Option<(Vec3, f32)>,
    /// While set, everything added is moved through this transform first.
    pub warp: Option<Mat4>,
}

pub fn lit(base: Color, n: Vec3, glow: f32) -> Color {
    let nn = n.normalize_or_zero();
    let key = vec3(-0.45, 0.85, 0.35).normalize();
    let fill = vec3(0.55, 0.25, -0.6).normalize();
    let half = (key + vec3(0.0, 0.5, 0.85).normalize()).normalize();
    let d = nn.dot(key).max(0.0);
    let f = nn.dot(fill).max(0.0);
    let hemi = 0.40 + 0.16 * nn.y;
    let k = hemi + 0.56 * d + 0.12 * f + glow;
    let spec = nn.dot(half).max(0.0).powf(20.0) * 0.14;
    Color::new((base.r * k + spec).min(1.0), (base.g * k + spec).min(1.0), (base.b * k + spec).min(1.0), base.a)
}

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    Color::new(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t, a.a + (b.a - a.a) * t)
}

pub fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0)
}

fn smooth(x: f32, a: f32, b: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn basis(d: Vec3) -> (Vec3, Vec3) {
    let up = if d.y.abs() > 0.95 { Vec3::X } else { Vec3::Y };
    let r = d.cross(up).normalize();
    let u = r.cross(d).normalize();
    (r, u)
}

impl Mb {
    pub fn new() -> Self {
        Mb { v: Vec::with_capacity(8192), i: Vec::with_capacity(12288), tex: None, tex_id: None, glass: Vec::new(), grow: None, warp: None }
    }

    pub fn flush(&mut self) {
        if self.v.is_empty() {
            return;
        }
        let mesh = Mesh { vertices: std::mem::take(&mut self.v), indices: std::mem::take(&mut self.i), texture: self.tex.clone() };
        draw_mesh(&mesh);
        self.v = mesh.vertices;
        self.v.clear();
        self.i = mesh.indices;
        self.i.clear();
    }

    /// Queues see-through triangles. Soft particles must not write depth, or their invisible rims
    /// punch round holes in whatever is drawn behind them.
    fn glass(&mut self, points: &[(Vec3, Color)], indices: &[u16]) {
        let fits = self.glass.last().map(|(v, i)| v.len() + points.len() < 6000 && i.len() + indices.len() < 4500).unwrap_or(false);
        if !fits {
            self.glass.push((Vec::with_capacity(1600), Vec::with_capacity(4500)));
        }
        let (grow, warp) = (self.grow, self.warp);
        if let Some((v, i)) = self.glass.last_mut() {
            let base = v.len() as u16;
            v.extend(points.iter().map(|(p, c)| {
                let p = warp.map_or(*p, |m| m.transform_point3(*p));
                let p = grow.map_or(p, |(o, k)| o + (p - o) * k);
                Vertex::new(p.x, p.y, p.z, 0.0, 0.0, *c)
            }));
            i.extend(indices.iter().map(|k| base + k));
        }
    }

    /// Draws the see-through pass. Call once, after the last `flush` of the solid scene.
    pub fn flush_glass(&mut self, sh: &Shaders) {
        sh.glass(std::mem::take(&mut self.glass));
    }

    fn place(&self, p: Vec3) -> Vec3 {
        let p = self.warp.map_or(p, |m| m.transform_point3(p));
        match self.grow {
            Some((c, k)) => c + (p - c) * k,
            None => p,
        }
    }

    fn room(&mut self) {
        if self.tex_id.is_some() {
            self.flush();
            self.tex = None;
            self.tex_id = None;
        }
        if self.i.len() > 3800 || self.v.len() > 7000 {
            self.flush();
        }
    }

    fn room_tex(&mut self, id: u32, tex: &Texture2D) {
        if self.tex_id != Some(id) {
            self.flush();
            self.tex = Some(tex.clone());
            self.tex_id = Some(id);
        }
        if self.i.len() > 3800 || self.v.len() > 7000 {
            self.flush();
        }
    }

    /// A textured quad. `uv` are in 0..1 texture space.
    pub fn quad_uv(&mut self, id: u32, tex: &Texture2D, p: [Vec3; 4], uv: [Vec2; 4], col: Color) {
        self.room_tex(id, tex);
        let mut ix = [0u16; 4];
        for k in 0..4 {
            self.v.push(Vertex::new(p[k].x, p[k].y, p[k].z, uv[k].x, uv[k].y, col));
            ix[k] = (self.v.len() - 1) as u16;
        }
        self.i.extend_from_slice(&[ix[0], ix[1], ix[2], ix[0], ix[2], ix[3]]);
    }

    /// A textured quad with a colour at each corner.
    pub fn quad_uv_c(&mut self, id: u32, tex: &Texture2D, p: [Vec3; 4], uv: [Vec2; 4], col: [Color; 4]) {
        self.room_tex(id, tex);
        let base = self.v.len() as u16;
        for k in 0..4 {
            self.v.push(Vertex::new(p[k].x, p[k].y, p[k].z, uv[k].x, uv[k].y, col[k]));
        }
        self.i.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Soft rectangular contact shadow lying in the plane spanned by `a` and `b` (unit axes).
    pub fn soft_shadow(&mut self, c: Vec3, a: Vec3, b: Vec3, ha: f32, hb: f32, blur: f32, alpha: f32) {
        let solid = Color::new(0.0, 0.0, 0.0, alpha);
        let none = Color::new(0.0, 0.0, 0.0, 0.0);
        let p = |x: f32, y: f32| c + a * x + b * y;
        let (ia, ib, oa, ob) = (ha, hb, ha + blur, hb + blur);
        self.quad_c([p(-ia, -ib), p(ia, -ib), p(ia, ib), p(-ia, ib)], [solid; 4]);
        self.quad_c([p(-ia, -ib), p(ia, -ib), p(oa, -ob), p(-oa, -ob)], [solid, solid, none, none]);
        self.quad_c([p(ia, -ib), p(ia, ib), p(oa, ob), p(oa, -ob)], [solid, solid, none, none]);
        self.quad_c([p(ia, ib), p(-ia, ib), p(-oa, ob), p(oa, ob)], [solid, solid, none, none]);
        self.quad_c([p(-ia, ib), p(-ia, -ib), p(-oa, -ob), p(-oa, ob)], [solid, solid, none, none]);
    }

    fn vert(&mut self, p: Vec3, c: Color) -> u16 {
        let p = self.place(p);
        self.v.push(Vertex::new(p.x, p.y, p.z, 0.0, 0.0, c));
        (self.v.len() - 1) as u16
    }

    pub fn tri_c(&mut self, p: [Vec3; 3], c: [Color; 3]) {
        if c.iter().any(|c| c.a < 0.97) {
            self.glass(&[(p[0], c[0]), (p[1], c[1]), (p[2], c[2])], &[0, 1, 2]);
            return;
        }
        self.room();
        let a = self.vert(p[0], c[0]);
        let b = self.vert(p[1], c[1]);
        let d = self.vert(p[2], c[2]);
        self.i.extend_from_slice(&[a, b, d]);
    }

    pub fn quad_c(&mut self, p: [Vec3; 4], c: [Color; 4]) {
        if c.iter().any(|c| c.a < 0.97) {
            self.glass(&[(p[0], c[0]), (p[1], c[1]), (p[2], c[2]), (p[3], c[3])], &[0, 1, 2, 0, 2, 3]);
            return;
        }
        self.room();
        let a = self.vert(p[0], c[0]);
        let b = self.vert(p[1], c[1]);
        let d = self.vert(p[2], c[2]);
        let e = self.vert(p[3], c[3]);
        self.i.extend_from_slice(&[a, b, d, a, d, e]);
    }

    /// Flat-shaded quad; the normal comes from the winding (flipped to face up when mostly vertical).
    pub fn quad(&mut self, p: [Vec3; 4], col: Color, glow: f32) {
        let mut n = (p[1] - p[0]).cross(p[2] - p[0]);
        if n.y < 0.0 && n.y.abs() > n.x.abs().max(n.z.abs()) {
            n = -n;
        }
        let c = lit(col, n, glow);
        self.quad_c(p, [c; 4]);
    }

    /// Flat-shaded quad whose normal is forced to face `hint`.
    pub fn quad_n(&mut self, p: [Vec3; 4], col: Color, glow: f32, hint: Vec3) {
        let mut n = (p[1] - p[0]).cross(p[2] - p[0]);
        if n.dot(hint) < 0.0 {
            n = -n;
        }
        let c = lit(col, n, glow);
        self.quad_c(p, [c; 4]);
    }

    /// Axis-aligned box.
    pub fn cuboid(&mut self, c: Vec3, h: Vec3, col: Color) {
        let (x0, x1, y0, y1, z0, z1) = (c.x - h.x, c.x + h.x, c.y - h.y, c.y + h.y, c.z - h.z, c.z + h.z);
        let v = |x, y, z| vec3(x, y, z);
        self.quad([v(x0, y1, z0), v(x1, y1, z0), v(x1, y1, z1), v(x0, y1, z1)], col, 0.0);
        self.quad_n([v(x0, y0, z1), v(x1, y0, z1), v(x1, y1, z1), v(x0, y1, z1)], col, 0.0, Vec3::Z);
        self.quad_n([v(x0, y0, z0), v(x1, y0, z0), v(x1, y1, z0), v(x0, y1, z0)], mix(col, BLACK, 0.12), 0.0, -Vec3::Z);
        self.quad_n([v(x1, y0, z0), v(x1, y0, z1), v(x1, y1, z1), v(x1, y1, z0)], mix(col, BLACK, 0.05), 0.0, Vec3::X);
        self.quad_n([v(x0, y0, z0), v(x0, y0, z1), v(x0, y1, z1), v(x0, y1, z0)], mix(col, BLACK, 0.2), 0.0, -Vec3::X);
    }

    /// A surface of revolution along `d` from `o`. `prof` is (distance along axis, radius).
    /// `col(segment, side)` colours each patch. Ends with radius > 0 are capped.
    pub fn lathe(&mut self, o: Vec3, d: Vec3, prof: &[(f32, f32)], sides: usize, col: &dyn Fn(usize, usize) -> Color, glow: f32) {
        if prof.len() < 2 {
            return;
        }
        let d = d.normalize();
        let (r, u) = basis(d);
        let ring = |k: usize, s: usize| {
            let a = s as f32 / sides as f32 * TAU;
            o + d * prof[k].0 + (r * a.cos() + u * a.sin()) * prof[k].1
        };
        for k in 0..prof.len() - 1 {
            let dl = (prof[k + 1].0 - prof[k].0).abs().max(1e-4);
            let slope = (prof[k].1 - prof[k + 1].1) / dl;
            for s in 0..sides {
                let a0 = s as f32 / sides as f32 * TAU;
                let a1 = (s + 1) as f32 / sides as f32 * TAU;
                let n0 = r * a0.cos() + u * a0.sin() + d * slope;
                let n1 = r * a1.cos() + u * a1.sin() + d * slope;
                let base = col(k, s);
                let (c0, c1) = (lit(base, n0, glow), lit(base, n1, glow));
                self.quad_c([ring(k, s), ring(k, s + 1), ring(k + 1, s + 1), ring(k + 1, s)], [c0, c1, c1, c0]);
            }
        }
        for (k, dirn) in [(0usize, -1.0f32), (prof.len() - 1, 1.0)] {
            if prof[k].1 > 0.004 {
                let seg = if k == 0 { 0 } else { prof.len() - 2 };
                let centre = o + d * prof[k].0;
                for s in 0..sides {
                    let c = lit(col(seg, s), d * dirn, glow);
                    self.tri_c([centre, ring(k, s), ring(k, s + 1)], [c; 3]);
                }
            }
        }
    }

    /// Cylinder (or cone) between two points.
    pub fn cyl(&mut self, a: Vec3, b: Vec3, ra: f32, rb: f32, sides: usize, col: Color, glow: f32) {
        let len = a.distance(b);
        if len < 1e-4 {
            return;
        }
        self.lathe(a, b - a, &[(0.0, ra), (len, rb)], sides, &|_, _| col, glow);
    }

    /// Upright prism (a cylinder with `sides` sides).
    pub fn prism(&mut self, c: Vec3, r0: f32, r1: f32, h: f32, sides: usize, col: Color, glow: f32) {
        self.cyl(c, c + vec3(0.0, h, 0.0), r0, r1, sides, col, glow);
    }

    /// Soft round billboard: opaque-ish in the middle, fading to nothing at the rim.
    pub fn puff(&mut self, c: Vec3, right: Vec3, up: Vec3, size: f32, col: Color) {
        let n = 14;
        let rim = Color::new(col.r, col.g, col.b, 0.0);
        let mut pts = Vec::with_capacity(n + 1);
        pts.push((c, col));
        for k in 0..n {
            let a = k as f32 / n as f32 * TAU;
            pts.push((c + (right * a.cos() + up * a.sin()) * size, rim));
        }
        let mut ix = Vec::with_capacity(n * 3);
        for k in 0..n {
            ix.extend_from_slice(&[0, 1 + k as u16, 1 + ((k + 1) % n) as u16]);
        }
        self.glass(&pts, &ix);
    }

    /// Flat disc facing up.
    pub fn disc(&mut self, c: Vec3, r: f32, sides: usize, col: Color) {
        self.room();
        let mid = self.vert(c, col);
        let first = self.v.len() as u16;
        for k in 0..sides {
            let a = k as f32 / sides as f32 * TAU;
            self.vert(c + vec3(a.cos() * r, 0.0, a.sin() * r), col);
        }
        for k in 0..sides {
            self.i.extend_from_slice(&[mid, first + k as u16, first + ((k + 1) % sides) as u16]);
        }
    }

    /// Flat ring facing up.
    pub fn ring(&mut self, c: Vec3, r0: f32, r1: f32, sides: usize, col: Color) {
        for k in 0..sides {
            let a0 = k as f32 / sides as f32 * TAU;
            let a1 = (k + 1) as f32 / sides as f32 * TAU;
            let p = |a: f32, r: f32| c + vec3(a.cos() * r, 0.0, a.sin() * r);
            self.quad_c([p(a0, r0), p(a1, r0), p(a1, r1), p(a0, r1)], [col; 4]);
        }
    }

    /// Sphere-ish blob (a few rings) for fire/smoke/lamps.
    pub fn blob(&mut self, c: Vec3, r: f32, col: Color) {
        let n = 8;
        let rings = [(-0.9f32, 0.45f32), (-0.45, 0.88), (0.0, 1.0), (0.45, 0.88), (0.9, 0.45)];
        for k in 0..rings.len() - 1 {
            let (y0, s0) = rings[k];
            let (y1, s1) = rings[k + 1];
            for i in 0..n {
                let a0 = i as f32 / n as f32 * TAU;
                let a1 = (i + 1) as f32 / n as f32 * TAU;
                let p = |a: f32, y: f32, s: f32| c + vec3(a.cos() * s * r, y * r, a.sin() * s * r);
                let nm = vec3((a0.cos() + a1.cos()) * 0.5, (y0 + y1) * 0.5 * 1.1, (a0.sin() + a1.sin()) * 0.5);
                let cc = lit(col, nm, 0.0);
                self.quad_c([p(a0, y0, s0), p(a1, y0, s0), p(a1, y1, s1), p(a0, y1, s1)], [cc; 4]);
            }
        }
        let tc = lit(col, Vec3::Y, 0.0);
        let top = c + vec3(0.0, r, 0.0);
        for i in 0..n {
            let a0 = i as f32 / n as f32 * TAU;
            let a1 = (i + 1) as f32 / n as f32 * TAU;
            let p = |a: f32| c + vec3(a.cos() * 0.45 * r, 0.9 * r, a.sin() * 0.45 * r);
            self.tri_c([top, p(a0), p(a1)], [tc; 3]);
        }
    }
}

// ------------------------------------------------------------------ palette

#[derive(Clone, Copy)]
#[allow(dead_code)]
pub struct Env {
    pub sky_top: Color,
    pub horizon: Color,
    pub sea_deep: Color,
    pub sea_light: Color,
    pub grid: Color,
    pub frame: Color,
    pub sun: Color,
    pub sun_dir: Vec2,
    pub night: bool,
}

pub fn env(theme_index: usize, th: &Theme) -> Env {
    let base = Env {
        sky_top: th.top,
        horizon: rgb(205, 236, 255),
        sea_deep: rgb(14, 84, 150),
        sea_light: rgb(70, 185, 235),
        grid: Color::new(1.0, 1.0, 1.0, 0.8),
        frame: rgb(120, 84, 52),
        sun: rgb(255, 240, 180),
        sun_dir: vec2(0.7, -0.9),
        night: false,
    };
    match theme_index % crate::theme::COUNT {
        0 => base,
        1 => Env {
            sky_top: rgb(4, 8, 28),
            horizon: rgb(24, 44, 92),
            sea_deep: rgb(4, 14, 40),
            sea_light: rgb(26, 62, 120),
            grid: Color::new(0.6, 0.8, 1.0, 0.75),
            frame: rgb(52, 62, 84),
            sun: rgb(235, 242, 255),
            sun_dir: vec2(0.6, -0.9),
            night: true,
            ..base
        },
        2 => Env {
            sky_top: rgb(70, 36, 120),
            horizon: rgb(255, 160, 90),
            sea_deep: rgb(60, 24, 80),
            sea_light: rgb(230, 120, 110),
            grid: Color::new(1.0, 0.9, 0.7, 0.75),
            frame: rgb(96, 56, 56),
            sun: rgb(255, 220, 130),
            sun_dir: vec2(0.0, -1.0),
            ..base
        },
        3 => Env {
            sky_top: rgb(40, 30, 24),
            horizon: rgb(130, 100, 70),
            sea_deep: rgb(36, 70, 66),
            sea_light: rgb(100, 150, 130),
            grid: Color::new(1.0, 0.95, 0.8, 0.75),
            frame: rgb(110, 70, 36),
            sun: rgb(255, 230, 170),
            sun_dir: vec2(-0.6, -0.9),
            ..base
        },
        _ => Env {
            sky_top: rgb(8, 30, 70),
            horizon: rgb(20, 60, 120),
            sea_deep: rgb(8, 36, 84),
            sea_light: rgb(30, 100, 170),
            grid: Color::new(0.5, 0.95, 1.0, 0.85),
            frame: rgb(30, 70, 120),
            sun: rgb(150, 220, 255),
            sun_dir: vec2(0.0, -1.0),
            night: true,
            ..base
        },
    }
}

// ------------------------------------------------------------------ graphics detail

static HD: AtomicBool = AtomicBool::new(true);

/// High detail adds fittings to the ships and the upper layer to the sea grid.
pub fn set_hd(on: bool) {
    HD.store(on, Ordering::Relaxed);
}

fn hd() -> bool {
    HD.load(Ordering::Relaxed)
}

/// Height of the upper layer of the sea grid.
const GRID_TOP: f32 = 0.62;

// ------------------------------------------------------------------ the sea

fn wave(x: f32, z: f32, t: f32) -> f32 {
    (x * 0.55 + t * 0.9).sin() * 0.5 + (z * 0.7 - t * 0.7).sin() * 0.35 + ((x + z) * 0.31 + t * 0.5).sin() * 0.4
        + ((x * 1.3 - z * 0.9) + t * 1.4).sin() * 0.12
}

fn lattice(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA6B);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 13;
    (h & 0xFFFF) as f32 / 65535.0
}

/// Smooth value noise in 0..1.
pub fn vnoise(x: f32, y: f32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (x - ix, y - iy);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let (i, j) = (ix as i32, iy as i32);
    let a = lattice(i, j) + (lattice(i + 1, j) - lattice(i, j)) * sx;
    let b = lattice(i, j + 1) + (lattice(i + 1, j + 1) - lattice(i, j + 1)) * sx;
    a + (b - a) * sy
}

/// Wandering, broken swells: several fronts of different heading and speed, each only alive in patches.
/// Returns 0..1.
pub fn swells(x: f32, y: f32, t: f32) -> f32 {
    let wx = (vnoise(x * 0.31 + t * 0.07, y * 0.31) - 0.5) * 3.4;
    let wy = (vnoise(x * 0.29 - 7.0, y * 0.29 - t * 0.06) - 0.5) * 3.4;
    let (x, y) = (x + wx, y + wy);
    let mut top: f32 = 0.0;
    for (dx, dy, freq, speed, salt) in [(0.8f32, 0.6f32, 0.21f32, 0.23f32, 0.0f32), (-0.35, 0.94, 0.29, 0.31, 11.0), (0.97, -0.24, 0.37, 0.41, 23.0)] {
        let phase = ((x * dx + y * dy) * freq - t * speed + salt * 0.37).rem_euclid(1.0);
        let crest = (-((phase - 0.5) * 7.5).powi(2)).exp();
        let gate = vnoise(x * 0.27 + salt - t * speed * 0.8, y * 0.27 + salt * 1.7 + t * 0.05);
        top = top.max(crest * smooth(gate, 0.4, 0.72));
    }
    top
}

/// Water surface height. Waves are tall near the boards and calm toward the horizon.
pub fn sea_h(x: f32, z: f32, t: f32, focus: Vec3) -> f32 {
    let near = ((x - focus.x).powi(2) + (z - focus.z).powi(2)).sqrt();
    let amp = (1.0 - near / 80.0).clamp(0.2, 1.0) * 0.085;
    let reach = (1.0 - near / 46.0).clamp(0.0, 1.0);
    // long rolling swells set the shape; short waves and the odd soft breaker only dress it
    let long = ((x * 0.34 + z * 0.19 - t * 0.78 + (vnoise(x * 0.07, z * 0.07) - 0.5) * 3.0).sin() * 0.62
        + (x * -0.15 + z * 0.29 - t * 0.57 + 2.1).sin() * 0.38)
        * 0.19
        * (0.4 + 0.6 * reach);
    let rough = (vnoise(x * 0.8 + t * 0.45, z * 0.8 - t * 0.3) - 0.5) * 0.05;
    long + wave(x, z, t * 0.85) * amp * (0.7 + 0.6 * vnoise(x * 0.17 - t * 0.08, z * 0.17)) + rough + swells(x, z, t * 0.8) * 0.13 * reach
}

/// How high a floating ship should ride at this moment, so the heavier sea lifts it instead of swallowing it.
pub fn ride(origin: Vec2, at: Coord, len: u8, vertical: bool, t: f32, focus: Vec3) -> Vec3 {
    let mut h = 0.0;
    for i in 0..len {
        let (dx, dz) = if vertical { (0.5, i as f32 + 0.5) } else { (i as f32 + 0.5, 0.5) };
        h += sea_h(origin.x + (at.x as f32 + dx) * square(), origin.y + (at.y as f32 + dz) * square(), t, focus);
    }
    vec3(0.0, (h / len.max(1) as f32) * 0.85 + 0.04, 0.0)
}

/// Sea, sky backdrop, sun, islands and clouds (or the room, in console style).
pub fn draw_environment(mb: &mut Mb, sh: &Shaders, cam: &Cam, e: &Env, t: f32, boards: &[Side], grid: bool) {
    let far = vec2(-999.0, -999.0);
    let mut projected = [far; 2];
    for (slot, side) in projected.iter_mut().zip(boards) {
        *slot = cam.origin(*side);
    }
    let focus = cam.target;
    let segs = 28;
    let (r, hgt) = (120.0f32, 90.0f32);
    for i in 0..segs {
        let a0 = i as f32 / segs as f32 * TAU;
        let a1 = (i + 1) as f32 / segs as f32 * TAU;
        let p = |a: f32, y: f32| vec3(focus.x + a.cos() * r, y, focus.z + a.sin() * r);
        mb.quad_c([p(a0, -2.0), p(a1, -2.0), p(a1, hgt), p(a0, hgt)], [e.horizon, e.horizon, e.sky_top, e.sky_top]);
    }
    let sd = vec3(e.sun_dir.x, 0.0, e.sun_dir.y).normalize_or_zero();
    let sp = vec3(focus.x + sd.x * 100.0, 26.0, focus.z + sd.z * 100.0 - 10.0);
    mb.blob(sp, 7.0, e.sun);
    for (s, a) in [(11.0, 0.18f32), (16.0, 0.09)] {
        mb.blob(sp, s, Color::new(e.sun.r, e.sun.g, e.sun.b, a));
    }

    // the open sea, shaded per pixel: a coarse skirt out to the horizon and a fine patch around the action
    mb.flush();
    let sun_light = vec3(sd.x * 0.55, 0.62, sd.z * 0.55 - 0.35);
    let water = Water {
        u: Vec3::X,
        v: Vec3::Z,
        n: Vec3::Y,
        cam: cam.pos,
        light: sun_light,
        deep: mix(e.sea_deep, BLACK, 0.42),
        shallow: mix(e.sea_deep, e.sea_light, 0.55),
        sky_lo: mix(e.sea_light, e.horizon, 0.35),
        sky_hi: mix(e.horizon, WHITE, if e.night { 0.12 } else { 0.35 }),
        sun: mix(e.sun, BLACK, if e.night { 0.25 } else { 0.0 }),
        fog: e.horizon,
        focus,
        sea: true,
        grid,
        boards: projected,
        squares: board() as f32,
        time: t,
    };
    let (n, size) = (26usize, 150.0f32);
    let step = size * 2.0 / n as f32;
    let cx = (focus.x / step).round() * step;
    let cz = (focus.z / step).round() * step;
    sh.water_grid(&water, cx - size, cz - size, step, n, &|x, z| sea_h(x, z, t, focus) - 0.2);
    let (fine, m) = (0.9f32, 46usize);
    let fx0 = (focus.x / fine).round() * fine - fine * m as f32 * 0.5;
    let fz0 = (focus.z / fine).round() * fine - fine * m as f32 * 0.5;
    sh.water_grid(&water, fx0, fz0, fine, m, &|x, z| sea_h(x, z, t, focus));
    if !e.night {
        let cc = mix(Color::new(1.0, 1.0, 1.0, 1.0), e.horizon, 0.3);
        for k in 0..6 {
            let a = k as f32 * 1.7 + t * 0.012;
            let p = vec3(focus.x + a.cos() * 70.0, 24.0 + (k % 3) as f32 * 4.0, focus.z + a.sin() * 70.0);
            for (dx, dy, dz, rr) in [(0.0, 0.0, 0.0, 6.0), (5.0, -1.0, 1.0, 4.5), (-5.0, -1.0, -1.0, 4.0), (2.0, 2.0, -1.0, 4.0)] {
                mb.blob(p + vec3(dx, dy, dz), rr, cc);
            }
        }
    }
}

// ------------------------------------------------------------------ boards

/// A board on the open sea: only the frame. The water runs straight through and the grid is
/// projected onto it by the water shader.
pub fn draw_board(mb: &mut Mb, cam: &Cam, side: Side, e: &Env) {
    let o = cam.origin(side);
    let focus = cam.target;
    // frame: rails with bolts, corner posts with lamps
    let fc = e.frame;
    let (x0, z0) = (o.x, o.y);
    let th = 0.38;
    let hh = 0.3;
    let cy = -0.02;
    let trim = mix(fc, WHITE, 0.2);
    mb.cuboid(vec3(x0 + 5.0, cy, z0 - th * 0.5), vec3(5.0 + th, hh, th * 0.5), fc);
    mb.cuboid(vec3(x0 + 5.0, cy, z0 + 10.0 + th * 0.5), vec3(5.0 + th, hh, th * 0.5), fc);
    mb.cuboid(vec3(x0 - th * 0.5, cy, z0 + 5.0), vec3(th * 0.5, hh, 5.0), fc);
    mb.cuboid(vec3(x0 + 10.0 + th * 0.5, cy, z0 + 5.0), vec3(th * 0.5, hh, 5.0), fc);
    // top cap strips and bolts
    for k in 0..20 {
        let s = k as f32 * 0.5 + 0.25;
        for (px, pz) in [(x0 + s, z0 - th * 0.5), (x0 + s, z0 + 10.0 + th * 0.5), (x0 - th * 0.5, z0 + s), (x0 + 10.0 + th * 0.5, z0 + s)] {
            mb.cyl(vec3(px, cy + hh, pz), vec3(px, cy + hh + 0.03, pz), 0.045, 0.04, 6, trim, 0.1);
        }
    }
    mb.cuboid(vec3(x0 + 5.0, cy + hh + 0.01, z0 - th * 0.12), vec3(5.0, 0.012, 0.03), trim);
    mb.cuboid(vec3(x0 + 5.0, cy + hh + 0.01, z0 + 10.0 + th * 0.12), vec3(5.0, 0.012, 0.03), trim);
    mb.cuboid(vec3(x0 - th * 0.12, cy + hh + 0.01, z0 + 5.0), vec3(0.03, 0.012, 5.0), trim);
    mb.cuboid(vec3(x0 + 10.0 + th * 0.12, cy + hh + 0.01, z0 + 5.0), vec3(0.03, 0.012, 5.0), trim);
    // coordinate ticks on the top rail
    for i in 0..board() {
        let s = (i as f32 + 0.5) * square();
        mb.cuboid(vec3(x0 + s, cy + hh + 0.012, z0 - th * 0.5), vec3(0.018, 0.012, 0.12), rgb(240, 240, 240));
        mb.cuboid(vec3(x0 - th * 0.5, cy + hh + 0.012, z0 + s), vec3(0.12, 0.012, 0.018), rgb(240, 240, 240));
    }
    for (px, pz) in [(x0 - th * 0.5, z0 - th * 0.5), (x0 + 10.0 + th * 0.5, z0 - th * 0.5), (x0 - th * 0.5, z0 + 10.0 + th * 0.5), (x0 + 10.0 + th * 0.5, z0 + 10.0 + th * 0.5)] {
        let p = vec3(px, -0.5, pz);
        mb.prism(p, 0.34, 0.31, 1.0, 16, mix(fc, WHITE, 0.1), 0.0);
        mb.prism(p + vec3(0.0, 1.0, 0.0), 0.4, 0.4, 0.06, 16, trim, 0.1);
        mb.prism(p + vec3(0.0, 1.06, 0.0), 0.2, 0.2, 0.18, 12, Color::new(1.0, 0.95, 0.6, 1.0), 0.35);
        mb.prism(p + vec3(0.0, 1.24, 0.0), 0.24, 0.0, 0.1, 12, trim, 0.0);
    }
}

// ------------------------------------------------------------------ ships

#[derive(Clone, Copy)]
struct Xf {
    base: Vec3,
    vertical: bool,
    /// Beam multiplier. Length is fixed by the squares a ship fills.
    girth: f32,
}

/// How much taller than true scale the ship models stand.
const TALL: f32 = 1.34;

impl Xf {
    /// u along the ship, v across, y up -> world
    fn p(&self, u: f32, y: f32, v: f32) -> Vec3 {
        let v = v * self.girth + 0.5; // centre the ship in its row/column of cells
        let y = y * TALL;
        if self.vertical {
            vec3(self.base.x + v, self.base.y + y, self.base.z + u)
        } else {
            vec3(self.base.x + u, self.base.y + y, self.base.z + v)
        }
    }
    fn du(&self) -> Vec3 {
        if self.vertical {
            Vec3::Z
        } else {
            Vec3::X
        }
    }
    fn dv(&self) -> Vec3 {
        if self.vertical {
            Vec3::X
        } else {
            Vec3::Z
        }
    }
}

fn hull_width(s: f32, hw: f32) -> f32 {
    let bow = ((s - 0.66) / 0.34).clamp(0.0, 1.0);
    let stern = (s / 0.16).clamp(0.0, 1.0);
    hw * (1.0 - bow.powf(2.2)) * (0.78 + 0.22 * (stern * (2.0 - stern)))
}

/// A fire order for the guns of the ship being drawn.
#[derive(Clone, Copy)]
pub struct Gun {
    /// World point being fired on.
    pub target: Vec3,
    /// 0 at rest, 1 trained on the target.
    pub swing: f32,
    pub recoil: f32,
    pub flash: f32,
}

thread_local! {
    static GUN: std::cell::Cell<Option<Gun>> = std::cell::Cell::new(None);
}

/// Sets the order picked up by the next ships drawn; `None` stands the guns down.
pub fn set_gun(g: Option<Gun>) {
    GUN.with(|c| c.set(g));
}

/// A box with its own axes: `a` along, `b` up, `c` across, each already scaled to half size.
fn oriented(mb: &mut Mb, o: Vec3, a: Vec3, b: Vec3, c: Vec3, col: Color) {
    let p = |x: f32, y: f32, z: f32| o + a * x + b * y + c * z;
    for (q, n) in [
        ([p(-1.0, 1.0, -1.0), p(1.0, 1.0, -1.0), p(1.0, 1.0, 1.0), p(-1.0, 1.0, 1.0)], b),
        ([p(1.0, -1.0, -1.0), p(1.0, -1.0, 1.0), p(1.0, 1.0, 1.0), p(1.0, 1.0, -1.0)], a),
        ([p(-1.0, -1.0, -1.0), p(-1.0, -1.0, 1.0), p(-1.0, 1.0, 1.0), p(-1.0, 1.0, -1.0)], -a),
        ([p(-1.0, -1.0, 1.0), p(1.0, -1.0, 1.0), p(1.0, 1.0, 1.0), p(-1.0, 1.0, 1.0)], c),
        ([p(-1.0, -1.0, -1.0), p(1.0, -1.0, -1.0), p(1.0, 1.0, -1.0), p(-1.0, 1.0, -1.0)], -c),
    ] {
        mb.quad_n(q, col, 0.0, n);
    }
}

/// Everything needed to emit one ship's geometry.
struct Sx<'a> {
    mb: &'a mut Mb,
    xf: Xf,
    a: f32,
    t: f32,
}

impl<'a> Sx<'a> {
    fn c(&self, c: Color) -> Color {
        Color::new(c.r, c.g, c.b, c.a * self.a)
    }
    fn p(&self, u: f32, y: f32, v: f32) -> Vec3 {
        self.xf.p(u, y, v)
    }
    /// Box centred at (u,y,v) with half sizes along the ship.
    fn block(&mut self, u: f32, y: f32, v: f32, hu: f32, hy: f32, hv: f32, col: Color) {
        let c = self.c(col);
        let ctr = self.p(u, y, v);
        let (hy, hv) = (hy * TALL, hv * self.xf.girth);
        let h = if self.xf.vertical { vec3(hv, hy, hu) } else { vec3(hu, hy, hv) };
        self.mb.cuboid(ctr, h, c);
    }
    /// Box with rows of dark windows on both sides and the front.
    fn block_win(&mut self, u: f32, y: f32, v: f32, hu: f32, hy: f32, hv: f32, col: Color) {
        self.block(u, y, v, hu, hy, hv, col);
        let win = self.c(rgb(20, 30, 44));
        let n = ((hu * 2.0) / 0.075) as i32;
        let wy0 = y + hy * 0.15;
        let wy1 = y + hy * 0.62;
        for side in [-1.0f32, 1.0] {
            let vf = v + side * (hv + 0.004);
            for k in 0..n {
                let u0 = u - hu + 0.03 + k as f32 * (hu * 2.0 - 0.06) / n as f32;
                let u1 = u0 + (hu * 2.0 - 0.06) / n as f32 * 0.6;
                let p = [self.p(u0, wy0, vf), self.p(u1, wy0, vf), self.p(u1, wy1, vf), self.p(u0, wy1, vf)];
                let hint = self.xf.dv() * side;
                self.mb.quad_n(p, win, 0.0, hint);
            }
        }
        let uf = u + hu + 0.004;
        let nv = ((hv * 2.0) / 0.075) as i32;
        for k in 0..nv {
            let v0 = v - hv + 0.03 + k as f32 * (hv * 2.0 - 0.06) / nv.max(1) as f32;
            let v1 = v0 + (hv * 2.0 - 0.06) / nv.max(1) as f32 * 0.6;
            let p = [self.p(uf, wy0, v0), self.p(uf, wy0, v1), self.p(uf, wy1, v1), self.p(uf, wy1, v0)];
            let hint = self.xf.du();
            self.mb.quad_n(p, win, 0.0, hint);
        }
    }
    fn cyl_up(&mut self, u: f32, y: f32, v: f32, r0: f32, r1: f32, h: f32, sides: usize, col: Color) {
        let c = self.c(col);
        let b = self.p(u, y, v);
        let g = self.xf.girth;
        self.mb.cyl(b, b + vec3(0.0, h * TALL, 0.0), r0 * g, r1 * g, sides, c, 0.0);
    }
    fn cyl_to(&mut self, a: (f32, f32, f32), b: (f32, f32, f32), r0: f32, r1: f32, sides: usize, col: Color) {
        let c = self.c(col);
        let (pa, pb) = (self.p(a.0, a.1, a.2), self.p(b.0, b.1, b.2));
        let g = self.xf.girth;
        self.mb.cyl(pa, pb, r0 * g, r1 * g, sides, c, 0.0);
    }
    fn flat(&mut self, pts: [(f32, f32, f32); 4], col: Color) {
        let c = self.c(col);
        let p = [self.p(pts[0].0, pts[0].1, pts[0].2), self.p(pts[1].0, pts[1].1, pts[1].2), self.p(pts[2].0, pts[2].1, pts[2].2), self.p(pts[3].0, pts[3].1, pts[3].2)];
        self.mb.quad_n(p, c, 0.0, Vec3::Y);
    }
    /// Where a mounting at `pivot` points: its rest bearing with a slow search, swung onto any
    /// fire order. Returns the barrel direction and the level heading.
    fn aim(&self, pivot: Vec3, rest: Vec3) -> (Vec3, Vec3) {
        let mut yaw = rest.z.atan2(rest.x) + (self.t * 0.35 + pivot.x * 1.7 + pivot.z).sin() * 0.14;
        let mut lift = 0.04f32;
        if let Some(g) = GUN.with(|c| c.get()) {
            let d = g.target - pivot;
            let turn = (d.z.atan2(d.x) - yaw + PI).rem_euclid(TAU) - PI;
            yaw += turn * g.swing;
            let want = d.y.atan2((d.x * d.x + d.z * d.z).sqrt()).clamp(0.22, 0.85);
            lift += (want - lift) * g.swing;
        }
        let heading = vec3(yaw.cos(), 0.0, yaw.sin());
        (heading * lift.cos() + Vec3::Y * lift.sin(), heading)
    }

    /// Barrels from `pivot`, with recoil and a muzzle blast when firing.
    #[allow(clippy::too_many_arguments)]
    fn barrels(&mut self, pivot: Vec3, bore: Vec3, heading: Vec3, n: usize, gap: f32, from: f32, len: f32, r: f32) {
        let side = heading.cross(Vec3::Y).normalize_or_zero();
        let gun = GUN.with(|c| c.get());
        let kick = gun.map_or(0.0, |g| g.recoil);
        let dark = self.c(rgb(46, 50, 58));
        let tip = self.c(rgb(24, 26, 30));
        for b in 0..n {
            let off = side * ((b as f32 - (n as f32 - 1.0) / 2.0) * gap);
            let a = pivot + off + heading * from - bore * (kick * 0.09);
            let z = a + bore * len;
            self.mb.cyl(a, z, r, r * 0.8, 8, dark, 0.0);
            self.mb.cyl(z, z + bore * 0.045, r * 1.3, r * 1.3, 8, tip, 0.0);
            if let Some(g) = gun {
                if g.flash > 0.0 {
                    let m = z + bore * 0.12;
                    self.mb.blob(m, 0.09 * g.flash, Color::new(1.0, 0.95, 0.7, 1.0));
                    for (x, y) in [(side, Vec3::Y), (side, bore)] {
                        self.mb.puff(m + bore * 0.1, x, y, 0.42 * g.flash, Color::new(1.0, 0.6, 0.15, 0.85 * g.flash));
                    }
                }
                if g.recoil > 0.04 {
                    let m = z + bore * (0.2 + (1.0 - g.recoil) * 0.55) + Vec3::Y * ((1.0 - g.recoil) * 0.25);
                    self.mb.puff(m, side, Vec3::Y, 0.14 + (1.0 - g.recoil) * 0.3, Color::new(0.72, 0.72, 0.74, 0.55 * g.recoil.sqrt()));
                }
            }
        }
    }

    /// Gun turret: rotating gunhouse and `n` barrels resting along `dir` (+1 bow, -1 stern).
    fn turret(&mut self, u: f32, y: f32, v: f32, r: f32, dir: f32, n: usize, blen: f32, col: Color) {
        let dark = rgb(48, 52, 58);
        self.cyl_up(u, y, v, r, r, 0.06, 16, mix(col, BLACK, 0.2));
        self.cyl_up(u, y + 0.06, v, r * 0.96, r * 0.8, 0.07, 16, col);
        let pivot = self.p(u, y + 0.13, v);
        let rest = self.xf.du() * dir;
        let (bore, heading) = self.aim(pivot, rest);
        let side = heading.cross(Vec3::Y).normalize_or_zero();
        let g = self.xf.girth;
        let house = self.c(mix(col, WHITE, 0.08));
        oriented(self.mb, pivot + heading * (r * 0.12), heading * (r * 0.78), Vec3::Y * 0.055, side * (r * 0.72 * g), house);
        let brow = self.c(mix(col, BLACK, 0.18));
        oriented(self.mb, pivot - heading * (r * 0.42) + Vec3::Y * 0.065, heading * (r * 0.28), Vec3::Y * 0.016, side * (r * 0.34 * g), brow);
        let hatch = self.c(dark);
        let h = pivot - heading * (r * 0.05) + Vec3::Y * 0.05;
        self.mb.cyl(h, h + Vec3::Y * 0.04, r * 0.2, r * 0.15, 10, hatch, 0.0);
        self.barrels(pivot, bore, heading, n, r * 0.55 * g, r * 0.75, blen, 0.025);
    }
    fn mast(&mut self, u: f32, y: f32, v: f32, h: f32, radar: bool) {
        let dark = rgb(60, 64, 70);
        let grey = rgb(150, 154, 162);
        self.cyl_up(u, y, v, 0.022, 0.012, h, 8, grey);
        self.block(u, y + h * 0.62, v, 0.005, 0.005, 0.12, grey);
        self.block(u, y + h * 0.8, v, 0.005, 0.005, 0.08, grey);
        self.cyl_up(u, y + h, v, 0.012, 0.0, 0.07, 6, dark);
        self.mb.blob(self.p(u, y + h + 0.075, v), 0.022, self.c(Color::new(1.0, 0.25, 0.2, 1.0)));
        if radar {
            let sp = self.t * 2.2;
            let c = self.p(u, y + h * 0.9, v);
            let d = self.xf.du() * sp.cos() + self.xf.dv() * sp.sin();
            let cc = self.c(dark);
            self.mb.cyl(c - d * 0.1, c + d * 0.1, 0.012, 0.012, 6, cc, 0.0);
            self.mb.cyl(c - d * 0.1 + Vec3::Y * 0.02, c + d * 0.1 + Vec3::Y * 0.02, 0.012, 0.012, 6, cc, 0.0);
        }
        // pennant
        let w = (self.t * 6.0 + u * 3.0).sin() * 0.02;
        let (a, b, c) = (self.p(u, y + h * 0.95, v), self.p(u - 0.14, y + h * 0.93 + w, v), self.p(u, y + h * 0.88, v));
        let cc = self.c(rgb(220, 60, 50));
        self.mb.tri_c([a, b, c], [cc; 3]);
    }
    fn funnel(&mut self, u: f32, y: f32, v: f32, r: f32, h: f32, col: Color, band: Color) {
        let dark = rgb(30, 30, 34);
        self.cyl_up(u, y, v, r, r * 0.82, h, 16, col);
        self.cyl_up(u, y + h * 0.7, v, r * 0.86, r * 0.84, h * 0.12, 16, band);
        self.cyl_up(u, y + h, v, r * 0.84, r * 0.84, 0.025, 16, dark);
        self.cyl_up(u, y + h, v, r * 0.7, r * 0.7, 0.002, 12, rgb(10, 10, 12));
        // heat shimmer / smoke wisp
        let k = ((self.t * 0.8 + u * 2.0).fract()).abs();
        let a = (1.0 - k) * 0.35;
        let c = self.p(u - 0.02 * k, y + h + 0.1 + k * 0.5, v);
        self.mb.blob(c, r * (0.6 + k * 1.1), Color::new(0.3, 0.3, 0.32, a * self.a));
    }
    fn aa(&mut self, u: f32, y: f32, v: f32, dir: f32) {
        let g = rgb(80, 86, 94);
        self.cyl_up(u, y, v, 0.04, 0.035, 0.05, 8, g);
        let pivot = self.p(u, y + 0.08, v);
        let rest = self.xf.du() * dir;
        let (bore, heading) = self.aim(pivot, rest);
        let side = heading.cross(Vec3::Y).normalize_or_zero();
        let body = self.c(g);
        oriented(self.mb, pivot, heading * 0.035, Vec3::Y * 0.03, side * 0.038, body);
        self.barrels(pivot, bore, heading, 2, 0.03, 0.02, 0.13, 0.009);
    }
    fn boat(&mut self, u: f32, y: f32, v: f32) {
        let c = self.c(rgb(230, 130, 40));
        let (a, b) = (self.p(u - 0.11, y + 0.02, v), self.p(u + 0.11, y + 0.02, v));
        self.mb.cyl(a, b, 0.035, 0.035, 8, c, 0.05);
        self.mb.cyl(self.p(u + 0.11, y + 0.02, v), self.p(u + 0.15, y + 0.02, v), 0.035, 0.0, 8, c, 0.05);
    }
    /// Small floatplane / fighter on deck.
    fn plane(&mut self, u: f32, y: f32, v: f32, dir: f32) {
        let body = rgb(110, 124, 100);
        let c = self.c(body);
        let (a, b) = (self.p(u - dir * 0.16, y + 0.03, v), self.p(u + dir * 0.16, y + 0.03, v));
        self.mb.cyl(a, b, 0.028, 0.02, 8, c, 0.0);
        self.mb.cyl(b, self.p(u + dir * 0.22, y + 0.03, v), 0.02, 0.0, 8, self.c(rgb(60, 60, 64)), 0.0);
        self.block(u, y + 0.03, v, 0.035, 0.004, 0.17, mix(body, WHITE, 0.1));
        self.block(u - dir * 0.15, y + 0.04, v, 0.02, 0.003, 0.07, body);
        self.block(u - dir * 0.15, y + 0.07, v, 0.02, 0.035, 0.003, body);
        self.mb.blob(self.p(u + dir * 0.02, y + 0.055, v), 0.026, self.c(rgb(120, 190, 230)));
    }
}

/// The high-detail fittings.
impl<'a> Sx<'a> {
    /// A thin bar between two ship-space points (a camera-independent crossed ribbon).
    fn wire(&mut self, a: (f32, f32, f32), b: (f32, f32, f32), r: f32, col: Color) {
        let c = self.c(col);
        let (pa, pb) = (self.p(a.0, a.1, a.2), self.p(b.0, b.1, b.2));
        let d = (pb - pa).normalize_or_zero();
        let (s, u) = basis(d);
        self.mb.quad_c([pa - s * r, pa + s * r, pb + s * r, pb - s * r], [c; 4]);
        self.mb.quad_c([pa - u * r, pa + u * r, pb + u * r, pb - u * r], [c; 4]);
    }
    fn sailor(&mut self, u: f32, y: f32, v: f32, shirt: Color) {
        self.block(u, y + 0.022, v, 0.009, 0.022, 0.011, rgb(30, 40, 66));
        self.block(u, y + 0.062, v, 0.011, 0.02, 0.015, shirt);
        self.block(u, y + 0.094, v, 0.01, 0.01, 0.01, rgb(224, 176, 140));
        self.block(u, y + 0.108, v, 0.012, 0.005, 0.012, rgb(240, 242, 246));
    }
    fn ring_buoy(&mut self, u: f32, y: f32, v: f32) {
        for k in 0..8 {
            let a0 = k as f32 / 8.0 * TAU;
            let a1 = (k + 1) as f32 / 8.0 * TAU;
            let col = if k % 2 == 0 { rgb(230, 70, 40) } else { rgb(245, 245, 240) };
            self.wire((u + a0.cos() * 0.032, y + a0.sin() * 0.032, v), (u + a1.cos() * 0.032, y + a1.sin() * 0.032, v), 0.009, col);
        }
    }
    fn dish(&mut self, u: f32, y: f32, v: f32, r: f32, speed: f32, col: Color) {
        self.cyl_up(u, y, v, 0.014, 0.01, 0.07, 6, col);
        let a = self.t * speed + u;
        let c = self.p(u, y + 0.07 + r * 0.7, v);
        let face = (self.xf.du() * a.cos() + self.xf.dv() * a.sin() + Vec3::Y * 0.25).normalize();
        let cc = self.c(col);
        self.mb.lathe(c, face, &[(0.0, r * 0.35), (r * 0.18, r * 0.8), (r * 0.32, r)], 12, &|_, _| cc, 0.06);
        let feed = self.c(rgb(40, 40, 46));
        self.mb.cyl(c + face * (r * 0.3), c + face * (r * 0.85), 0.006, 0.006, 4, feed, 0.0);
    }

    #[allow(clippy::too_many_arguments)]
    fn fittings(&mut self, kind: ShipKind, len: f32, u0: f32, span: f32, hw: f32, deck_y: f32, hull: Color, deck: Color, grey: Color, dark: Color, accent: Color, seed: f32) {
        let carrier = kind == ShipKind::Carrier;
        let light = mix(grey, WHITE, 0.28);
        let seam = mix(hull, BLACK, 0.32);
        let edge = |f: f32| {
            let bow = ((f - 0.55) / 0.45).clamp(0.0, 1.0);
            hull_width(f, hw) * (1.0 + bow * 0.14) * 0.97
        };
        let sheer = |f: f32| 0.05 * ((f - 0.42) * 2.0).powi(2);
        // hull plating seams, boot stripe, fenders and a second row of scuttles
        let plates = (len * 5.0) as i32;
        for i in 1..plates {
            let f = i as f32 / plates as f32;
            let u = u0 + f * span;
            for sg in [-1.0f32, 1.0] {
                self.wire((u, -0.02, sg * (edge(f) * 0.86 + 0.006)), (u, deck_y + sheer(f) - 0.01, sg * (edge(f) + 0.007)), 0.0028, seam);
                if i % 5 == 2 && !carrier {
                    self.block(u, deck_y * 0.55, sg * (edge(f) + 0.012), 0.045, 0.03, 0.012, dark);
                }
            }
        }
        for i in 0..24 {
            let (f0, f1) = (i as f32 / 24.0, (i + 1) as f32 / 24.0);
            for sg in [-1.0f32, 1.0] {
                self.wire((u0 + f0 * span, 0.045, sg * (edge(f0) * 0.9 + 0.01)), (u0 + f1 * span, 0.045, sg * (edge(f1) * 0.9 + 0.01)), 0.011, rgb(24, 24, 28));
                if f0 > 0.12 && f0 < 0.84 {
                    let u = u0 + (f0 + 0.02) * span;
                    self.block(u, deck_y * 0.36, sg * (edge(f0 + 0.02) * 0.95 + 0.006), 0.009, 0.009, 0.004, rgb(150, 210, 230));
                }
            }
        }
        // stockless anchors, chain, capstan and bollards on the foredeck
        let bu = u0 + span * 0.88;
        for sg in [-1.0f32, 1.0] {
            let v = sg * (edge(0.9) + 0.016);
            self.wire((bu + 0.02, deck_y * 0.86, v), (bu + 0.02, deck_y * 0.4, v), 0.011, dark);
            self.wire((bu - 0.035, deck_y * 0.5, v), (bu + 0.02, deck_y * 0.4, v), 0.01, dark);
            self.wire((bu + 0.075, deck_y * 0.5, v), (bu + 0.02, deck_y * 0.4, v), 0.01, dark);
            if !carrier {
                for k in 0..9 {
                    let uu = bu - 0.07 + k as f32 * 0.022;
                    self.block(uu, deck_y + 0.014 + sheer(0.9), sg * (0.05 + (8 - k) as f32 * 0.003), 0.008, 0.004, 0.006, dark);
                }
                for f in [0.1f32, 0.36, 0.72, 0.93] {
                    for d in [0.0f32, 0.035] {
                        self.cyl_up(u0 + f * span + d, deck_y + sheer(f), sg * edge(f) * 0.8, 0.011, 0.013, 0.038, 6, dark);
                    }
                }
            }
        }
        if !carrier {
            self.cyl_up(bu - 0.1, deck_y + sheer(0.85), 0.0, 0.04, 0.032, 0.05, 10, dark);
            // laid planking
            for k in -3..=3 {
                let v = k as f32 * 0.062;
                self.wire((u0 + span * 0.08, deck_y + 0.007, v * 0.9), (u0 + span * 0.72, deck_y + 0.007, v), 0.0022, mix(deck, BLACK, 0.34));
            }
            // breakwater ahead of the forward guns
            for sg in [-1.0f32, 1.0] {
                self.wire((u0 + span * 0.9, deck_y + 0.045, 0.0), (u0 + span * 0.85, deck_y + 0.045, sg * 0.17), 0.012, light);
            }
        }
        // hatches with hand wheels, mushroom vents, ready-use lockers and liferaft drums
        let n = (len * 4.0) as i32;
        for k in 0..n {
            let f = 0.14 + 0.7 * (k as f32 + 0.5) / n as f32;
            let u = u0 + f * span;
            let sg = if k % 2 == 0 { 1.0 } else { -1.0 };
            let y = if carrier { deck_y + 0.27 } else { deck_y };
            let v = sg * if carrier { 0.47 } else { edge(f) * 0.72 };
            match k % 4 {
                0 => {
                    self.block(u, y + 0.014, v, 0.036, 0.012, 0.028, mix(grey, BLACK, 0.2));
                    self.cyl_up(u, y + 0.026, v, 0.013, 0.013, 0.008, 8, light);
                }
                1 => {
                    self.cyl_up(u, y, v, 0.012, 0.012, 0.05, 6, grey);
                    self.cyl_up(u, y + 0.05, v, 0.028, 0.012, 0.018, 8, light);
                }
                2 => {
                    self.cyl_to((u - 0.05, y + 0.045, v), (u + 0.05, y + 0.045, v), 0.027, 0.027, 8, rgb(222, 224, 228));
                    self.wire((u, y, v), (u, y + 0.075, v), 0.006, dark);
                }
                _ => {
                    self.block(u, y + 0.028, v, 0.05, 0.028, 0.022, grey);
                    self.block(u, y + 0.058, v, 0.054, 0.004, 0.026, light);
                }
            }
        }
        // guard rails: two wires on closely spaced stanchions
        let posts = (len * 12.0) as i32;
        for i in 0..posts {
            let (f0, f1) = (0.03 + 0.93 * i as f32 / posts as f32, 0.03 + 0.93 * (i + 1) as f32 / posts as f32);
            for sg in [-1.0f32, 1.0] {
                let (y0, y1) = if carrier { (deck_y + 0.27, deck_y + 0.27) } else { (deck_y + sheer(f0) + 0.07, deck_y + sheer(f1) + 0.07) };
                let (v0, v1) = if carrier { (sg * 0.52, sg * 0.52) } else { (sg * edge(f0), sg * edge(f1)) };
                self.wire((u0 + f0 * span, y0, v0), (u0 + f0 * span, y0 + 0.085, v0), 0.0035, light);
                for h in [0.048f32, 0.085] {
                    self.wire((u0 + f0 * span, y0 + h, v0), (u0 + f1 * span, y1 + h, v1), 0.0028, light);
                }
            }
        }
        // bridge: rangefinder, wings, searchlights, buoys, a second radar and rigging with signal flags
        let (bu, by, mh) = match kind {
            ShipKind::Carrier => (len * 0.62, deck_y + 0.71, 0.42),
            ShipKind::Battleship | ShipKind::Dreadnought => (len * 0.43, deck_y + 0.54, 0.5),
            ShipKind::Cruiser => (len * 0.5, deck_y + 0.35, 0.4),
            _ => (len * 0.5, deck_y + 0.2, 0.34),
        };
        let bv = if carrier { 0.44 } else { 0.0 };
        let wing = if carrier { 0.12 } else { 0.19 };
        self.cyl_up(bu + 0.09, by, bv, 0.026, 0.022, 0.05, 8, grey);
        self.cyl_to((bu + 0.09, by + 0.065, bv - 0.1), (bu + 0.09, by + 0.065, bv + 0.1), 0.017, 0.017, 8, light);
        for sg in [-1.0f32, 1.0] {
            self.cyl_to((bu + 0.09, by + 0.065, bv + sg * 0.1), (bu + 0.09, by + 0.065, bv + sg * 0.118), 0.027, 0.027, 8, dark);
            self.block(bu - 0.02, by - 0.07, bv + sg * wing, 0.07, 0.006, 0.05, grey);
            self.cyl_to((bu - 0.05, by - 0.035, bv + sg * (wing + 0.02)), (bu - 0.005, by - 0.035, bv + sg * (wing + 0.02)), 0.027, 0.032, 10, dark);
            self.block(bu - 0.002, by - 0.035, bv + sg * (wing + 0.02), 0.003, 0.022, 0.022, rgb(255, 244, 196));
            self.ring_buoy(bu - 0.1, by - 0.12, bv + sg * wing);
            // whip aerials
            self.wire((bu - 0.12, by, bv + sg * 0.08), (bu - 0.2, by + 0.34, bv + sg * 0.14), 0.0032, light);
        }
        self.dish(bu - 0.09, by, bv, 0.062, 1.7, light);
        let top = (bu - if carrier { 0.05 } else { 0.0 }, by + mh * 0.92, bv);
        let fore = (u0 + span * 0.965, deck_y + 0.12, 0.0);
        let aft = (u0 + 0.04, deck_y + if carrier { 0.3 } else { 0.13 }, bv * 0.5);
        self.wire(top, fore, 0.0022, rgb(40, 44, 52));
        self.wire(top, aft, 0.0022, rgb(40, 44, 52));
        for k in 1..7 {
            let f = k as f32 / 8.0;
            let p = (top.0 + (fore.0 - top.0) * f, top.1 + (fore.1 - top.1) * f, top.2 + (fore.2 - top.2) * f);
            let col = [rgb(230, 50, 40), rgb(250, 200, 40), rgb(40, 110, 220), rgb(245, 245, 245)][(k + seed as i32).rem_euclid(4) as usize];
            let wave = (self.t * 7.0 + k as f32).sin() * 0.012;
            self.flat_up([(p.0, p.1, p.2), (p.0, p.1 - 0.045, p.2), (p.0 - 0.035, p.1 - 0.04, p.2 + wave), (p.0 - 0.035, p.1 + 0.002, p.2 + wave)], col);
        }
        // ensign at the stern
        let su = u0 + 0.05;
        let sy = deck_y + if carrier { 0.27 } else { sheer(0.02) };
        self.wire((su, sy, 0.0), (su - 0.03, sy + 0.24, 0.0), 0.006, light);
        let w = (self.t * 5.0 + seed).sin() * 0.025;
        for (i, col) in [rgb(210, 40, 36), rgb(244, 244, 246), rgb(28, 60, 140)].iter().enumerate() {
            let h = sy + 0.23 - i as f32 * 0.025;
            self.flat_up([(su - 0.028, h, 0.0), (su - 0.028, h - 0.025, 0.0), (su - 0.15, h - 0.03, w), (su - 0.15, h - 0.005, w)], *col);
        }
        // hull number on both bows
        for sg in [-1.0f32, 1.0] {
            for k in 0..2 {
                let f = 0.77 + k as f32 * 0.028;
                let u = u0 + f * span;
                let v = sg * (edge(f) + 0.009);
                let (y0, y1) = (deck_y * 0.46, deck_y * 0.82);
                let white = rgb(240, 242, 246);
                self.wire((u, y0, v), (u, y1, v), 0.0055, white);
                self.wire((u + 0.034, y0, v), (u + 0.034, y1, v), 0.0055, white);
                self.wire((u, y1, v), (u + 0.034, y1, v), 0.0055, white);
                self.wire((u, if k == 0 { y0 } else { (y0 + y1) * 0.5 }, v), (u + 0.034, if k == 0 { y0 } else { (y0 + y1) * 0.5 }, v), 0.0055, white);
            }
        }
        // crew going about their business
        for k in 0..(len * 1.8) as i32 {
            let kf = k as f32 + seed;
            let f = 0.12 + 0.76 * (kf * 0.618).fract();
            let u = u0 + f * span + (self.t * 0.35 + kf * 2.0).sin() * 0.04;
            let (y, v) = if carrier { (deck_y + 0.268, -0.12 + (kf * 1.7).sin() * 0.2) } else { (deck_y + sheer(f), (if k % 2 == 0 { 1.0 } else { -1.0 }) * edge(f) * 0.5) };
            self.sailor(u, y, v, [rgb(240, 242, 248), accent, rgb(236, 190, 40)][(k % 3) as usize]);
        }
        match kind {
            ShipKind::Carrier => {
                let y = deck_y + 0.27;
                for k in 0..4 {
                    self.plane(len * (0.5 + k as f32 * 0.075), y + 0.002, -0.28 + (k % 2) as f32 * 0.06, -1.0);
                }
                // catapult tracks with shuttles, deck-edge lamps and a hovering plane guard
                for v in [-0.14f32, 0.14] {
                    self.wire((len * 0.58, y + 0.003, v), (len - 0.2, y + 0.003, v * 0.7), 0.006, rgb(20, 22, 26));
                    self.block(len * 0.82, y + 0.014, v * 0.83, 0.025, 0.012, 0.016, rgb(250, 200, 40));
                }
                for i in 0..(len * 6.0) as i32 {
                    let u = 0.22 + i as f32 / 6.0;
                    for sg in [-1.0f32, 1.0] {
                        let on = ((self.t * 3.0) as i32 + i) % 6 == 0;
                        self.block(u, y + 0.01, sg * 0.525, 0.012, 0.008, 0.008, if on { rgb(255, 250, 170) } else { rgb(70, 130, 90) });
                    }
                }
                let hu = len * 0.86;
                let hy = y + 0.02;
                self.cyl_to((hu - 0.07, hy + 0.05, 0.3), (hu + 0.06, hy + 0.05, 0.3), 0.036, 0.03, 8, rgb(76, 92, 74));
                self.cyl_to((hu - 0.07, hy + 0.055, 0.3), (hu - 0.22, hy + 0.07, 0.3), 0.012, 0.006, 6, rgb(76, 92, 74));
                self.block(hu + 0.05, hy + 0.062, 0.3, 0.018, 0.016, 0.026, rgb(130, 200, 235));
                self.cyl_up(hu, hy + 0.08, 0.3, 0.006, 0.006, 0.035, 5, dark);
                for k in 0..4 {
                    let a = self.t * 9.0 + k as f32 / 4.0 * TAU;
                    self.wire((hu, hy + 0.116, 0.3), (hu + a.cos() * 0.17, hy + 0.116, 0.3 + a.sin() * 0.17), 0.006, dark);
                }
                for k in 0..3 {
                    let u = len * 0.5 + k as f32 * 0.09;
                    self.block(u, y + 0.025, 0.37, 0.032, 0.018, 0.02, rgb(240, 190, 40));
                    for sg in [-1.0f32, 1.0] {
                        self.block(u + sg * 0.024, y + 0.01, 0.37, 0.01, 0.01, 0.025, dark);
                    }
                }
            }
            ShipKind::Battleship | ShipKind::Dreadnought | ShipKind::Cruiser => {
                // secondary mounts along the beam and boat davits
                for k in 0..4 {
                    let u = len * 0.34 + k as f32 * len * 0.075;
                    for sg in [-1.0f32, 1.0] {
                        self.cyl_up(u, deck_y, sg * 0.21, 0.036, 0.03, 0.04, 10, light);
                        self.wire((u, deck_y + 0.03, sg * 0.22), (u + 0.015, deck_y + 0.045, sg * 0.34), 0.0065, dark);
                    }
                }
                for sg in [-1.0f32, 1.0] {
                    for du in [-0.1f32, 0.1] {
                        let u = len * 0.5 + du;
                        self.wire((u, deck_y, sg * 0.2), (u, deck_y + 0.13, sg * 0.22), 0.007, light);
                        self.wire((u, deck_y + 0.13, sg * 0.22), (u, deck_y + 0.11, sg * 0.28), 0.007, light);
                    }
                }
            }
            _ => {
                // depth-charge rails over the stern and throwers
                for sg in [-1.0f32, 1.0] {
                    self.wire((u0 + 0.02, deck_y + 0.02, sg * 0.11), (u0 + 0.24, deck_y + 0.02, sg * 0.11), 0.005, dark);
                    for k in 0..5 {
                        let u = u0 + 0.04 + k as f32 * 0.044;
                        self.cyl_to((u, deck_y + 0.044, sg * 0.085), (u, deck_y + 0.044, sg * 0.135), 0.019, 0.019, 8, rgb(84, 90, 70));
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn sub_fittings(&mut self, len: f32, u0: f32, span: f32, grey: Color, dark: Color, accent: Color, seed: f32) {
        let light = mix(grey, WHITE, 0.28);
        // flood ports and weld seams along the saddle tanks
        for i in 0..(len * 9.0) as i32 {
            let u = u0 + 0.22 + i as f32 * 0.09;
            if u > u0 + span - 0.22 {
                break;
            }
            for sg in [-1.0f32, 1.0] {
                self.block(u, 0.15, sg * 0.245, 0.022, 0.008, 0.012, rgb(8, 10, 16));
                if i % 3 == 0 {
                    self.wire((u, 0.07, sg * 0.28), (u, 0.31, sg * 0.07), 0.003, rgb(16, 20, 28));
                }
            }
        }
        // guard wires fore and aft of the sail, cleats, hatches and a jumping wire
        for i in 0..(len * 8.0) as i32 {
            let u = u0 + 0.2 + i as f32 * 0.12;
            if u > u0 + span - 0.25 || (u - len * 0.5).abs() < 0.26 {
                continue;
            }
            for sg in [-1.0f32, 1.0] {
                self.wire((u, 0.32, sg * 0.075), (u, 0.42, sg * 0.075), 0.0035, light);
                self.wire((u, 0.42, sg * 0.075), (u + 0.12, 0.42, sg * 0.075), 0.0026, light);
            }
        }
        for u in [len * 0.27, len * 0.66, len * 0.84] {
            self.cyl_up(u, 0.325, 0.0, 0.044, 0.04, 0.022, 12, grey);
            self.cyl_up(u, 0.347, 0.0, 0.018, 0.018, 0.008, 8, light);
        }
        self.wire((u0 + 0.05, 0.3, 0.0), (len * 0.43, 0.9, 0.0), 0.0024, light);
        self.wire((len * 0.43, 0.9, 0.0), (u0 + span - 0.04, 0.22, 0.0), 0.0024, light);
        // open bridge on the sail: rail, lookouts, running lights and a spinning radar
        for sg in [-1.0f32, 1.0] {
            self.wire((len * 0.5 - 0.13, 0.66, sg * 0.058), (len * 0.5 + 0.13, 0.66, sg * 0.058), 0.0032, light);
            for k in 0..5 {
                let u = len * 0.5 - 0.13 + k as f32 * 0.065;
                self.wire((u, 0.59, sg * 0.058), (u, 0.66, sg * 0.058), 0.003, light);
            }
            self.block(len * 0.5 + 0.12, 0.52, sg * 0.082, 0.016, 0.016, 0.006, if sg > 0.0 { rgb(60, 230, 110) } else { rgb(240, 60, 50) });
        }
        self.sailor(len * 0.5 - 0.07, 0.59, 0.0, accent);
        self.sailor(len * 0.5 + 0.09, 0.59, 0.015, rgb(240, 242, 248));
        self.dish(len * 0.5 + 0.0, 0.59, -0.02, 0.042, 2.4, light);
        let w = (self.t * 5.0 + seed).sin() * 0.02;
        self.flat_up([(len * 0.43, 0.9, 0.0), (len * 0.43, 0.82, 0.0), (len * 0.43 - 0.12, 0.83, w), (len * 0.43 - 0.12, 0.89, w)], rgb(210, 40, 36));
        // bow sonar dome and anchor
        self.cyl_to((u0 + span - 0.2, 0.31, 0.0), (u0 + span - 0.08, 0.27, 0.0), 0.04, 0.012, 10, dark);
        for sg in [-1.0f32, 1.0] {
            self.wire((u0 + span - 0.26, 0.19, sg * 0.18), (u0 + span - 0.19, 0.09, sg * 0.19), 0.01, light);
        }
    }

    /// A quad that stands upright (flags), visible from both sides.
    fn flat_up(&mut self, pts: [(f32, f32, f32); 4], col: Color) {
        let c = self.c(col);
        let p = pts.map(|q| self.p(q.0, q.1, q.2));
        self.mb.quad_c(p, [c; 4]);
    }
}

fn look(kind: ShipKind) -> (Color, Color, Color) {
    // (hull, deck, accent)
    match kind {
        ShipKind::Carrier => (rgb(98, 108, 120), rgb(110, 98, 80), rgb(230, 200, 60)),
        ShipKind::Battleship => (rgb(110, 122, 136), rgb(150, 128, 98), rgb(190, 60, 50)),
        ShipKind::Cruiser => (rgb(120, 132, 146), rgb(160, 140, 110), rgb(70, 120, 190)),
        ShipKind::Submarine => (rgb(38, 46, 58), rgb(50, 60, 74), rgb(220, 170, 60)),
        ShipKind::Destroyer => (rgb(136, 148, 162), rgb(170, 150, 118), rgb(60, 160, 100)),
        ShipKind::Dreadnought => (rgb(88, 94, 108), rgb(138, 112, 84), rgb(210, 160, 50)),
        ShipKind::Patrol => (rgb(148, 158, 170), rgb(150, 140, 120), rgb(230, 120, 40)),
        ShipKind::Tug => (rgb(176, 72, 38), rgb(150, 118, 84), rgb(244, 196, 44)),
    }
}

/// A detailed 3D ship sitting on `origin` (the cell corner of its first segment).
pub fn draw_ship(mb: &mut Mb, bo: Vec3, origin: Coord, kind: ShipKind, orient: Orient, damage: u8, sunk: bool, t: f32, seed: f32, fade: f32, plastic: bool) {
    let len = kind.len() as f32;
    let vertical = orient == Orient::V;
    let sink = if sunk && !plastic { 0.4 } else { 0.0 };
    let bob = if sunk || plastic { 0.0 } else { (t * 1.3 + seed).sin() * 0.03 };
    let lift = if plastic { 0.14 } else { 0.1 };
    let base = vec3(bo.x + origin.x as f32, bo.y + bob - sink + lift, bo.z + origin.y as f32);
    // the carrier is already nearly a square wide, so it gains less beam than the rest
    let girth = if kind == ShipKind::Carrier { 1.1 } else { 1.28 };
    let xf = Xf { base, vertical, girth };
    let (mut hull, mut deck, mut accent) = look(kind);
    if plastic {
        // moulded grey plastic, like the real game's ships
        let g = rgb(184, 188, 196);
        hull = g;
        deck = mix(g, BLACK, 0.1);
        accent = mix(g, BLACK, 0.22);
    }
    let skin = crate::scheme::ship_paint();
    if let Some(k) = skin {
        hull = k.hull;
        deck = k.deck;
        accent = k.accent;
    }
    if sunk {
        hull = mix(hull, rgb(20, 18, 18), 0.65);
        deck = mix(deck, rgb(16, 14, 14), 0.7);
        accent = mix(accent, BLACK, 0.6);
    }
    let mut s = Sx { mb, xf, a: fade, t };
    let keel_c = if plastic { mix(hull, BLACK, 0.15) } else { mix(hull, rgb(115, 28, 24), 0.8) };
    let grey = match skin {
        Some(k) if sunk => mix(k.works, rgb(18, 16, 16), 0.65),
        Some(k) => k.works,
        None if plastic => mix(hull, BLACK, 0.08),
        None => rgb(160, 166, 176),
    };
    // camouflage laid over a hull colour: `along` runs bow to stern, `up` from keel to rail
    let camo = move |base: Color, along: f32, up: f32, side: f32| -> Color {
        let Some(k) = skin else { return base };
        let pick = match k.pattern {
            1 => {
                let q = (along * 1.55 + up * 0.85 * side + seed * 0.31).rem_euclid(1.0);
                if q < 0.3 { Some(k.patch) } else if q < 0.45 { Some(k.blot) } else { None }
            }
            2 => {
                let q = vnoise(along * 2.7 + seed + side * 7.0, up * 2.1 + seed * 0.7);
                if q > 0.62 { Some(k.patch) } else if q < 0.34 { Some(k.blot) } else { None }
            }
            3 => {
                if (up * 3.9) as i32 % 2 == 0 { Some(k.patch) } else if (along * 3.0 + up).rem_euclid(1.0) < 0.08 { Some(k.blot) } else { None }
            }
            _ => None,
        };
        match pick {
            Some(c) if sunk => mix(c, rgb(18, 16, 16), 0.65),
            Some(c) => c,
            None => base,
        }
    };
    let dark = rgb(52, 56, 62);
    let white = rgb(232, 235, 240);

    let (hw, deck_y, keel_y) = match kind {
        ShipKind::Submarine => (0.3, 0.26, -0.1),
        ShipKind::Carrier => (0.42, 0.3, -0.12),
        _ => (0.36, 0.3, -0.12),
    };
    let u0 = 0.1f32;
    let span = len - 0.2;

    if kind == ShipKind::Submarine {
        // lathe hull with tapered bow and stern
        let n = 28;
        let mut prof = vec![];
        for i in 0..=n {
            let f = i as f32 / n as f32;
            let r = 0.27 * (1.0 - ((f - 0.5).abs() * 2.0).powf(2.6)).max(0.0).powf(0.45);
            prof.push((f * span, r.max(0.0) * 1.28));
        }
        let hullc = s.c(hull);
        let belly = s.c(keel_c);
        let o = s.p(u0, 0.07, 0.0);
        let d = s.xf.du();
        let fade_a = s.a;
        s.mb.lathe(o, d, &prof, 32, &|k, side| {
            if side > 17 && side < 31 {
                belly
            } else if skin.is_some() {
                let c = camo(hull, k as f32 / n as f32 * len, (side as f32 / 32.0 * TAU).sin() * 0.5 + 0.5, 1.0);
                Color::new(c.r, c.g, c.b, c.a * fade_a)
            } else {
                hullc
            }
        }, 0.0);
        // top casing deck strip and ribs
        for k in 0..(len * 8.0) as i32 {
            let u = u0 + 0.12 + k as f32 * 0.1;
            let dc = if k % 2 == 0 { deck } else { mix(deck, BLACK, 0.2) };
            s.block(u, 0.325, 0.0, 0.05, 0.004, 0.045, dc);
        }
        // conning tower (fairwater) with windows
        s.block_win(len * 0.5, 0.45, 0.0, 0.2, 0.12, 0.075, mix(hull, WHITE, 0.1));
        s.block(len * 0.5, 0.58, 0.0, 0.14, 0.012, 0.06, dark);
        // periscopes, snorkel, antenna
        s.cyl_up(len * 0.53, 0.57, 0.02, 0.014, 0.012, 0.3, 8, grey);
        s.cyl_up(len * 0.47, 0.57, -0.02, 0.012, 0.01, 0.24, 8, grey);
        s.block(len * 0.53, 0.88, 0.02, 0.03, 0.012, 0.012, dark);
        s.cyl_up(len * 0.43, 0.57, 0.0, 0.01, 0.01, 0.34, 6, dark);
        // deck gun
        s.turret(len * 0.74, 0.34, 0.0, 0.075, 1.0, 1, 0.19, grey);
        // hydroplanes, rudder, propeller guard
        for sg in [-1.0f32, 1.0] {
            s.block(len * 0.7, 0.07, sg * 0.3, 0.07, 0.006, 0.07, hull);
            s.block(u0 + 0.12, 0.07, sg * 0.18, 0.06, 0.006, 0.08, hull);
        }
        s.block(u0 + 0.06, 0.2, 0.0, 0.06, 0.12, 0.006, hull);
        s.block(u0 + 0.06, 0.07, 0.0, 0.05, 0.006, 0.12, hull);
        s.cyl_to((u0 - 0.02, 0.07, 0.0), (u0 - 0.05, 0.07, 0.0), 0.06, 0.06, 12, rgb(180, 150, 70));
        // bow torpedo doors
        for k in 0..4 {
            let a = k as f32 / 4.0 * TAU + 0.4;
            s.cyl_to((u0 + span - 0.08, 0.07 + a.sin() * 0.06, a.cos() * 0.06), (u0 + span - 0.06, 0.07 + a.sin() * 0.06, a.cos() * 0.06), 0.02, 0.02, 8, dark);
        }
        s.block(len * 0.5, 0.45, 0.0, 0.2, 0.002, 0.003, accent);
    } else {
        // ---- hull: many sections, four vertical bands per side, flared bow
        let sections = ((len * 12.0) as usize).max(22);
        let bands = 4usize;
        let sheer = |f: f32| 0.05 * ((f - 0.42) * 2.0).powi(2);
        let wf = |tt: f32, f: f32| {
            let bow = ((f - 0.55) / 0.45).clamp(0.0, 1.0);
            (0.45 + 0.55 * (1.0 - (1.0 - tt).powi(2))) + bow * 0.14 * tt
        };
        let band_col = [keel_c, mix(hull, rgb(40, 50, 60), 0.2), hull, mix(hull, WHITE, 0.06)];
        for i in 0..sections {
            let f0 = i as f32 / sections as f32;
            let f1 = (i + 1) as f32 / sections as f32;
            let (ua, ub) = (u0 + f0 * span, u0 + f1 * span);
            let (da, db) = (deck_y + sheer(f0), deck_y + sheer(f1));
            for side in [-1.0f32, 1.0] {
                for b in 0..bands {
                    let (t0, t1) = (b as f32 / bands as f32, (b + 1) as f32 / bands as f32);
                    let ya0 = keel_y + (da - keel_y) * t0;
                    let ya1 = keel_y + (da - keel_y) * t1;
                    let yb0 = keel_y + (db - keel_y) * t0;
                    let yb1 = keel_y + (db - keel_y) * t1;
                    let w = |f: f32, tt: f32| side * hull_width(f, hw) * wf(tt, f);
                    let pts = [s.p(ua, ya0, w(f0, t0)), s.p(ub, yb0, w(f1, t0)), s.p(ub, yb1, w(f1, t1)), s.p(ua, ya1, w(f0, t1))];
                    let cc = s.c(if b == 0 { band_col[b] } else { camo(band_col[b], (f0 + f1) * 0.5 * len, (t0 + t1) * 0.5, side) });
                    let hint = s.xf.dv() * side + Vec3::Y * 0.3;
                    s.mb.quad_n(pts, cc, if side > 0.0 { 0.04 } else { 0.0 }, hint);
                }
                // waterline foam
                let wl = |f: f32, dy: f32| s.p(u0 + f * span, 0.012 + dy, side * (hull_width(f, hw) * wf(0.3, f) + 0.02));
                let wo = |f: f32| s.p(u0 + f * span, 0.012, side * (hull_width(f, hw) * wf(0.3, f) + 0.09));
                let foam_a = 0.35 * s.a * (0.6 + 0.4 * (t * 3.0 + i as f32 * 0.7).sin());
                let fc = Color::new(1.0, 1.0, 1.0, foam_a);
                let fe = Color::new(1.0, 1.0, 1.0, 0.0);
                if !plastic {
                    s.mb.quad_c([wl(f0, 0.0), wl(f1, 0.0), wo(f1), wo(f0)], [fc, fc, fe, fe]);
                }
                // bulwark, rail line, stanchions
                let rw = |f: f32| side * hull_width(f, hw) * wf(1.0, f) * 0.96;
                let (ra, rb) = (rw(f0), rw(f1));
                let bw = [s.p(ua, da, ra), s.p(ub, db, rb), s.p(ub, db + 0.07, rb), s.p(ua, da + 0.07, ra)];
                let hint = s.xf.dv() * side;
                let bc = s.c(mix(hull, WHITE, 0.1));
                s.mb.quad_n(bw, bc, 0.0, hint);
                let top = [s.p(ua, da + 0.07, ra), s.p(ub, db + 0.07, rb), s.p(ub, db + 0.07, rb * 0.93), s.p(ua, da + 0.07, ra * 0.93)];
                let tc = s.c(mix(hull, WHITE, 0.3));
                s.mb.quad_n(top, tc, 0.0, Vec3::Y);
                if i % 3 == 0 {
                    let pc = s.c(grey);
                    let pp = s.p(ua, da + 0.07, ra * 0.95);
                    s.mb.cuboid(pp + vec3(0.0, 0.045, 0.0), vec3(0.006, 0.045, 0.006), pc);
                }
                if i % 3 == 0 || i % 3 == 2 {
                    let rl = [s.p(ua, da + 0.14, ra * 0.95), s.p(ub, db + 0.14, rb * 0.95), s.p(ub, db + 0.147, rb * 0.95), s.p(ua, da + 0.147, ra * 0.95)];
                    let lc = s.c(grey);
                    s.mb.quad_n(rl, lc, 0.0, Vec3::Y);
                }
                // portholes
                if i % 2 == 0 && f0 > 0.12 && f0 < 0.85 {
                    let fm = (f0 + f1) * 0.5;
                    let um = u0 + fm * span;
                    let ym = keel_y + (deck_y + sheer(fm) - keel_y) * 0.78;
                    let wv = side * (hull_width(fm, hw) * wf(0.78, fm) + 0.004);
                    let pc = s.c(rgb(18, 26, 38));
                    let pq = [s.p(um - 0.016, ym - 0.016, wv), s.p(um + 0.016, ym - 0.016, wv), s.p(um + 0.016, ym + 0.016, wv), s.p(um - 0.016, ym + 0.016, wv)];
                    let hint = s.xf.dv() * side;
                    s.mb.quad_n(pq, pc, 0.0, hint);
                }
            }
            // deck with plank stripes
            let w0 = hull_width(f0, hw) * wf(1.0, f0) * 0.96;
            let w1 = hull_width(f1, hw) * wf(1.0, f1) * 0.96;
            let dc = if i % 2 == 0 { deck } else { mix(deck, BLACK, 0.12) };
            let dc = if skin.map_or(false, |k| k.pattern != 3) { camo(dc, (f0 + f1) * 0.5 * len, 1.4, 1.0) } else { dc };
            s.flat([(ua, da, -w0), (ub, db, -w1), (ub, db, w1), (ua, da, w0)], dc);
        }
        // anchor chains and hawse holes at the bow
        for sg in [-1.0f32, 1.0] {
            s.cyl_to((u0 + span * 0.9, 0.2, sg * 0.11), (u0 + span * 0.9 + 0.03, 0.2, sg * 0.11), 0.018, 0.018, 8, dark);
        }

        // ---- superstructure
        match kind {
            ShipKind::Carrier => {
                let dk_y = deck_y + 0.24;
                let slab = mix(deck, rgb(60, 64, 70), 0.55);
                s.block(len * 0.5, dk_y, 0.0, len * 0.5 - 0.12, 0.028, 0.52, slab);
                // sponsons and supports under the flight deck
                for k in 0..(len * 2.0) as i32 {
                    let u = 0.3 + k as f32 * 0.45;
                    for sg in [-1.0f32, 1.0] {
                        s.block(u, deck_y + 0.12, sg * 0.46, 0.03, 0.1, 0.03, hull);
                        s.block(u, deck_y + 0.2, sg * 0.5, 0.14, 0.03, 0.06, mix(hull, BLACK, 0.1));
                    }
                }
                // markings
                for k in 0..(len * 5.0) as i32 {
                    let u = 0.3 + k as f32 * 0.2;
                    s.flat([(u, dk_y + 0.041, -0.012), (u + 0.1, dk_y + 0.041, -0.012), (u + 0.1, dk_y + 0.041, 0.012), (u, dk_y + 0.041, 0.012)], white);
                }
                for sg in [-1.0f32, 1.0] {
                    s.flat([(0.25, dk_y + 0.041, sg * 0.5 - 0.01), (len - 0.25, dk_y + 0.041, sg * 0.5 - 0.01), (len - 0.25, dk_y + 0.041, sg * 0.5 + 0.01), (0.25, dk_y + 0.041, sg * 0.5 + 0.01)], accent);
                }
                for k in 0..4 {
                    let u = 0.45 + k as f32 * 0.07;
                    s.flat([(u, dk_y + 0.036, -0.4), (u + 0.012, dk_y + 0.036, -0.4), (u + 0.012, dk_y + 0.036, 0.4), (u, dk_y + 0.036, 0.4)], dark);
                }
                for u in [len * 0.32, len * 0.78] {
                    s.flat([(u - 0.15, dk_y + 0.032, -0.38), (u + 0.15, dk_y + 0.032, -0.38), (u + 0.15, dk_y + 0.032, -0.2), (u - 0.15, dk_y + 0.032, -0.2)], mix(slab, BLACK, 0.3));
                }
                // aircraft parked on deck
                s.plane(len * 0.3, dk_y + 0.03, 0.22, 1.0);
                s.plane(len * 0.42, dk_y + 0.03, 0.3, 1.0);
                s.plane(len * 0.2, dk_y + 0.03, 0.12, 1.0);
                // island
                let iu = len * 0.62;
                s.block_win(iu, dk_y + 0.16, 0.44, 0.2, 0.16, 0.085, mix(hull, WHITE, 0.15));
                s.block_win(iu + 0.02, dk_y + 0.38, 0.44, 0.15, 0.06, 0.09, mix(hull, WHITE, 0.2));
                s.block(iu + 0.02, dk_y + 0.46, 0.44, 0.17, 0.012, 0.1, dark);
                s.mast(iu - 0.05, dk_y + 0.47, 0.44, 0.42, true);
                s.funnel(iu - 0.14, dk_y + 0.32, 0.5, 0.05, 0.16, rgb(150, 154, 160), accent);
                for k in 0..5 {
                    s.aa(0.5 + k as f32 * (len * 0.2), dk_y + 0.03, -0.5, if k % 2 == 0 { 1.0 } else { -1.0 });
                }
            }
            ShipKind::Battleship | ShipKind::Dreadnought => {
                for (u, dir) in [(len * 0.8, 1.0f32), (len * 0.64, 1.0), (len * 0.18, -1.0)] {
                    s.turret(u, deck_y, 0.0, 0.2, dir, 3, 0.5, grey);
                }
                s.block_win(len * 0.43, deck_y + 0.11, 0.0, 0.25, 0.11, 0.17, grey);
                s.block_win(len * 0.43, deck_y + 0.3, 0.0, 0.2, 0.08, 0.14, mix(grey, WHITE, 0.1));
                s.block_win(len * 0.43, deck_y + 0.45, 0.0, 0.14, 0.07, 0.11, mix(grey, WHITE, 0.2));
                s.block(len * 0.43, deck_y + 0.53, 0.0, 0.16, 0.012, 0.13, dark);
                s.mast(len * 0.43, deck_y + 0.54, 0.0, 0.5, true);
                for sg in [-1.0f32, 1.0] {
                    s.cyl_to((len * 0.38, deck_y, sg * 0.12), (len * 0.43, deck_y + 0.5, sg * 0.02), 0.012, 0.01, 6, grey);
                }
                s.funnel(len * 0.35, deck_y + 0.05, 0.0, 0.09, 0.33, mix(hull, BLACK, 0.2), accent);
                s.funnel(len * 0.3, deck_y + 0.05, 0.0, 0.08, 0.28, mix(hull, BLACK, 0.2), accent);
                for k in 0..4 {
                    let u = len * 0.3 + k as f32 * 0.22;
                    for sg in [-1.0f32, 1.0] {
                        s.block(u, deck_y + 0.05, sg * 0.26, 0.05, 0.045, 0.045, grey);
                        s.cyl_to((u + 0.03, deck_y + 0.06, sg * 0.3), (u + 0.17, deck_y + 0.06, sg * 0.31), 0.012, 0.01, 6, dark);
                    }
                }
                for k in 0..3 {
                    s.aa(len * 0.25 + k as f32 * 0.3, deck_y, 0.2, 1.0);
                    s.aa(len * 0.25 + k as f32 * 0.3, deck_y, -0.2, 1.0);
                }
                s.boat(len * 0.47, deck_y + 0.02, 0.24);
                s.boat(len * 0.47, deck_y + 0.02, -0.24);
                s.cyl_to((len * 0.09, deck_y + 0.02, 0.0), (len * 0.09, deck_y + 0.28, 0.0), 0.012, 0.01, 6, grey);
                s.cyl_to((len * 0.09, deck_y + 0.28, 0.0), (len * 0.18, deck_y + 0.18, 0.0), 0.01, 0.008, 6, grey);
            }
            ShipKind::Cruiser => {
                for (u, dir) in [(len * 0.8, 1.0f32), (len * 0.18, -1.0)] {
                    s.turret(u, deck_y, 0.0, 0.17, dir, 2, 0.38, grey);
                }
                s.block_win(len * 0.5, deck_y + 0.1, 0.0, 0.26, 0.1, 0.16, grey);
                s.block_win(len * 0.5, deck_y + 0.27, 0.0, 0.17, 0.07, 0.12, mix(grey, WHITE, 0.1));
                s.block(len * 0.5, deck_y + 0.34, 0.0, 0.19, 0.012, 0.14, dark);
                s.mast(len * 0.5, deck_y + 0.35, 0.0, 0.4, true);
                s.funnel(len * 0.38, deck_y + 0.04, 0.0, 0.08, 0.3, mix(hull, BLACK, 0.2), accent);
                for sg in [-1.0f32, 1.0] {
                    for b in 0..3 {
                        s.cyl_to((len * 0.62, deck_y + 0.05, sg * (0.2 + b as f32 * 0.025)), (len * 0.62 + 0.2, deck_y + 0.05, sg * (0.2 + b as f32 * 0.025)), 0.013, 0.013, 6, dark);
                    }
                    s.aa(len * 0.3, deck_y, sg * 0.2, 1.0);
                }
                s.plane(len * 0.66, deck_y + 0.03, 0.0, 1.0);
                s.boat(len * 0.5, deck_y + 0.02, 0.24);
                s.boat(len * 0.5, deck_y + 0.02, -0.24);
            }
            ShipKind::Patrol => {
                // a nimble cutter: one forward gun, a low wheelhouse and a short mast
                s.turret(len * 0.76, deck_y, 0.0, 0.1, 1.0, 1, 0.22, grey);
                s.block_win(len * 0.42, deck_y + 0.08, 0.0, 0.2, 0.08, 0.11, grey);
                s.block(len * 0.42, deck_y + 0.17, 0.0, 0.22, 0.012, 0.13, accent);
                s.mast(len * 0.36, deck_y + 0.18, 0.0, 0.26, true);
                s.aa(len * 0.16, deck_y, 0.0, -1.0);
                s.boat(len * 0.55, deck_y + 0.02, 0.19);
            }
            ShipKind::Tug => {
                // stubby and busy: tall wheelhouse, fat funnel, tyre fenders and a towing post
                s.block_win(0.58, deck_y + 0.09, 0.0, 0.14, 0.09, 0.13, rgb(232, 230, 220));
                s.block_win(0.6, deck_y + 0.24, 0.0, 0.1, 0.06, 0.1, rgb(240, 238, 230));
                s.block(0.6, deck_y + 0.31, 0.0, 0.13, 0.012, 0.12, dark);
                s.mast(0.62, deck_y + 0.32, 0.0, 0.18, false);
                s.funnel(0.38, deck_y + 0.02, 0.0, 0.075, 0.24, accent, rgb(30, 30, 34));
                s.cyl_up(0.22, deck_y, 0.0, 0.035, 0.028, 0.11, 8, dark);
                s.block(0.22, deck_y + 0.085, 0.0, 0.012, 0.012, 0.09, dark);
                for k in 0..4 {
                    let u = 0.24 + k as f32 * 0.16;
                    for sg in [-1.0f32, 1.0] {
                        s.cyl_to((u, deck_y - 0.08, sg * 0.27), (u, deck_y - 0.08, sg * 0.33), 0.052, 0.052, 10, rgb(20, 20, 22));
                    }
                }
            }
            ShipKind::Destroyer => {
                s.turret(len * 0.8, deck_y, 0.0, 0.12, 1.0, 1, 0.28, grey);
                s.turret(len * 0.2, deck_y, 0.0, 0.11, -1.0, 1, 0.24, grey);
                s.block_win(len * 0.5, deck_y + 0.09, 0.0, 0.17, 0.09, 0.13, grey);
                s.block(len * 0.5, deck_y + 0.19, 0.0, 0.19, 0.012, 0.15, dark);
                s.mast(len * 0.5, deck_y + 0.2, 0.0, 0.34, true);
                s.funnel(len * 0.34, deck_y + 0.03, 0.0, 0.065, 0.24, mix(hull, BLACK, 0.2), accent);
                s.funnel(len * 0.28, deck_y + 0.03, 0.0, 0.06, 0.2, mix(hull, BLACK, 0.2), accent);
                for b in 0..4 {
                    let a = b as f32 / 4.0 * TAU;
                    s.cyl_to((len * 0.56, deck_y + 0.08 + a.sin() * 0.025, a.cos() * 0.025), (len * 0.56 + 0.17, deck_y + 0.08 + a.sin() * 0.025, a.cos() * 0.025), 0.012, 0.012, 6, dark);
                }
                for sg in [-1.0f32, 1.0] {
                    for k in 0..3 {
                        s.cyl_up(len * 0.12 + k as f32 * 0.05, deck_y + 0.02, sg * 0.22, 0.02, 0.02, 0.05, 8, rgb(70, 74, 80));
                    }
                }
                s.boat(len * 0.46, deck_y + 0.02, 0.2);
            }
            ShipKind::Submarine => {}
        }
        // deck fittings: hatches, vents, bollards
        for k in 0..(len * 3.0) as i32 {
            let u = 0.25 + k as f32 * 0.33;
            let v = ((k as f32 * 2.3 + seed).sin()) * 0.15;
            if kind != ShipKind::Carrier {
                s.block(u + 0.05, deck_y + 0.012, v, 0.03, 0.012, 0.03, mix(deck, BLACK, 0.3));
            }
        }
        // stern wake
        let sw = s.t * 2.0;
        for k in 0..(if plastic { 0 } else { 6 }) {
            let f = k as f32 / 6.0;
            let a = (1.0 - f) * 0.3 * s.a;
            let spread = 0.15 + f * 0.25;
            let c = Color::new(1.0, 1.0, 1.0, a);
            let e0 = Color::new(1.0, 1.0, 1.0, 0.0);
            let uu = u0 - f * 0.45;
            let uu2 = u0 - (f + 0.17) * 0.45;
            let sp2 = 0.15 + (f + 0.17) * 0.25 + 0.04 * (sw + f * 5.0).sin();
            let (q0, q1, q2, q3) = (s.p(uu, 0.014, -spread), s.p(uu, 0.014, spread), s.p(uu2, 0.014, sp2), s.p(uu2, 0.014, -sp2));
            s.mb.quad_c([q0, q1, q2, q3], [c, c, e0, e0]);
        }
    }

    if hd() {
        if kind == ShipKind::Submarine {
            s.sub_fittings(len, u0, span, grey, dark, accent, seed);
        } else if kind != ShipKind::Tug {
            s.fittings(kind, len, u0, span, hw, deck_y, hull, deck, grey, dark, accent, seed);
        }
    }

    // ---- damage: scorch patches and glowing embers on hit segments
    for i in 0..kind.len() {
        if damage & (1 << i) != 0 {
            let u = i as f32 + 0.5;
            let flick = 0.5 + 0.5 * (t * 9.0 + i as f32 * 2.3 + seed).sin();
            let top = deck_y + if kind == ShipKind::Carrier { 0.29 } else { 0.03 } + if kind == ShipKind::Submarine { 0.07 } else { 0.0 };
            s.block(u, top, 0.0, 0.32, 0.01, 0.28, rgb(16, 12, 12));
            let glow = Color::new(1.0, 0.45 + 0.3 * flick, 0.1, 1.0);
            s.block(u, top + 0.05 + 0.04 * flick, 0.0, 0.12 + 0.04 * flick, 0.05 + 0.04 * flick, 0.1, glow);
            s.block(u + 0.1, top + 0.02, 0.1, 0.05, 0.03, 0.04, rgb(30, 24, 24));
        }
    }
}

// ------------------------------------------------------------------ pegs

/// A peg standing out of a hole along the board normal `n`. `age` drives the drop-in bounce.
pub fn draw_peg(mb: &mut Mb, c: Vec3, n: Vec3, hit: bool, age: f32) {
    let drop = if age < 0.35 {
        let u = age / 0.35;
        (1.0 - u * u) * 2.2 * (1.0 - u).max(0.0)
    } else {
        0.0
    };
    let bounce = if (0.35..0.55).contains(&age) { ((age - 0.35) / 0.2 * PI).sin() * 0.06 } else { 0.0 };
    let col = if hit { Color::new(0.9, 0.08, 0.08, 1.0) } else { Color::new(0.96, 0.96, 0.94, 1.0) };
    let base = c + n * (drop + bounce - 0.08);
    let len = 0.94;
    // shaft with a slightly domed, bevelled head
    let prof = [(0.0, 0.137), (len - 0.09, 0.137), (len - 0.045, 0.117), (len, 0.072)];
    mb.lathe(base, n, &prof, 16, &|_, _| col, 0.06);
    mb.soft_shadow(c + n * 0.02, if n.y > 0.9 { Vec3::X } else { Vec3::X }, if n.y > 0.9 { Vec3::Z } else { Vec3::Y }, 0.1, 0.1, 0.14, 0.28);
}

// ------------------------------------------------------------------ missiles

/// The cartoon bomb (classic style).
pub fn draw_bomb(mb: &mut Mb, pos: Vec3, dir: Vec3, scale: f32, t: f32) {
    let d = dir.normalize_or_zero();
    let d = if d.length() < 0.5 { vec3(0.0, -1.0, 0.0) } else { d };
    let up = if d.y.abs() > 0.95 { Vec3::X } else { Vec3::Y };
    let r = d.cross(up).normalize();
    let u = r.cross(d).normalize();
    let body = Color::new(0.2, 0.22, 0.2, 1.0);
    let band = Color::new(0.34, 0.36, 0.3, 1.0);
    let sides = 8;
    let ring = |off: f32, rad: f32, k: usize| {
        let a = k as f32 / sides as f32 * TAU;
        pos + d * off * scale + (r * a.cos() + u * a.sin()) * rad * scale
    };
    let prof = [(-0.5f32, 0.08f32), (-0.3, 0.16), (0.1, 0.19), (0.34, 0.14), (0.5, 0.0)];
    for s in 0..prof.len() - 1 {
        for k in 0..sides {
            let col = if s == 1 && k % 2 == 0 { band } else { body };
            let (o0, r0) = prof[s];
            let (o1, r1) = prof[s + 1];
            let a = k as f32 / sides as f32 * TAU;
            let nrm = (r * a.cos() + u * a.sin()) * 0.6 + Vec3::Y * 0.4;
            let c = lit(col, nrm, 0.05);
            mb.quad_c([ring(o0, r0, k), ring(o0, r0, k + 1), ring(o1, r1, k + 1), ring(o1, r1, k)], [c; 4]);
        }
    }
    for k in 0..4 {
        let a = k as f32 / 4.0 * TAU + 0.78 + t * 3.0;
        let dirv = r * a.cos() + u * a.sin();
        let (p0, p1) = (pos + d * -0.5 * scale + dirv * 0.08 * scale, pos + d * -0.3 * scale + dirv * 0.08 * scale);
        let (p2, p3) = (pos + d * -0.55 * scale + dirv * 0.3 * scale, pos + d * -0.4 * scale + dirv * 0.28 * scale);
        mb.quad([p0, p1, p3, p2], Color::new(0.8, 0.15, 0.12, 1.0), 0.0);
    }
}

/// A realistic guided missile: ogive nose, banded body, cruciform fins and a flickering exhaust.
pub fn draw_missile(mb: &mut Mb, pos: Vec3, dir: Vec3, scale: f32, t: f32) {
    let d = dir.normalize_or_zero();
    let d = if d.length() < 0.5 { vec3(0.0, -1.0, 0.0) } else { d };
    let (r, u) = basis(d);
    let l = 1.15 * scale;
    let tail = pos - d * (l * 0.5);
    let prof: Vec<(f32, f32)> = [
        (0.0, 0.034), (0.03, 0.047), (0.06, 0.047), (0.075, 0.06), (0.3, 0.062), (0.32, 0.066), (0.35, 0.062), (0.62, 0.062), (0.645, 0.062), (0.8, 0.061), (0.815, 0.064), (0.84, 0.059), (0.94, 0.051), (1.03, 0.037), (1.1, 0.019), (1.15, 0.0),
    ]
    .iter()
    .map(|(a, rr)| (a * scale, rr * scale))
    .collect();
    let paint = rgb(236, 238, 242);
    let shade = rgb(196, 200, 208);
    let steel = rgb(84, 86, 92);
    let soot = rgb(34, 32, 32);
    let col = move |seg: usize, s: usize| -> Color {
        match seg {
            0 => soot,
            1 | 2 => steel,
            5 | 10 => steel,
            7 => rgb(214, 170, 40),
            12..=14 => rgb(214, 44, 34),
            // riveted panel strips
            _ => if s % 5 == 0 { shade } else { paint },
        }
    };
    mb.lathe(tail, d, &prof, 20, &col, 0.05);
    // a raceway conduit along the body
    mb.cyl(tail + d * (0.36 * scale) + u * (0.064 * scale), tail + d * (0.79 * scale) + u * (0.064 * scale), 0.009 * scale, 0.009 * scale, 5, steel, 0.05);
    // swept tail fins and small canards, rolling slowly
    let spin = t * 1.5;
    for k in 0..4 {
        let a = k as f32 / 4.0 * TAU + spin;
        let dv = r * a.cos() + u * a.sin();
        let f = |along: f32, rad: f32| tail + d * (along * scale) + dv * (rad * scale);
        let tail_fin = [f(0.075, 0.056), f(0.3, 0.06), f(0.15, 0.17), f(0.06, 0.17)];
        mb.quad_n(tail_fin, rgb(224, 52, 38), 0.15, dv.cross(d));
        mb.quad_n(tail_fin, rgb(224, 52, 38), 0.15, -dv.cross(d));
        let canard = [f(0.79, 0.058), f(0.9, 0.055), f(0.83, 0.11), f(0.79, 0.11)];
        mb.quad_n(canard, shade, 0.0, dv.cross(d));
        mb.quad_n(canard, shade, 0.0, -dv.cross(d));
    }
    // exhaust: a tight hot core inside a faint orange sheath
    let flick = 0.8 + 0.2 * (t * 40.0).sin() + 0.1 * (t * 63.0).sin();
    let pl = 0.52 * scale * flick;
    let outer = &[(0.0, 0.034 * scale), (pl * 0.2, 0.042 * scale), (pl * 0.6, 0.022 * scale), (pl, 0.0)];
    mb.lathe(tail, -d, outer, 10, &|_, _| Color::new(1.0, 0.46, 0.08, 0.45), 0.6);
    let inner = &[(0.0, 0.025 * scale), (pl * 0.2, 0.02 * scale), (pl * 0.42, 0.0)];
    mb.lathe(tail, -d, inner, 8, &|_, _| Color::new(1.0, 0.96, 0.78, 0.95), 0.8);
}

/// Halo, burning tail and bright tracer that keep a missile easy to follow in flight.
pub fn draw_missile_glow(mb: &mut Mb, cam: &Cam, pos: Vec3, dir: Vec3, past: &[Vec3], t: f32) {
    let (r, u) = cam.axes();
    let d = dir.normalize_or_zero();
    let tail = pos - d * 0.68;
    let flick = 0.85 + 0.15 * (t * 47.0).sin();
    mb.puff(tail, r, u, 0.62 * flick, Color::new(1.0, 0.55, 0.12, 0.5));
    mb.puff(tail - d * 0.07, r, u, 0.26 * flick, Color::new(1.0, 0.9, 0.55, 0.95));
    mb.puff(tail - d * 0.03, r, u, 0.11, Color::new(1.0, 1.0, 1.0, 0.95));
    mb.puff(pos, r, u, 0.45, Color::new(0.85, 0.93, 1.0, 0.2));
    for (i, w) in past.windows(2).enumerate() {
        let f0 = 1.0 - i as f32 / past.len() as f32;
        let f1 = 1.0 - (i + 1) as f32 / past.len() as f32;
        let side = (w[1] - w[0]).cross(r.cross(u)).normalize_or_zero();
        let c = |f: f32| Color::new(1.0, 0.5 + 0.4 * f, 0.12 + 0.3 * f * f, 0.8 * f);
        mb.quad_c([w[0] - side * (0.08 * f0), w[0] + side * (0.08 * f0), w[1] + side * (0.08 * f1), w[1] - side * (0.08 * f1)], [c(f0), c(f0), c(f1), c(f1)]);
    }
}

// ------------------------------------------------------------------ sinking

/// How a ship of `len` squares whose first square starts at `corner` lies once it is `p` (0..1)
/// of the way down: heeling, down by the bow and settling by `drop`.
pub fn sink_warp(corner: Vec3, len: u8, vertical: bool, p: f32, drop: f32, seed: f32) -> Mat4 {
    let half = len as f32 * 0.5;
    let centre = corner + if vertical { vec3(0.5, 0.2, half) } else { vec3(half, 0.2, 0.5) };
    let (along, across) = if vertical { (Vec3::Z, Vec3::X) } else { (Vec3::X, Vec3::Z) };
    let ease = p * p * (3.0 - 2.0 * p);
    let shudder = (p * 38.0 + seed).sin() * 0.05 * (1.0 - p) * (p * 6.0).min(1.0);
    let lean = if (seed as i32) % 2 == 0 { 1.0 } else { -1.0 };
    let roll = Quat::from_axis_angle(along, lean * ease * 0.52 + shudder);
    // longer hulls pitch through a smaller angle so neither end leaves its squares
    let pitch = Quat::from_axis_angle(across, (ease * 0.62 / len.max(2) as f32) * if vertical { 1.0 } else { -1.0 });
    Mat4::from_translation(centre - Vec3::Y * (drop * ease)) * Mat4::from_quat(pitch * roll) * Mat4::from_translation(-centre)
}

/// Boiling water, bubbles and foam over a ship that is going down. `n` points out of the water.
pub fn draw_sinking(mb: &mut Mb, cam: &Cam, cells: &[Vec3], n: Vec3, age: f32) {
    if !(0.0..8.0).contains(&age) {
        return;
    }
    let (r, u) = cam.axes();
    let (a, b) = basis(n);
    let strength = (age * 1.4).min(1.0) * (1.0 - ((age - 4.0) / 4.0).clamp(0.0, 1.0));
    for (i, c) in cells.iter().enumerate() {
        let base = *c + n * 0.18;
        mb.puff(base, a, b, 0.75 + 0.1 * (age * 5.0 + i as f32).sin(), Color::new(0.85, 0.95, 1.0, 0.42 * strength));
        for k in 0..9 {
            let f = k as f32 + i as f32 * 11.0;
            let ph = (age * (1.1 + (f * 0.37).fract()) + f * 0.618).fract();
            let off = a * ((f * 2.4).sin() * 0.48) + b * ((f * 3.9).cos() * 0.48);
            let p = base + off + n * (ph * (1.0 - ph) * 0.9);
            mb.puff(p, r, u, 0.05 + 0.13 * (1.0 - ph), Color::new(0.93, 0.98, 1.0, 0.9 * strength * (1.0 - ph)));
        }
        // rings spreading away
        let ph = (age * 0.7 + i as f32 * 0.23).fract();
        let rad = 0.35 + ph * 0.9;
        let col = Color::new(0.9, 0.97, 1.0, 0.5 * strength * (1.0 - ph));
        let clear = Color::new(0.9, 0.97, 1.0, 0.0);
        for s in 0..20 {
            let (t0, t1) = (s as f32 / 20.0 * TAU, (s + 1) as f32 / 20.0 * TAU);
            let q = |t: f32, rr: f32| base + (a * t.cos() + b * t.sin()) * rr;
            mb.quad_c([q(t0, rad - 0.14), q(t1, rad - 0.14), q(t1, rad), q(t0, rad)], [clear, clear, col, col]);
        }
    }
}

pub fn draw_ground_shadow(mb: &mut Mb, p: Vec3, r: f32, a: f32) {
    let n = 12;
    let c = Color::new(0.0, 0.0, 0.0, a);
    let edge = Color::new(0.0, 0.0, 0.0, 0.0);
    for i in 0..n {
        let a0 = i as f32 / n as f32 * TAU;
        let a1 = (i + 1) as f32 / n as f32 * TAU;
        mb.tri_c([p, p + vec3(a0.cos() * r, 0.0, a0.sin() * r), p + vec3(a1.cos() * r, 0.0, a1.sin() * r)], [c, edge, edge]);
    }
}

/// Flat tinted tile on a board, floating just above its surface.
pub fn draw_tile(mb: &mut Mb, fr: &Frame, c: Coord, col: Color, lift: f32) {
    let e = 0.05;
    let (x, y) = (c.x as f32, c.y as f32);
    let off = fr.n * lift;
    let p = [fr.point(x + e, y + e) + off, fr.point(x + 1.0 - e, y + e) + off, fr.point(x + 1.0 - e, y + 1.0 - e) + off, fr.point(x + e, y + 1.0 - e) + off];
    mb.quad_c(p, [col; 4]);
}

/// Pulsing target ring and beam over the aimed cell.
pub fn draw_reticle(mb: &mut Mb, fr: &Frame, c: Coord, t: f32, lift: f32) {
    let centre = fr.cell(c);
    let (a1v, a2v) = (fr.u, fr.v);
    let pulse = 1.0 + 0.1 * (t * 6.0).sin();
    let r0 = 0.34 * pulse;
    let r1 = 0.44 * pulse;
    let n = 20;
    let col = Color::new(1.0, 0.92, 0.8, 0.95);
    for i in 0..n {
        let a0 = i as f32 / n as f32 * TAU + t;
        let a1 = (i + 1) as f32 / n as f32 * TAU + t;
        if i % 2 == 0 {
            let p = |a: f32, r: f32| centre + a1v * (a.cos() * r) + a2v * (a.sin() * r) + fr.n * (lift + 0.02);
            mb.quad_c([p(a0, r0), p(a1, r0), p(a1, r1), p(a0, r1)], [col; 4]);
        }
    }
    let beam = Color::new(1.0, 0.4, 0.3, 0.28);
    let top = Color::new(1.0, 0.4, 0.3, 0.0);
    for k in 0..4 {
        let a = k as f32 / 4.0 * TAU + std::f32::consts::FRAC_PI_4;
        let a2 = a + std::f32::consts::FRAC_PI_2;
        let p = |a: f32| centre + a1v * (a.cos() * 0.12) + a2v * (a.sin() * 0.12) + fr.n * lift;
        mb.quad_c([p(a), p(a2), p(a2) + fr.n * 2.6, p(a) + fr.n * 2.6], [beam, beam, top, top]);
    }
}

/// Queue marker: a numbered pad floating over a queued target.
pub fn draw_queue_pad(mb: &mut Mb, fr: &Frame, c: Coord, t: f32, lift: f32) {
    let centre = fr.cell(c);
    let col = Color::new(0.4, 0.8, 1.0, 0.9);
    let n = 24;
    for i in 0..n {
        if i % 3 == 2 {
            continue;
        }
        let a0 = i as f32 / n as f32 * TAU - t * 0.5;
        let a1 = (i + 1) as f32 / n as f32 * TAU - t * 0.5;
        let p = |a: f32, r: f32| centre + fr.u * (a.cos() * r) + fr.v * (a.sin() * r) + fr.n * (lift + 0.02);
        mb.quad_c([p(a0, 0.36), p(a1, 0.36), p(a1, 0.44), p(a0, 0.44)], [col; 4]);
    }
}

/// The parts of a fire that lie on or around the deck: scorch, flickering glow and embers.
/// The flames and smoke themselves are drawn by the fire shader.
pub fn draw_burn(mb: &mut Mb, cam: &Cam, c: Vec3, t: f32, seed: f32) {
    let (r, u) = cam.axes();
    mb.soft_shadow(c - vec3(0.0, 0.03, 0.0), Vec3::X, Vec3::Z, 0.16, 0.16, 0.32, 0.72);
    let flick = 0.8 + 0.12 * (t * 11.0 + seed * 3.0).sin() + 0.08 * (t * 23.0 + seed).sin();
    mb.puff(c, Vec3::X, Vec3::Z, 0.9 * flick, Color::new(1.0, 0.42, 0.06, 0.42 * flick));
    mb.puff(c + vec3(0.0, 0.3, 0.0), r, u, 0.8 * flick, Color::new(1.0, 0.5, 0.1, 0.2 * flick));
    for k in 0..9 {
        let f = k as f32;
        let ph = (t * (0.55 + 0.05 * f) + seed * 0.71 + f * 0.137).fract();
        let sway = (ph * 6.0 + f * 2.1 + seed).sin() * 0.3 * ph;
        let pos = c + vec3(sway + ph * 0.7, 0.25 + ph * 2.3, (f * 1.9 + seed).cos() * 0.35 * ph - ph * 0.25);
        mb.puff(pos, r, u, 0.045 * (1.0 - ph * 0.6), Color::new(1.0, 0.75 - ph * 0.45, 0.2, 1.0 - ph));
    }
}

// ------------------------------------------------------------------ 3D particles

#[derive(Clone, Copy, PartialEq)]
enum Pk {
    Fire,
    Smoke,
    Spark,
    Water,
    Debris,
}

struct P3 {
    kind: Pk,
    pos: Vec3,
    vel: Vec3,
    age: f32,
    life: f32,
    s0: f32,
    s1: f32,
    c0: Color,
    c1: Color,
    grav: f32,
    drag: f32,
    floor: bool,
}

struct Ring3 {
    pos: Vec3,
    n: Vec3,
    age: f32,
    life: f32,
    r1: f32,
    col: Color,
}

#[derive(Default)]
pub struct Fx3 {
    ps: Vec<P3>,
    rings: Vec<Ring3>,
    /// Shaded fireballs and water columns, drawn by the effects shader.
    pub blasts: Vec<Blast>,
}

fn rv(r: f32) -> Vec3 {
    vec3(gen_range(-r, r), gen_range(-r, r), gen_range(-r, r))
}

impl Fx3 {
    pub fn update(&mut self, dt: f32) {
        for p in self.ps.iter_mut() {
            p.age += dt;
            p.vel.y -= p.grav * dt;
            p.vel *= (1.0 - p.drag * dt).max(0.0);
            p.pos += p.vel * dt;
            if p.floor && p.pos.y < 0.0 && p.vel.y < 0.0 {
                p.age = p.life; // landed in the sea
            }
        }
        self.ps.retain(|p| p.age < p.life);
        for r in self.rings.iter_mut() {
            r.age += dt;
        }
        self.rings.retain(|r| r.age < r.life);
        for b in self.blasts.iter_mut() {
            b.age += dt;
        }
        self.blasts.retain(|b| b.age < b.life);
        if self.ps.len() > 900 {
            let n = self.ps.len() - 900;
            self.ps.drain(0..n);
        }
    }

    fn add(&mut self, p: P3) {
        self.ps.push(p);
    }

    /// Exhaust glow and a lingering smoke trail behind a missile.
    pub fn trail(&mut self, pos: Vec3, dir: Vec3) {
        let d = dir.normalize_or_zero();
        let tail = pos - d * 0.4;
        self.add(P3 { kind: Pk::Smoke, pos: tail + rv(0.04), vel: rv(0.12) + vec3(0.0, 0.1, 0.0), age: 0.0, life: gen_range(1.7, 2.6), s0: 0.06, s1: 0.32, c0: Color::new(0.94, 0.94, 0.96, 0.66), c1: Color::new(0.5, 0.5, 0.55, 0.0), grav: -0.05, drag: 0.8, floor: false });
        self.add(P3 { kind: Pk::Fire, pos: tail - d * 0.1 + rv(0.03), vel: -d * 0.6 + rv(0.2), age: 0.0, life: gen_range(0.18, 0.32), s0: 0.11, s1: 0.025, c0: Color::new(1.0, 0.88, 0.45, 1.0), c1: Color::new(1.0, 0.3, 0.05, 0.0), grav: 0.0, drag: 2.0, floor: false });
        if gen_range(0.0, 1.0) < 0.5 {
            self.add(P3 { kind: Pk::Spark, pos: tail, vel: -d * gen_range(1.0, 2.5) + rv(0.6), age: 0.0, life: gen_range(0.3, 0.6), s0: 0.025, s1: 0.008, c0: Color::new(1.0, 0.9, 0.5, 1.0), c1: Color::new(1.0, 0.4, 0.1, 0.0), grav: 2.0, drag: 0.5, floor: false });
        }
    }

    /// A proper explosion: shaded flash and fireball, streaking sparks, tumbling debris and a shockwave.
    pub fn explode_hit(&mut self, pos: Vec3, n: Vec3) {
        let c = pos + n * 0.2;
        self.blasts.push(Blast { pos, n, age: 0.0, life: 3.4, seed: gen_range(0.0, 20.0), water: false });
        self.blasts.push(Blast { pos: pos + rv(0.45), n, age: -0.16, life: 2.2, seed: gen_range(0.0, 20.0), water: false });
        for _ in 0..64 {
            let v = rv(1.0).normalize_or_zero() * gen_range(2.5, 9.5) + n * gen_range(1.5, 6.0);
            self.add(P3 { kind: Pk::Spark, pos: c, vel: v, age: 0.0, life: gen_range(0.45, 1.35), s0: gen_range(0.022, 0.045), s1: 0.008, c0: Color::new(1.0, 0.95, 0.65, 1.0), c1: Color::new(1.0, 0.32, 0.04, 0.2), grav: 9.0, drag: 0.7, floor: true });
        }
        for _ in 0..22 {
            let v = rv(1.0).normalize_or_zero() * gen_range(1.5, 5.0) + n * gen_range(2.0, 6.0);
            self.add(P3 { kind: Pk::Debris, pos: c, vel: v, age: 0.0, life: gen_range(0.9, 1.8), s0: gen_range(0.045, 0.1), s1: 0.04, c0: Color::new(0.12, 0.11, 0.11, 1.0), c1: Color::new(0.1, 0.1, 0.1, 0.0), grav: 9.5, drag: 0.2, floor: true });
        }
        self.rings.push(Ring3 { pos, n, age: 0.0, life: 0.6, r1: 3.0, col: Color::new(1.0, 0.92, 0.74, 0.85) });
        self.rings.push(Ring3 { pos, n, age: -0.14, life: 0.9, r1: 2.2, col: Color::new(0.9, 0.96, 1.0, 0.6) });
    }

    /// Water column and spray for a miss.
    pub fn explode_miss(&mut self, pos: Vec3, n: Vec3, water: bool) {
        let c = pos;
        if !water {
            // a dull plastic clack: a little puff of dust and a small ring
            for _ in 0..9 {
                self.add(P3 { kind: Pk::Smoke, pos: c + n * 0.15 + rv(0.1), vel: n * gen_range(0.4, 1.3) + rv(0.5), age: 0.0, life: gen_range(0.7, 1.3), s0: 0.2, s1: 0.7, c0: Color::new(0.92, 0.94, 0.96, 0.5), c1: Color::new(0.85, 0.88, 0.92, 0.0), grav: 0.0, drag: 1.4, floor: false });
            }
            self.rings.push(Ring3 { pos: c, n, age: 0.0, life: 0.6, r1: 1.2, col: Color::new(1.0, 1.0, 1.0, 0.6) });
            return;
        }
        self.blasts.push(Blast { pos: c, n, age: 0.0, life: 1.6, seed: gen_range(0.0, 20.0), water: true });
        for _ in 0..36 {
            let a = gen_range(0.0, TAU);
            let sp = gen_range(0.4, 2.2);
            self.add(P3 { kind: Pk::Water, pos: c, vel: vec3(a.cos() * sp, gen_range(2.2, 6.0), a.sin() * sp), age: 0.0, life: gen_range(0.6, 1.3), s0: gen_range(0.06, 0.14), s1: 0.05, c0: Color::new(0.9, 0.96, 1.0, 0.9), c1: Color::new(0.7, 0.85, 1.0, 0.0), grav: 9.0, drag: 0.2, floor: true });
        }
        for _ in 0..10 {
            self.add(P3 { kind: Pk::Smoke, pos: c + vec3(gen_range(-0.2, 0.2), 0.3, gen_range(-0.2, 0.2)), vel: vec3(gen_range(-0.4, 0.4), gen_range(0.5, 1.4), gen_range(-0.4, 0.4)), age: 0.0, life: gen_range(1.0, 1.8), s0: 0.4, s1: 1.3, c0: Color::new(0.88, 0.94, 1.0, 0.45), c1: Color::new(0.8, 0.9, 1.0, 0.0), grav: -0.1, drag: 0.8, floor: false });
        }
        self.rings.push(Ring3 { pos: c, n, age: 0.0, life: 1.0, r1: 1.9, col: Color::new(1.0, 1.0, 1.0, 0.8) });
        self.rings.push(Ring3 { pos: c, n, age: -0.18, life: 1.0, r1: 2.8, col: Color::new(0.9, 0.96, 1.0, 0.5) });
    }

    pub fn draw(&self, mb: &mut Mb, cam: &Cam) {
        let (r, u) = cam.axes();
        for pass in 0..2 {
            for p in &self.ps {
                let hot = matches!(p.kind, Pk::Fire | Pk::Spark);
                if (pass == 0) == hot {
                    continue;
                }
                let k = (p.age / p.life).clamp(0.0, 1.0);
                let mut col = mix(p.c0, p.c1, k);
                // quick fade-in so particles don't pop
                col.a *= (p.age / 0.04).min(1.0) * (1.0 - k).max(0.0).powf(0.6).min(1.0);
                let size = p.s0 + (p.s1 - p.s0) * k;
                if p.kind == Pk::Debris {
                    mb.cuboid(p.pos, Vec3::splat(size * 0.6), Color::new(col.r, col.g, col.b, 1.0));
                } else if matches!(p.kind, Pk::Spark | Pk::Water) && p.vel.length() > 0.6 {
                    // fast particles smear into streaks
                    let d = p.vel.normalize_or_zero();
                    let tail = p.pos - p.vel * 0.045;
                    let side = d.cross(r.cross(u)).normalize_or_zero() * size * 0.75;
                    let clear = Color::new(col.r, col.g, col.b, 0.0);
                    mb.quad_c([p.pos - side, p.pos + side, tail + side * 0.2, tail - side * 0.2], [col, col, clear, clear]);
                    mb.puff(p.pos, r, u, size, col);
                } else {
                    mb.puff(p.pos, r, u, size, col);
                }
            }
        }
        // firelight thrown across the surface under each burst
        for b in &self.blasts {
            if !b.water && (0.0..0.9).contains(&b.age) {
                let (ra, rb) = basis(b.n);
                let k = 1.0 - b.age / 0.9;
                mb.puff(b.pos + b.n * 0.17, ra, rb, 3.4, Color::new(1.0, 0.56, 0.14, 0.6 * k * k));
            }
        }
        for rg in &self.rings {
            if rg.age < 0.0 {
                continue;
            }
            let k = (rg.age / rg.life).clamp(0.0, 1.0);
            let rad = rg.r1 * (1.0 - (1.0 - k).powi(2));
            let a = (1.0 - k).powi(2) * rg.col.a;
            let n = 28;
            for i in 0..n {
                let a0 = i as f32 / n as f32 * TAU;
                let a1 = (i + 1) as f32 / n as f32 * TAU;
                let (ra, rb) = basis(rg.n);
                let p = |a: f32, rr: f32| rg.pos + ra * (a.cos() * rr) + rb * (a.sin() * rr) + rg.n * (TILE_Y - 0.03);
                let inner = Color::new(rg.col.r, rg.col.g, rg.col.b, 0.0);
                let band = Color::new(rg.col.r, rg.col.g, rg.col.b, a);
                let w = 0.18 + k * 0.3;
                mb.quad_c([p(a0, rad - w), p(a1, rad - w), p(a1, rad), p(a0, rad)], [inner, inner, band, band]);
                mb.quad_c([p(a0, rad), p(a1, rad), p(a1, rad + w * 0.3), p(a0, rad + w * 0.3)], [band, band, inner, inner]);
            }
        }
    }
}

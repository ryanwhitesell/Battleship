//! The room around the console: a walnut chart table under a low lamp at night,
//! with a sea chart, brassware and a mug of coffee.

use crate::console::{uv, Assets};
use crate::world3d::{basis, mix, rgb, Cam, Mb};
use macroquad::prelude::*;
use std::f32::consts::{PI, TAU};

const FLOOR: f32 = -1.0;

/// How the overhead lamp falls on the table: a warm pool fading into cool night.
fn lamp(x: f32, z: f32) -> Color {
    let d2 = (x + 5.0).powi(2) + (z - 5.0).powi(2) * 1.25;
    let w = (-d2 / (27.0 * 27.0)).exp();
    let tone = mix(Color::new(0.36, 0.48, 0.78, 1.0), Color::new(1.0, 0.86, 0.64, 1.0), w);
    let k = 0.13 + 0.98 * w;
    Color::new((tone.r * k).min(1.0), (tone.g * k).min(1.0), (tone.b * k).min(1.0), 1.0)
}

fn tint(c: Color, p: Vec3) -> Color {
    let l = lamp(p.x, p.z);
    Color::new((c.r * (l.r + 0.12)).min(1.0), (c.g * (l.g + 0.12)).min(1.0), (c.b * (l.b + 0.12)).min(1.0), c.a)
}

fn shadow(mb: &mut Mb, x: f32, z: f32, hx: f32, hz: f32, y: f32) {
    // thrown away from the lamp
    let away = vec3(x + 5.0, 0.0, z - 5.0).normalize_or_zero() * 0.5;
    mb.soft_shadow(vec3(x, y, z) + away, Vec3::X, Vec3::Z, hx, hz, 0.9, 0.5);
}

pub fn draw(mb: &mut Mb, cam: &Cam, a: &Assets, t: f32) {
    let focus = cam.target;
    // walls lost in the dark
    let (r, hgt) = (110.0f32, 80.0f32);
    for i in 0..28 {
        let a0 = i as f32 / 28.0 * TAU;
        let a1 = (i + 1) as f32 / 28.0 * TAU;
        let p = |ang: f32, y: f32| vec3(focus.x + ang.cos() * r, y, focus.z + ang.sin() * r);
        let (lo, hi) = (rgb(16, 17, 24), rgb(4, 5, 10));
        mb.quad_c([p(a0, -1.0), p(a1, -1.0), p(a1, hgt), p(a0, hgt)], [lo, lo, hi, hi]);
    }
    // walnut table, finely divided so the lamp pool is smooth
    let (tile, div) = (32.0f32, 8);
    for gx in -3..3 {
        for gz in -3..3 {
            for i in 0..div {
                for j in 0..div {
                    let (u0, u1) = (i as f32 / div as f32, (i + 1) as f32 / div as f32);
                    let (v0, v1) = (j as f32 / div as f32, (j + 1) as f32 / div as f32);
                    let p = |u: f32, v: f32| vec3((gx as f32 + u) * tile + 7.0, FLOOR, (gz as f32 + v) * tile + 3.0);
                    let q = [p(u0, v0), p(u1, v0), p(u1, v1), p(u0, v1)];
                    if q[0].x.abs() > 80.0 || (q[0].z - 6.0).abs() > 70.0 {
                        continue;
                    }
                    mb.quad_uv_c(1, &a.wood.texture, q, [uv(u0, v0), uv(u1, v0), uv(u1, v1), uv(u0, v1)], q.map(|p| lamp(p.x, p.z)));
                }
            }
        }
    }
    // the chart spread under the case, a little askew
    let (c, s) = (0.075f32.cos(), 0.075f32.sin());
    let chart = |u: f32, v: f32, y: f32| {
        let (x, z) = ((u - 0.5) * 54.0, (v - 0.5) * 37.8);
        vec3(0.5 + x * c - z * s, y, 6.0 + x * s + z * c)
    };
    mb.soft_shadow(chart(0.5, 0.5, FLOOR + 0.008), vec3(c, 0.0, s), vec3(-s, 0.0, c), 27.0, 18.9, 0.7, 0.45);
    for i in 0..18 {
        for j in 0..13 {
            let (u0, u1) = (i as f32 / 18.0, (i + 1) as f32 / 18.0);
            let (v0, v1) = (j as f32 / 13.0, (j + 1) as f32 / 13.0);
            let q = [chart(u0, v0, FLOOR + 0.05), chart(u1, v0, FLOOR + 0.05), chart(u1, v1, FLOOR + 0.05), chart(u0, v1, FLOOR + 0.05)];
            mb.quad_uv_c(6, &a.chart.texture, q, [uv(u0, v0), uv(u1, v0), uv(u1, v1), uv(u0, v1)], q.map(|p| lamp(p.x, p.z)));
        }
    }
    let top = FLOOR + 0.07;
    // contact shadow of the case
    mb.soft_shadow(vec3(0.5, top, 8.0), Vec3::X, Vec3::Z, 13.2, 9.0, 3.0, 0.68);

    let mut prop = |mb: &mut Mb, at: Vec3, draw: &dyn Fn(&mut Mb, Vec3)| {
        mb.grow = Some((at, 1.3));
        draw(mb, at);
        mb.grow = None;
    };
    prop(mb, vec3(19.0, top, 8.5), &|mb, p| mug(mb, cam, p, t));
    prop(mb, vec3(-18.8, top, 9.0), &|mb, p| compass(mb, p, t));
    prop(mb, vec3(-22.5, top, -6.5), &|mb, p| desk_lamp(mb, cam, p));
    prop(mb, vec3(19.4, top, 0.8), &|mb, p| dog_tags(mb, p));
    prop(mb, vec3(16.9, top, 15.2), &|mb, p| casings(mb, p));
    prop(mb, vec3(-18.6, top, -0.4), &|mb, p| drafting(mb, p));
    prop(mb, vec3(20.6, top, -9.0), &|mb, p| binoculars(mb, p));
    prop(mb, vec3(-20.0, top, 16.4), &|mb, p| magnifier(mb, p));
    prop(mb, vec3(22.6, top, 3.8), &|mb, p| pocket_watch(mb, p, t));
    prop(mb, vec3(-25.0, top, 3.2), &|mb, p| orders(mb, p));

    // dust hanging in the lamp light
    let (cr, cu) = cam.axes();
    for k in 0..14 {
        let f = k as f32;
        let x = -14.0 + (f * 7.31).sin() * 13.0 + (t * 0.11 + f).sin() * 1.2;
        let y = 3.0 + ((f * 0.617 + t * 0.012).fract()) * 12.0;
        let z = 2.0 + (f * 3.77).cos() * 13.0 + (t * 0.09 + f * 2.0).cos() * 1.2;
        let al = 0.13;
        mb.puff(vec3(x, y, z), cr, cu, 0.07, Color::new(1.0, 0.88, 0.62, al));
    }
}

/// A soft round contact shadow, thrown a little away from the lamp.
fn pool(mb: &mut Mb, p: Vec3, r: f32, dark: f32) {
    let away = vec3(p.x + 5.0, 0.0, p.z - 5.0).normalize_or_zero() * (r * 0.22);
    mb.puff(vec3(p.x, p.y + 0.012, p.z) + away, Vec3::X, Vec3::Z, r * 1.65, Color::new(0.0, 0.0, 0.0, dark));
    mb.puff(vec3(p.x, p.y + 0.016, p.z), Vec3::X, Vec3::Z, r * 1.15, Color::new(0.0, 0.0, 0.0, dark * 0.8));
}

/// A ring-shaped tube of radius `r` round `axis`, optionally only part of the way.
#[allow(clippy::too_many_arguments)]
fn torus(mb: &mut Mb, c: Vec3, axis: Vec3, r: f32, tube: f32, from: f32, to: f32, col: Color) {
    let (u, v) = basis(axis.normalize());
    let n = ((to - from).abs() / TAU * 36.0).ceil().max(6.0) as usize;
    for k in 0..n {
        let a0 = from + (to - from) * k as f32 / n as f32;
        let a1 = from + (to - from) * (k + 1) as f32 / n as f32;
        let q = |a: f32| c + (u * a.cos() + v * a.sin()) * r;
        mb.cyl(q(a0), q(a1), tube, tube, 9, col, 0.07);
    }
}

fn mug(mb: &mut Mb, cam: &Cam, p: Vec3, t: f32) {
    pool(mb, p, 2.4, 0.42);
    // a ring left on the chart by an earlier cup
    torus(mb, p + vec3(-3.3, -0.035, 2.2), Vec3::Y, 1.38, 0.045, 0.3, 5.6, tint(rgb(142, 100, 54), p));
    let enamel = tint(rgb(36, 66, 94), p);
    let cream = tint(rgb(222, 218, 204), p);
    let chip = tint(rgb(28, 24, 24), p);
    // saucer
    mb.lathe(p, Vec3::Y, &[(0.0, 1.9), (0.1, 2.12), (0.3, 2.34), (0.34, 2.28), (0.2, 1.9), (0.18, 1.5)], 44, &|k, _| if k == 2 { enamel } else { cream }, 0.04);
    mb.disc(p + vec3(0.0, 0.19, 0.0), 1.52, 44, cream);
    let b = p + vec3(0.0, 0.2, 0.0);
    mb.lathe(b, Vec3::Y, &[(0.0, 1.18), (0.08, 1.34), (0.3, 1.47), (0.62, 1.5), (0.78, 1.5), (2.2, 1.52), (2.36, 1.52), (2.62, 1.56)], 44, &|k, _| if k == 3 || k == 5 { cream } else { enamel }, 0.03);
    torus(mb, b + vec3(0.0, 2.66, 0.0), Vec3::Y, 1.49, 0.085, 0.0, TAU, cream);
    torus(mb, b + vec3(0.0, 2.68, 0.0), Vec3::Y, 1.49, 0.087, 0.7, 0.95, chip);
    mb.disc(b + vec3(0.0, 2.5, 0.0), 1.46, 44, tint(rgb(46, 24, 10), p));
    torus(mb, b + vec3(0.0, 2.5, 0.0), Vec3::Y, 1.34, 0.05, 0.0, TAU, tint(rgb(120, 76, 34), p));
    mb.puff(b + vec3(-0.42, 2.57, -0.34), Vec3::X, Vec3::Z, 0.55, Color::new(1.0, 0.82, 0.58, 0.25));
    torus(mb, b + vec3(1.62, 1.45, 0.0), Vec3::Z, 0.82, 0.19, -1.75, 1.75, enamel);
    // anchor emblem on the near side
    let gilt = tint(rgb(214, 180, 96), p);
    let q = |x: f32, y: f32| b + vec3(x, y, (1.56f32 * 1.56 - x * x).max(0.0).sqrt() + 0.01);
    mb.cyl(q(0.0, 0.95), q(0.0, 1.95), 0.055, 0.055, 6, gilt, 0.1);
    mb.cyl(q(-0.28, 1.72), q(0.28, 1.72), 0.045, 0.045, 6, gilt, 0.1);
    for sx in [-1.0f32, 1.0] {
        mb.cyl(q(0.0, 0.95), q(sx * 0.3, 1.08), 0.055, 0.05, 6, gilt, 0.1);
        mb.cyl(q(sx * 0.3, 1.08), q(sx * 0.38, 1.28), 0.05, 0.02, 6, gilt, 0.1);
    }
    torus(mb, q(0.0, 2.06), Vec3::Z, 0.11, 0.035, 0.0, TAU, gilt);
    // teaspoon resting on the saucer
    let silver = tint(rgb(204, 208, 216), p);
    let (s0, s1) = (p + vec3(-1.2, 0.42, 1.78), p + vec3(1.35, 0.4, 2.0));
    mb.cyl(s0, s1, 0.09, 0.05, 10, silver, 0.15);
    mb.lathe(s0 - vec3(0.34, 0.07, 0.04), Vec3::Y, &[(0.0, 0.16), (0.07, 0.34), (0.1, 0.3)], 18, &|_, _| silver, 0.15);
    mb.blob(s1, 0.1, silver);
    let (r, u) = cam.axes();
    for k in 0..12 {
        let ph = (t * 0.13 + k as f32 / 12.0).fract();
        let pos = b + vec3((ph * 6.0 + t * 0.7 + k as f32 * 0.9).sin() * 0.5 * ph, 2.8 + ph * 3.6, (ph * 5.0 + k as f32).cos() * 0.35 * ph);
        mb.puff(pos, r, u, 0.22 + ph * 0.8, Color::new(0.92, 0.92, 0.94, 0.13 * (1.0 - ph) * (ph * 5.0).min(1.0)));
    }
}

fn compass(mb: &mut Mb, p: Vec3, t: f32) {
    pool(mb, p, 2.5, 0.45);
    let brass = tint(rgb(200, 156, 68), p);
    let bright = tint(rgb(236, 202, 118), p);
    let ink = tint(rgb(34, 26, 18), p);
    let red = tint(rgb(196, 36, 28), p);
    mb.lathe(p, Vec3::Y, &[(0.0, 2.06), (0.14, 2.2), (0.3, 2.1), (0.62, 2.12), (0.72, 2.2), (0.86, 2.08), (0.88, 1.9), (0.74, 1.82)], 52, &|k, _| if k == 3 || k == 6 { bright } else { brass }, 0.1);
    mb.disc(p + vec3(0.0, 0.75, 0.0), 1.83, 52, tint(rgb(236, 228, 204), p));
    let face = p + vec3(0.0, 0.765, 0.0);
    for r in [1.7f32, 1.4, 0.55] {
        torus(mb, face, Vec3::Y, r, 0.012, 0.0, TAU, ink);
    }
    for k in 0..72 {
        let a = k as f32 / 72.0 * TAU;
        let d = vec3(a.cos(), 0.0, a.sin());
        let long = if k % 18 == 0 { 0.3 } else if k % 6 == 0 { 0.22 } else { 0.1 };
        mb.cyl(face + d * (1.7 - long), face + d * 1.7, 0.012, 0.012, 4, ink, 0.0);
    }
    // eight-point rose, each point split light and dark
    for k in 0..8 {
        let a = k as f32 / 8.0 * TAU;
        let len = if k % 2 == 0 { 1.32 } else { 0.86 };
        let y = if k % 2 == 0 { 0.03 } else { 0.015 };
        let pt = |ang: f32, r: f32| face + vec3(ang.cos() * r, y, ang.sin() * r);
        mb.tri_c([pt(a, len), pt(a + 0.55, 0.3), face + Vec3::Y * y], [if k == 6 { red } else { ink }; 3]);
        mb.tri_c([pt(a, len), pt(a - 0.55, 0.3), face + Vec3::Y * y], [tint(rgb(176, 140, 82), p); 3]);
    }
    let a = -1.18 + (t * 1.1).sin() * 0.03 + (t * 0.37).sin() * 0.05;
    let d = vec3(a.cos(), 0.0, a.sin());
    let side = vec3(-d.z, 0.0, d.x);
    let c = face + Vec3::Y * 0.16;
    for (dir, col) in [(1.0f32, red), (-1.0, tint(rgb(60, 70, 96), p))] {
        mb.tri_c([c + side * 0.15, c + d * (1.5 * dir), c + Vec3::Y * 0.05], [col; 3]);
        mb.tri_c([c - side * 0.15, c + d * (1.5 * dir), c + Vec3::Y * 0.05], [mix(col, BLACK, 0.3); 3]);
    }
    mb.lathe(c, Vec3::Y, &[(0.0, 0.16), (0.08, 0.13), (0.13, 0.05)], 16, &|_, _| bright, 0.25);
    mb.puff(face + vec3(-0.7, 0.24, -0.6), Vec3::X, Vec3::Z, 0.7, Color::new(1.0, 1.0, 1.0, 0.14));
    // hinged lid standing open behind
    let hinge = p + vec3(0.0, 0.8, -2.15);
    let tilt = vec3(0.0, 0.88, -0.47);
    let nrm = vec3(0.0, 0.47, 0.88);
    let lid = hinge + tilt * 2.05;
    mb.lathe(lid - nrm * 0.2, nrm, &[(0.0, 1.8), (0.14, 2.08), (0.3, 2.1), (0.34, 1.86), (0.28, 1.8)], 44, &|_, _| brass, 0.08);
    for r in [1.55f32, 1.2, 0.5] {
        torus(mb, lid + nrm * 0.12, nrm, r, 0.025, 0.0, TAU, bright);
    }
    mb.cyl(hinge - Vec3::X * 0.5, hinge + Vec3::X * 0.5, 0.15, 0.15, 12, bright, 0.1);
    torus(mb, p + vec3(2.55, 0.4, 0.0), Vec3::Y, 0.36, 0.1, 0.0, TAU, brass);
    for k in 0..14 {
        let s = k as f32 / 13.0;
        let q = p + vec3(2.95 + s * 1.5, 0.14, s * s * 3.2 + (s * 9.0).sin() * 0.2);
        torus(mb, q, if k % 2 == 0 { Vec3::Y } else { vec3(0.7, 0.5, 0.2) }, 0.15, 0.04, 0.0, TAU, brass);
    }
}

fn desk_lamp(mb: &mut Mb, cam: &Cam, p: Vec3) {
    pool(mb, p, 2.9, 0.42);
    let brass = tint(rgb(186, 142, 60), p);
    let bright = tint(rgb(232, 196, 112), p);
    let green = tint(rgb(24, 104, 70), p);
    mb.lathe(p, Vec3::Y, &[(0.0, 2.5), (0.2, 2.55), (0.36, 2.35), (0.46, 2.0), (0.72, 1.85), (0.86, 1.2), (1.1, 0.75), (1.42, 0.34), (1.6, 0.3)], 48, &|k, _| if k % 2 == 0 { brass } else { bright }, 0.06);
    torus(mb, p + vec3(0.0, 0.24, 0.0), Vec3::Y, 2.55, 0.07, 0.0, TAU, bright);
    let elbow = p + vec3(0.6, 6.5, 0.0);
    let head = p + vec3(4.2, 7.5, 2.4);
    for off in [-0.22f32, 0.22] {
        let o = vec3(0.0, 0.0, off);
        mb.cyl(p + vec3(0.0, 1.5, 0.0) + o, elbow + o, 0.1, 0.1, 12, brass, 0.08);
        mb.cyl(elbow + o, head + o, 0.1, 0.1, 12, brass, 0.08);
    }
    for j in [p + vec3(0.0, 1.55, 0.0), elbow, head] {
        mb.lathe(j - Vec3::Z * 0.42, Vec3::Z, &[(0.0, 0.24), (0.1, 0.36), (0.74, 0.36), (0.84, 0.24)], 20, &|_, _| bright, 0.12);
    }
    let aim = vec3(0.42, -0.8, 0.36).normalize();
    mb.lathe(head - aim * 1.0, aim, &[(0.0, 0.2), (0.18, 0.55), (0.5, 0.98), (0.9, 1.35), (1.4, 1.74), (1.8, 2.0), (2.12, 2.2)], 48, &|_, _| green, 0.14);
    for (d, r) in [(0.42f32, 0.92f32), (2.12, 2.22)] {
        torus(mb, head - aim * 1.0 + aim * d, aim, r, 0.085, 0.0, TAU, bright);
    }
    mb.blob(head - aim * 1.12, 0.24, bright);
    let mouth = head + aim * 1.08;
    let (r, u) = basis(aim);
    for k in 0..44 {
        let a0 = k as f32 / 44.0 * TAU;
        let a1 = (k + 1) as f32 / 44.0 * TAU;
        let q = |a: f32| mouth + (r * a.cos() + u * a.sin()) * 2.1;
        mb.tri_c([mouth, q(a0), q(a1)], [Color::new(1.0, 0.98, 0.86, 1.0), Color::new(0.96, 0.72, 0.34, 1.0), Color::new(0.96, 0.72, 0.34, 1.0)]);
    }
    mb.blob(mouth + aim * 0.15, 0.55, Color::new(1.0, 0.96, 0.8, 1.0));
    // pull chain
    for k in 0..12 {
        mb.blob(head + vec3(-0.6, -1.4 - k as f32 * 0.2, 1.0), 0.07, bright);
    }
    mb.lathe(head + vec3(-0.6, -4.15, 1.0), Vec3::Y, &[(0.0, 0.07), (0.22, 0.17), (0.38, 0.08)], 12, &|_, _| bright, 0.12);
    let (cr, cu) = cam.axes();
    mb.puff(mouth + aim * 0.5, cr, cu, 3.6, Color::new(1.0, 0.78, 0.42, 0.26));
    let foot = mouth + aim * ((mouth.y - p.y - 0.02) / -aim.y);
    for (rad, al) in [(7.0f32, 0.1f32), (4.2, 0.12)] {
        mb.puff(vec3(foot.x, p.y + 0.02, foot.z), Vec3::X, Vec3::Z, rad, Color::new(1.0, 0.76, 0.36, al));
    }
    // cloth-covered cord snaking off the table
    let cord = tint(rgb(54, 36, 22), p);
    let q = |s: f32| p + vec3(-2.3 - s * 7.0, 0.12, -0.4 - s * 3.0 + (s * 8.0).sin() * 1.1);
    for k in 0..28 {
        mb.cyl(q(k as f32 / 28.0), q((k + 1) as f32 / 28.0), 0.11, 0.11, 8, cord, 0.0);
    }
}

fn dog_tags(mb: &mut Mb, p: Vec3) {
    let steel = tint(rgb(178, 184, 194), p);
    let rim = tint(rgb(214, 220, 230), p);
    let stamp = tint(rgb(92, 96, 108), p);
    for (dx, dz, ang) in [(0.0f32, 0.0f32, 0.35f32), (1.1, 1.15, -0.25)] {
        let c = p + vec3(dx, 0.1 + dx * 0.07, dz);
        let a = vec3(ang.cos(), 0.0, ang.sin());
        let b = vec3(-a.z, 0.0, a.x);
        mb.soft_shadow(c - vec3(0.0, 0.075, 0.0), a, b, 1.15, 0.6, 0.3, 0.42);
        let q = |x: f32, z: f32, y: f32| c + a * x + b * z + vec3(0.0, y, 0.0);
        mb.quad([q(-0.75, -0.72, 0.0), q(0.75, -0.72, 0.0), q(0.75, 0.72, 0.0), q(-0.75, 0.72, 0.0)], steel, 0.1);
        for sx in [-0.75f32, 0.75] {
            mb.disc(q(sx, 0.0, -0.002), 0.72, 32, steel);
        }
        for z in [-0.69f32, 0.69] {
            mb.cyl(q(-0.75, z, 0.02), q(0.75, z, 0.02), 0.055, 0.055, 8, rim, 0.1);
        }
        for (sx, s) in [(-0.75f32, -1.0f32), (0.75, 1.0)] {
            for k in 0..14 {
                let e = |n: i32| {
                    let th = -PI * 0.5 + n as f32 / 14.0 * PI;
                    q(sx + s * th.cos() * 0.69, th.sin() * 0.69, 0.02)
                };
                mb.cyl(e(k), e(k + 1), 0.055, 0.055, 8, rim, 0.1);
            }
        }
        torus(mb, q(-1.18, 0.0, 0.03), Vec3::Y, 0.13, 0.04, 0.0, TAU, stamp);
        // stamped lines of letters
        for row in 0..4 {
            let z = -0.38 + row as f32 * 0.25;
            let mut x = -0.78;
            let mut k = 0;
            while x < 0.85 - (row % 2) as f32 * 0.35 {
                let wd = 0.06 + ((k * 7 + row * 3) % 5) as f32 * 0.016;
                mb.cyl(q(x, z, 0.018), q(x + wd, z, 0.018), 0.032, 0.032, 4, stamp, 0.0);
                x += wd + 0.07;
                k += 1;
            }
        }
    }
    for k in 0..70 {
        let s = k as f32 / 69.0;
        let pos = p + vec3(-1.15 - s * 2.7 + (s * 9.0).sin() * 0.55, 0.13, -0.4 - s * 3.3 + (s * 6.0).cos() * 0.7 - 0.7);
        mb.blob(pos, 0.08, if k % 2 == 0 { rim } else { steel });
    }
}

fn casings(mb: &mut Mb, p: Vec3) {
    let brass = tint(rgb(208, 164, 72), p);
    let worn = tint(rgb(160, 118, 52), p);
    let copper = tint(rgb(188, 108, 66), p);
    let body = [(0.0f32, 0.42f32), (0.12, 0.42), (0.13, 0.31), (0.25, 0.31), (0.27, 0.39), (0.9, 0.38), (1.62, 0.37), (1.86, 0.27), (2.22, 0.26), (2.24, 0.22)];
    for (dx, dz, ang) in [(0.0f32, 0.0f32, 0.4f32), (1.9, -1.4, 1.9), (2.8, 0.9, -0.7)] {
        let c = p + vec3(dx, 0.42, dz);
        let d = vec3(ang.cos(), 0.0, ang.sin());
        pool(mb, vec3(c.x, p.y, c.z), 0.75, 0.35);
        mb.lathe(c - d * 1.1, d, &body, 26, &|k, _| if k == 5 { worn } else { brass }, 0.12);
        mb.lathe(c + d * 1.1, d, &[(0.0, 0.2), (0.015, 0.2)], 18, &|_, _| rgb(22, 16, 10), 0.0);
        mb.lathe(c - d * 1.12, -d, &[(0.0, 0.17), (0.03, 0.15)], 16, &|_, _| copper, 0.15);
    }
    // one live round standing on its base
    let s = p + vec3(0.6, 0.02, 1.9);
    pool(mb, s, 0.7, 0.4);
    mb.lathe(s, Vec3::Y, &body, 26, &|k, _| if k == 5 { worn } else { brass }, 0.12);
    mb.lathe(s + vec3(0.0, 2.2, 0.0), Vec3::Y, &[(0.0, 0.23), (0.3, 0.225), (0.6, 0.17), (0.82, 0.09), (0.92, 0.02)], 26, &|_, _| copper, 0.14);
}

fn drafting(mb: &mut Mb, p: Vec3) {
    // hexagonal pencil with a banded ferrule
    let a = p + vec3(-2.6, 0.22, 2.2);
    let b = p + vec3(2.0, 0.22, -1.4);
    let d = (b - a).normalize();
    mb.soft_shadow((a + b) * 0.5 - vec3(0.0, 0.2, 0.0), d, vec3(-d.z, 0.0, d.x), 2.9, 0.12, 0.3, 0.4);
    mb.cyl(a, b, 0.2, 0.2, 6, tint(rgb(234, 178, 34), p), 0.05);
    mb.cyl(b, b + d * 0.62, 0.2, 0.065, 12, tint(rgb(216, 172, 122), p), 0.02);
    mb.cyl(b + d * 0.62, b + d * 0.86, 0.065, 0.004, 10, rgb(34, 32, 36), 0.05);
    mb.cyl(a - d * 0.34, a, 0.215, 0.215, 18, tint(rgb(190, 194, 200), p), 0.12);
    for k in [0.06f32, 0.17, 0.28] {
        mb.cyl(a - d * k, a - d * (k - 0.035), 0.228, 0.228, 18, tint(rgb(130, 136, 146), p), 0.05);
    }
    mb.cyl(a - d * 0.78, a - d * 0.34, 0.2, 0.2, 18, tint(rgb(204, 96, 100), p), 0.02);
    mb.blob(a - d * 0.78, 0.19, tint(rgb(204, 96, 100), p));
    // brass dividers lying open
    let brass = tint(rgb(198, 158, 74), p);
    let steel = tint(rgb(182, 188, 200), p);
    let hinge = p + vec3(0.6, 0.24, -4.2);
    for tip in [p + vec3(-3.4, 0.08, -2.6), p + vec3(-1.4, 0.08, -1.4)] {
        let mid = hinge.lerp(tip, 0.66);
        mb.cyl(hinge, mid, 0.17, 0.12, 14, brass, 0.1);
        mb.cyl(mid, tip, 0.085, 0.006, 10, steel, 0.15);
        mb.blob(mid, 0.14, brass);
    }
    mb.lathe(hinge - vec3(0.0, 0.2, 0.0), Vec3::Y, &[(0.0, 0.44), (0.36, 0.46), (0.46, 0.3), (0.5, 0.1)], 28, &|_, _| brass, 0.15);
    mb.cyl(hinge + vec3(0.0, 0.3, 0.0), hinge + vec3(0.8, 0.34, -0.85), 0.1, 0.1, 12, brass, 0.12);
    // parallel rule
    let wood = tint(rgb(96, 58, 30), p);
    for (z, off) in [(4.2f32, 0.0f32), (5.2, 0.55)] {
        mb.cuboid(p + vec3(-1.0 + off, 0.12, z), vec3(2.9, 0.11, 0.34), wood);
        mb.cuboid(p + vec3(-1.0 + off, 0.245, z + 0.3), vec3(2.9, 0.012, 0.04), brass);
        for k in 0..24 {
            mb.cuboid(p + vec3(-3.7 + off + k as f32 * 0.235, 0.238, z - 0.22), vec3(0.012, 0.006, if k % 4 == 0 { 0.11 } else { 0.06 }), tint(rgb(226, 206, 160), p));
        }
    }
    for x in [-2.6f32, 0.9] {
        mb.cyl(p + vec3(x, 0.27, 4.2), p + vec3(x + 0.55, 0.27, 5.2), 0.09, 0.09, 8, brass, 0.12);
        for q in [p + vec3(x, 0.27, 4.2), p + vec3(x + 0.55, 0.27, 5.2)] {
            mb.blob(q, 0.15, brass);
        }
    }
}

fn binoculars(mb: &mut Mb, p: Vec3) {
    pool(mb, p, 2.9, 0.42);
    let body = tint(rgb(44, 46, 42), p);
    let leather = tint(rgb(30, 28, 26), p);
    let brass = tint(rgb(168, 136, 72), p);
    for sx in [-1.18f32, 1.18] {
        let c = p + vec3(sx, 1.06, 0.0);
        mb.lathe(c - Vec3::Z * 2.35, Vec3::Z, &[(0.0, 0.52), (0.06, 0.66), (0.34, 0.68), (0.4, 0.5), (0.7, 0.52), (0.95, 0.86), (2.6, 0.92), (2.75, 0.82), (3.0, 1.0), (4.3, 1.04), (4.42, 0.94)], 34, &|k, _| match k {
            0 | 1 | 5 => leather,
            3 | 7 => brass,
            _ => body,
        }, 0.05);
        for z in [-1.2f32, -0.85, -0.5, -0.15] {
            torus(mb, c + Vec3::Z * z, Vec3::Z, 0.91, 0.035, 0.0, TAU, body);
        }
        torus(mb, c + Vec3::Z * 2.08, Vec3::Z, 0.94, 0.07, 0.0, TAU, brass);
        mb.lathe(c + Vec3::Z * 2.0, Vec3::Z, &[(0.0, 0.9), (0.06, 0.62), (0.09, 0.3)], 32, &|_, _| rgb(28, 62, 92), 0.18);
        mb.puff(c + vec3(-0.28, 0.3, 2.14), Vec3::X, Vec3::Y, 0.34, Color::new(0.8, 0.92, 1.0, 0.6));
        mb.puff(c + vec3(0.25, -0.22, 2.13), Vec3::X, Vec3::Y, 0.2, Color::new(0.7, 0.5, 1.0, 0.35));
    }
    for z in [-0.45f32, 0.85] {
        mb.cuboid(p + vec3(0.0, 1.25, z), vec3(0.4, 0.15, 0.26), body);
    }
    mb.cyl(p + vec3(0.0, 1.6, -1.0), p + vec3(0.0, 1.6, 1.15), 0.17, 0.17, 18, brass, 0.1);
    for k in 0..18 {
        let a = k as f32 / 18.0 * TAU;
        let o = vec3(a.cos() * 0.34, 1.6 + a.sin() * 0.34, 0.0);
        mb.cyl(p + o + Vec3::Z * -0.3, p + o + Vec3::Z * 0.2, 0.045, 0.045, 5, leather, 0.0);
    }
    // neck strap looping across the chart
    let strap = tint(rgb(104, 66, 36), p);
    let q = |s: f32| p + vec3(-1.9 + 3.8 * s + (s * PI).sin() * (s * 7.0).sin() * 0.9, 0.12 + (1.0 - (s * PI).sin()).powi(3) * 0.9, -1.0 - (s * PI).sin() * 3.6);
    for k in 0..30 {
        let (a, b) = (q(k as f32 / 30.0), q((k + 1) as f32 / 30.0));
        let d = (b - a).normalize_or_zero();
        let side = vec3(-d.z, 0.0, d.x).normalize_or_zero() * 0.2;
        mb.quad([a - side, a + side, b + side, b - side], strap, 0.03);
    }
}

fn magnifier(mb: &mut Mb, p: Vec3) {
    pool(mb, p, 1.9, 0.3);
    let brass = tint(rgb(194, 152, 70), p);
    let wood = tint(rgb(88, 46, 24), p);
    let c = p + vec3(0.0, 0.3, 0.0);
    torus(mb, c, Vec3::Y, 1.75, 0.17, 0.0, TAU, brass);
    torus(mb, c + vec3(0.0, 0.13, 0.0), Vec3::Y, 1.62, 0.055, 0.0, TAU, tint(rgb(236, 204, 124), p));
    mb.disc(c, 1.65, 44, Color::new(0.72, 0.86, 0.95, 0.16));
    mb.puff(c + vec3(0.55, 0.12, 0.5), Vec3::X, Vec3::Z, 0.6, Color::new(1.0, 1.0, 1.0, 0.18));
    let d = vec3(0.82, 0.0, 0.57);
    mb.cyl(c + d * 1.85, c + d * 2.4, 0.22, 0.22, 18, brass, 0.1);
    mb.lathe(c + d * 2.4, d, &[(0.0, 0.2), (0.3, 0.3), (1.4, 0.36), (2.2, 0.28), (2.35, 0.34), (2.55, 0.18)], 24, &|k, _| if k >= 3 { brass } else { wood }, 0.08);
}

fn pocket_watch(mb: &mut Mb, p: Vec3, t: f32) {
    pool(mb, p, 1.6, 0.42);
    let gold = tint(rgb(214, 174, 82), p);
    let ink = tint(rgb(30, 26, 24), p);
    mb.lathe(p, Vec3::Y, &[(0.0, 1.3), (0.12, 1.48), (0.36, 1.5), (0.5, 1.36), (0.46, 1.24)], 40, &|_, _| gold, 0.12);
    let f = p + vec3(0.0, 0.47, 0.0);
    mb.disc(f, 1.25, 40, tint(rgb(244, 240, 228), p));
    for k in 0..60 {
        let a = k as f32 / 60.0 * TAU;
        let d = vec3(a.sin(), 0.0, -a.cos());
        let (long, w) = if k % 5 == 0 { (0.22, 0.03) } else { (0.07, 0.011) };
        mb.cyl(f + d * (1.14 - long) + Vec3::Y * 0.012, f + d * 1.14 + Vec3::Y * 0.012, w, w, 4, ink, 0.0);
    }
    for (a, len, w, col) in [(5.25f32, 0.62f32, 0.05f32, ink), (1.05 + t * 0.0105, 0.95, 0.035, ink), (t.floor() * TAU / 60.0, 1.02, 0.016, tint(rgb(190, 40, 30), p))] {
        let d = vec3(a.sin(), 0.0, -a.cos());
        mb.cyl(f - d * 0.15 + Vec3::Y * 0.07, f + d * len + Vec3::Y * 0.07, w, w * 0.4, 6, col, 0.0);
    }
    mb.blob(f + Vec3::Y * 0.08, 0.085, gold);
    mb.puff(f + vec3(-0.45, 0.14, -0.4), Vec3::X, Vec3::Z, 0.55, Color::new(1.0, 1.0, 1.0, 0.16));
    mb.cyl(p + vec3(0.0, 0.25, -1.48), p + vec3(0.0, 0.25, -1.85), 0.15, 0.15, 14, gold, 0.1);
    torus(mb, p + vec3(0.0, 0.25, -2.15), Vec3::Y, 0.32, 0.075, 0.0, TAU, gold);
    for k in 0..16 {
        let s = k as f32 / 15.0;
        torus(mb, p + vec3(s * 2.3 + (s * 7.0).sin() * 0.3, 0.1, -2.5 - s * 1.8), if k % 2 == 0 { Vec3::Y } else { vec3(0.5, 0.6, 0.4) }, 0.13, 0.035, 0.0, TAU, gold);
    }
}

/// A sheet of orders with a sealed envelope lying across it.
fn orders(mb: &mut Mb, p: Vec3) {
    let sheet = |mb: &mut Mb, c: Vec3, ang: f32, hw: f32, hh: f32, col: Color| -> (Vec3, Vec3) {
        let a = vec3(ang.cos(), 0.0, ang.sin());
        let b = vec3(-a.z, 0.0, a.x);
        mb.soft_shadow(c - vec3(0.0, 0.02, 0.0), a, b, hw, hh, 0.3, 0.35);
        mb.quad([c - a * hw - b * hh, c + a * hw - b * hh, c + a * hw + b * hh, c - a * hw + b * hh], col, 0.08);
        (a, b)
    };
    let paper = tint(rgb(226, 216, 188), p);
    let c = p + vec3(0.0, 0.09, 0.0);
    let (a, b) = sheet(mb, c, -0.18, 2.0, 2.7, paper);
    for k in 0..17 {
        let z = -2.2 + k as f32 * 0.26;
        let len = if k % 6 == 5 { 1.4 } else { 3.2 - ((k * 5) % 7) as f32 * 0.09 };
        let q = c + b * z + Vec3::Y * 0.012;
        mb.cyl(q - a * 1.62, q - a * (1.62 - len), 0.026, 0.026, 4, tint(rgb(96, 84, 66), p), 0.0);
    }
    let e = p + vec3(0.9, 0.2, 2.6);
    let (a, b) = sheet(mb, e, 0.32, 1.75, 1.15, tint(rgb(206, 186, 142), p));
    let top = e + Vec3::Y * 0.015;
    for s in [-1.0f32, 1.0] {
        mb.cyl(top + a * (1.72 * s) - b * 1.12, top + b * 0.12, 0.022, 0.022, 4, tint(rgb(150, 128, 88), p), 0.0);
    }
    let seal = tint(rgb(150, 28, 28), p);
    mb.lathe(top + b * 0.14, Vec3::Y, &[(0.0, 0.42), (0.1, 0.39), (0.13, 0.28), (0.1, 0.22)], 22, &|_, _| seal, 0.12);
    torus(mb, top + b * 0.14 + Vec3::Y * 0.13, Vec3::Y, 0.13, 0.025, 0.0, TAU, tint(rgb(196, 70, 62), p));
}

/// Darkened corners drawn over the finished 3D picture.
pub fn vignette(w: f32, h: f32) {
    let (nx, ny) = (16usize, 12usize);
    let mut vertices = Vec::with_capacity((nx + 1) * (ny + 1));
    let mut indices: Vec<u16> = Vec::with_capacity(nx * ny * 6);
    for j in 0..=ny {
        for i in 0..=nx {
            let (u, v) = (i as f32 / nx as f32, j as f32 / ny as f32);
            let d = ((u - 0.5).powi(2) + (v - 0.5).powi(2)).sqrt() / 0.707;
            let al = ((d - 0.45) / 0.55).clamp(0.0, 1.0).powf(1.4) * 0.72;
            vertices.push(Vertex::new(u * w, v * h, 0.0, 0.0, 0.0, Color::new(0.0, 0.01, 0.03, al)));
        }
    }
    for j in 0..ny {
        for i in 0..nx {
            let a = (j * (nx + 1) + i) as u16;
            let b = a + nx as u16 + 1;
            indices.extend_from_slice(&[a, a + 1, b + 1, a, b + 1, b]);
        }
    }
    draw_mesh(&Mesh { vertices, indices, texture: None });
}

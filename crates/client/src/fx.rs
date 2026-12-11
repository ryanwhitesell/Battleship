//! GPU effects: per-pixel water and noise-driven fire and smoke.

use macroquad::miniquad::{BlendFactor, BlendState, BlendValue, Equation};
use macroquad::prelude::*;

const VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
attribute vec4 normal;
varying highp vec2 uv;
varying highp vec3 wp;
varying lowp vec4 color;
uniform mat4 Model;
uniform mat4 Projection;
void main() {
    gl_Position = Projection * Model * vec4(position, 1.0);
    uv = texcoord;
    wp = position;
    color = color0 / 255.0;
}
"#;

const NOISE: &str = r#"#version 100
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
varying highp vec2 uv;
varying highp vec3 wp;
varying lowp vec4 color;
uniform float Time;
float hash(vec2 p) {
    p = fract(p * vec2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return fract(p.x * p.y);
}
float noise(vec2 p) {
    vec2 i = floor(p);
    vec2 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), f.x), mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), f.x), f.y);
}
float fbm(vec2 p) {
    float s = 0.0;
    float a = 0.5;
    for (int i = 0; i < 5; i++) {
        s += a * noise(p);
        p = p * 2.03 + vec2(7.1, 3.7);
        a *= 0.5;
    }
    return s;
}
"#;

const WATER: &str = r#"
uniform vec3 AxU;
uniform vec3 AxV;
uniform vec3 AxN;
uniform vec3 CamPos;
uniform vec3 LightDir;
uniform vec3 Deep;
uniform vec3 Shallow;
uniform vec3 SkyLo;
uniform vec3 SkyHi;
uniform vec3 SunCol;
uniform vec3 FogCol;
uniform vec3 Focus;
uniform float Sea;
uniform float Grid;
uniform float Squares;
uniform vec3 GridCol;
uniform vec2 BoardA;
uniform vec2 BoardB;
uniform float Pixel;

// light from an overhead projector: a crisp core and a soft bleed along every cell line
float projected(vec2 l) {
    float inside = step(-0.03, l.x) * step(l.x, Squares + 0.03) * step(-0.03, l.y) * step(l.y, Squares + 0.03);
    vec2 q = abs(fract(l + 0.5) - 0.5);
    float d = min(q.x, q.y);
    float core = 1.0 - smoothstep(0.008, 0.03, d);
    float bleed = exp(-d * 17.0) * 0.3;
    float node = exp(-length(q) * 15.0) * 0.45;
    return (core * 0.78 + bleed + node) * inside;
}

// sharp-crested directional waves with domain drag: x = height, yz = slope
vec3 waves(vec2 p) {
    float a = 1.0;
    float f = 1.15;
    float s = 1.25;
    float ang = 0.6;
    float h = 0.0;
    float sum = 0.0;
    vec2 g = vec2(0.0);
    p += vec2(noise(p * 0.37 + Time * 0.09), noise(p * 0.37 + 17.0 - Time * 0.07)) * 2.7;
    p += vec2(noise(p * 0.9 - Time * 0.21), noise(p * 0.9 + 31.0 + Time * 0.17)) * 0.8;
    for (int i = 0; i < 17; i++) {
        vec2 d = vec2(cos(ang), sin(ang));
        float ph = dot(d, p) * f + Time * s * 0.9;
        float w = exp(sin(ph) - 1.0);
        float dw = w * cos(ph);
        h += w * a;
        g += d * dw * a * f;
        sum += a;
        p -= d * dw * a * 0.22;
        a *= 0.83;
        f *= 1.18;
        s *= 1.07;
        ang += 2.4 + 0.13 * float(i);
    }
    return vec3(h / sum, g / sum);
}

// a clear, shallow tray: calm water, sharp grid and bevelled sockets, anti-aliased to the pixel
vec3 tray(vec3 w) {
    float h = w.x;
    float aa = clamp(length(CamPos - wp) * Pixel, 0.002, 0.08);
    vec2 g = w.yz * 0.3;
    vec2 q = uv * 4.0 + vec2(Time * 0.4, -Time * 0.3);
    float n0 = noise(q);
    g += vec2(noise(q + vec2(0.2, 0.0)) - n0, noise(q + vec2(0.0, 0.2)) - n0) * 0.45;
    float sw = uv.x * 0.62 + uv.y * 0.36 - Time * 0.95;
    g += vec2(0.62, 0.36) * cos(sw) * 0.16;

    vec3 N = normalize(AxN - (AxU * g.x + AxV * g.y) * 0.4);
    vec3 V = normalize(CamPos - wp);
    float fres = 0.03 + 0.97 * pow(1.0 - max(dot(N, V), 0.0), 5.0);
    vec3 R = reflect(-V, N);

    // body: deeper in the middle, clearer toward the walls, squares faintly chequered
    float middle = 1.0 - length(uv / Squares - 0.5) * 1.35;
    float patchy = fbm(uv * 0.35 + vec2(Time * 0.02, 3.0));
    vec3 col = mix(Shallow * 0.62, Deep * 1.25, clamp(middle * 0.8 + (patchy - 0.5) * 0.7, 0.0, 1.0));
    col *= 0.86 + 0.24 * max(dot(N, LightDir), 0.0) + (h - 0.45) * 0.16;
    col *= 1.0 + 0.09 * (mod(floor(uv.x) + floor(uv.y), 2.0) - 0.5);

    // fine caustic web, two scales drifting against each other
    float c1 = noise(uv * 2.6 + g * 0.5 + vec2(Time * 0.26, Time * 0.1));
    float c2 = noise(uv * 2.6 - g * 0.3 + vec2(5.0 - Time * 0.19, 2.0 + Time * 0.15));
    float c3 = noise(uv * 5.1 + g * 0.4 + vec2(-Time * 0.31, 9.0));
    float web = pow(max(1.0 - abs(c1 - c2) * 3.2, 0.0), 12.0) + 0.45 * pow(max(1.0 - abs(c2 - c3) * 3.2, 0.0), 14.0);
    col += Shallow * web * 0.2;

    // sky sheen and small, tight glints
    float cloud = fbm(vec2(dot(R, AxU), dot(R, AxV)) * 2.3 + vec2(Time * 0.02, 0.0));
    col = mix(col, mix(SkyLo, SkyHi, smoothstep(0.4, 0.75, cloud)), clamp(fres * 1.2 + 0.03, 0.0, 0.5));
    float rl = max(dot(R, LightDir), 0.0);
    col += SunCol * (pow(rl, 600.0) * 0.7 + pow(rl, 60.0) * 0.06);

    // the walls shade the water at the edges
    float e = min(min(uv.x, Squares - uv.x), min(uv.y, Squares - uv.y));
    col *= mix(0.55, 1.0, smoothstep(0.0, 0.55, e));

    // sockets seen through the water: drop shadow, bevelled rim lit from the upper left, dark bore
    vec2 b = uv + g * 0.008;
    vec2 c = fract(b) - 0.5;
    float r = length(c);
    float facing = dot(c / max(r, 0.001), vec2(-0.6, -0.8));
    float shade = 1.0 - smoothstep(0.15, 0.27, length(c - vec2(0.035, 0.05)));
    col *= 1.0 - 0.35 * shade;
    float outer = 1.0 - smoothstep(0.19 - aa, 0.19 + aa, r);
    float inner = 1.0 - smoothstep(0.128 - aa, 0.128 + aa, r);
    col = mix(col, mix(vec3(0.05, 0.2, 0.25), vec3(0.62, 0.9, 0.92), 0.5 + 0.5 * facing), (outer - inner) * 0.8);
    float bore = mix(0.0, 1.0, smoothstep(-0.2, 1.0, -facing)) * smoothstep(0.05, 0.128, r);
    col = mix(col, vec3(0.004, 0.022, 0.036) + vec3(0.05, 0.16, 0.18) * bore, inner * 0.94);

    // projected grid: a hairline core that never drops below a pixel, with a gentle bloom
    vec2 l = abs(fract(uv + g * 0.012 + 0.5) - 0.5);
    float d = min(l.x, l.y);
    float core = 1.0 - smoothstep(0.011 - aa * 0.6, 0.011 + aa * 0.6, d);
    float lit = core * 0.82 + exp(-d * 26.0) * 0.2 + exp(-length(l) * 17.0) * 0.4;
    float scan = 0.93 + 0.07 * sin((uv.x + uv.y) * 5.0 - Time * 2.2);
    col += GridCol * lit * scan * Grid * 1.1;
    return col;
}

void main() {
    vec3 w = waves(uv);
    if (Sea < 0.5) {
        gl_FragColor = vec4(tray(w), 1.0);
        return;
    }
    float h = w.x;
    float dist = length(wp.xz - Focus.xz);
    float calm = mix(1.0, 1.0 / (1.0 + dist * 0.035), Sea);
    vec2 g = w.yz * calm;
    // fine capillary ripples
    vec2 q = uv * 5.5 + vec2(Time * 0.55, -Time * 0.4);
    float n0 = noise(q);
    g += vec2(noise(q + vec2(0.18, 0.0)) - n0, noise(q + vec2(0.0, 0.18)) - n0) * 1.1 * calm;

    // broken breakers: two families of ridges on different headings, bent hard and alive only in patches
    vec2 run = vec2(0.8, 0.6);
    vec2 run2 = vec2(-0.38, 0.92);
    float bend = fbm(uv * 0.43 + vec2(Time * 0.12, 4.0));
    float bend2 = fbm(uv * 0.6 + vec2(11.0, -Time * 0.15));
    float march = fract(dot(uv, run) * 0.17 - Time * 0.17 + bend * 2.6);
    float march2 = fract(dot(uv, run2) * 0.27 - Time * 0.23 + bend2 * 2.9);
    float gate = smoothstep(0.38, 0.68, fbm(uv * 0.34 - vec2(Time * 0.2, 2.0)));
    float gate2 = smoothstep(0.46, 0.74, fbm(uv * 0.46 + vec2(7.0, Time * 0.23)));
    float ridge1 = exp(-pow((march - 0.5) * 8.0, 2.0)) * gate;
    float ridge2 = exp(-pow((march2 - 0.5) * 9.5, 2.0)) * gate2;
    float ridge = max(ridge1, ridge2);
    g -= (run * ridge1 * (march - 0.5) + run2 * ridge2 * (march2 - 0.5)) * 5.0 * calm;

    g *= 0.8;
    // the long swell, lit as broad faces and troughs
    float sw1 = uv.x * 0.62 + uv.y * 0.36 - Time * 0.95 + (noise(uv * 0.14) - 0.5) * 3.0;
    float sw2 = uv.x * -0.28 + uv.y * 0.55 - Time * 0.7 + 2.1;
    g += (vec2(0.62, 0.36) * cos(sw1) * 0.62 + vec2(-0.28, 0.55) * cos(sw2) * 0.44) * calm;
    h = clamp(h + sin(sw1) * 0.1 + sin(sw2) * 0.06, 0.0, 1.0);

    vec3 N = normalize(AxN - (AxU * g.x + AxV * g.y) * 0.5);
    vec3 V = normalize(CamPos - wp);
    float ndv = max(dot(N, V), 0.0);
    float fres = 0.035 + 0.965 * pow(1.0 - ndv, 5.0);
    vec3 R = reflect(-V, N);

    // body colour: deep water with slow patches, light scattering up through the crests
    float patchy = fbm(uv * 0.28 + vec2(Time * 0.015, 3.0));
    vec3 body = mix(Deep, Shallow, clamp(smoothstep(0.34, 0.74, h) * 0.75 + (patchy - 0.45) * 0.9, 0.0, 1.0));
    body *= 0.72 + 0.5 * max(dot(N, LightDir), 0.0);

    // reflected sky: soft broken cloud shapes
    vec2 rp = vec2(dot(R, AxU), dot(R, AxV)) * 2.3;
    float cloud = fbm(rp + vec2(Time * 0.025, 0.0) + uv * 0.04);
    vec3 sky = mix(SkyLo, SkyHi, smoothstep(0.38, 0.76, cloud) * (1.0 - 0.45 * Sea));
    vec3 col = mix(body, sky, clamp(fres * 1.5 + 0.07 + (cloud - 0.5) * 0.22, 0.0, 1.0));

    // sun/lamp glitter
    float rl = max(dot(R, LightDir), 0.0);
    col += SunCol * (pow(rl, 340.0) * 1.15 + pow(rl, 80.0) * 0.14 + pow(rl, 12.0) * 0.04);

    // caustic web in the shallow tray
    float c1 = noise(uv * 2.3 + g * 0.35 + vec2(Time * 0.31, Time * 0.12));
    float c2 = noise(uv * 2.3 - g * 0.2 + vec2(5.0 - Time * 0.22, 2.0 + Time * 0.17));
    float caus = pow(max(1.0 - abs(c1 - c2) * 2.4, 0.0), 7.0);
    col += Shallow * caus * 0.34 * (1.0 - Sea * 0.75);

    // foam on the steepest crests
    float fn1 = fbm(uv * 4.2 + g * 0.6 + vec2(Time * 0.2, 0.0));
    float foam = smoothstep(0.58, 0.8, h) * smoothstep(0.55, 0.75, fn1);

    // white caps: torn foam on the breakers, short crests flicking between them, spray on the heaving swells
    vec2 along = vec2(dot(uv, run), dot(uv, vec2(-run.y, run.x)));
    vec2 torn = vec2(fbm(uv * 1.7 + Time * 0.21), fbm(uv * 1.7 + 9.0 - Time * 0.18)) - 0.47;
    float lace = fbm(uv * 4.6 + torn * 4.5 + vec2(-Time * 1.1, Time * 0.35));
    float breaker = ridge * smoothstep(0.46, 0.7, lace) * 0.7;
    float flick = noise(uv * 1.5 + torn * 2.0 + vec2(-Time * 1.05, Time * 0.4));
    float cap = smoothstep(0.82, 1.02, flick * 0.65 + h * 0.52) * smoothstep(0.46, 0.68, lace);
    foam = max(foam, clamp(max(breaker * 1.4, cap), 0.0, 1.0) * mix(1.0, calm, 0.6));
    foam = max(foam, smoothstep(0.17, 0.4, wp.y) * smoothstep(0.34, 0.66, fbm(uv * 3.4 + vec2(Time * 0.5, -Time * 0.3))));
    col = mix(col, vec3(0.9, 0.95, 0.97) * (0.82 + 0.3 * lace), clamp(foam * mix(0.34, 0.8, Sea), 0.0, 0.85));

    col = mix(col, FogCol, smoothstep(24.0, 112.0, dist));
    // the targeting grid, projected: it rides the swell, bends with every ripple and flickers faintly
    vec2 skew = g * 0.034;
    float cells = Squares / 10.0;
    float lit = max(projected((uv - BoardA) * cells + skew), projected((uv - BoardB) * cells + skew));
    float scan = 0.9 + 0.1 * sin((uv.x + uv.y) * 5.0 - Time * 2.2);
    float catch_light = 0.72 + 0.5 * h + foam * 0.5;
    col += GridCol * lit * scan * catch_light * Grid;
    gl_FragColor = vec4(col, 1.0);
}
"#;

// Output is premultiplied: hot flame adds light, smoke occludes.
const FIRE: &str = r#"
void main() {
    float seed = color.r * 41.0;
    if (color.g < 0.2) {
        // a tongue of flame: warped noise eats into a soft body so scraps tear away as they climb
        vec2 p = uv;
        vec2 q = vec2(p.x * 2.4 + seed, p.y * 2.1 - Time * 2.05);
        vec2 warp = vec2(fbm(q + vec2(0.0, Time * 0.55)), fbm(q * 1.2 + vec2(5.2, -Time * 0.85))) - 0.47;
        float n = fbm(q * 1.45 + warp * 2.3);
        float n2 = fbm(vec2(p.x * 7.5 - seed, p.y * 5.0 - Time * 4.7) + warp * 3.2);
        float x = (p.x - 0.5) * 2.0 + warp.x * 1.75 * (0.22 + p.y) + sin(Time * 2.9 + seed + p.y * 4.2) * 0.13 * p.y;
        float width = mix(0.82, 0.1, pow(p.y, 0.7));
        float body = 1.0 - smoothstep(width * 0.12, width, abs(x));
        float d = body * 1.3 - p.y * 0.34 - (1.0 - n) * (0.34 + p.y * 1.15) - (0.5 - n2) * 0.62;
        d = clamp(d * 1.85, 0.0, 1.0) * smoothstep(0.0, 0.08, p.y) * (1.0 - smoothstep(0.8, 1.0, p.y)) * (1.0 - smoothstep(0.82, 1.0, abs(p.x - 0.5) * 2.0));
        float temp = clamp(d * 0.82 + (n2 - 0.5) * 0.75 - p.y * 0.5 + 0.07, 0.0, 1.0);
        vec3 c = mix(vec3(0.2, 0.012, 0.0), vec3(0.78, 0.115, 0.0), smoothstep(0.12, 0.36, temp));
        c = mix(c, vec3(1.0, 0.43, 0.015), smoothstep(0.36, 0.58, temp));
        c = mix(c, vec3(1.0, 0.76, 0.19), smoothstep(0.58, 0.79, temp));
        c = mix(c, vec3(1.0, 0.96, 0.8), smoothstep(0.82, 1.0, temp));
        float al = smoothstep(0.0, 0.5, d) * color.a;
        gl_FragColor = vec4(c * al * (0.98 + temp * 0.3), al * (0.92 - 0.5 * temp));
    } else if (color.g < 0.5) {
        // rolling fireball lobe: color.b runs from white-hot to soot
        vec2 p = uv - 0.5;
        float k = color.b;
        float r = length(p) * 2.0;
        float n = fbm(p * 4.2 + vec2(seed, k * 1.7 - Time * 0.75));
        float n2 = fbm(p * 9.5 - vec2(seed, k * 3.1));
        float d = 1.0 - smoothstep(0.42, 0.98, r + (n - 0.47) * 1.15 + (n2 - 0.47) * 0.55);
        float temp = clamp(1.12 - k * 1.25 + (n2 - 0.47) * 1.9 + (n - 0.5) * 0.7 - r * 0.42, 0.0, 1.0);
        vec3 c = mix(vec3(0.075, 0.055, 0.048), vec3(0.5, 0.055, 0.0), smoothstep(0.08, 0.3, temp));
        c = mix(c, vec3(1.0, 0.36, 0.015), smoothstep(0.3, 0.55, temp));
        c = mix(c, vec3(1.0, 0.74, 0.14), smoothstep(0.55, 0.77, temp));
        c = mix(c, vec3(1.0, 0.97, 0.82), smoothstep(0.8, 0.98, temp));
        float al = d * color.a;
        float hot = smoothstep(0.3, 0.85, temp);
        gl_FragColor = vec4(c * al * (1.0 + hot * 0.45), al * (1.0 - 0.6 * hot));
    } else if (color.g < 0.85) {
        // a column of thrown water that climbs, tears apart and falls
        vec2 p = uv;
        float k = color.b;
        float n = fbm(vec2(p.x * 5.0 + seed, p.y * 4.0 - k * 3.4));
        float n2 = fbm(vec2(p.x * 13.0 - seed, p.y * 11.0 - k * 6.0));
        float reach = pow(max(sin(min(k * 1.08 + 0.04, 1.0) * 3.14159), 0.0), 0.65);
        float x = (p.x - 0.5) * 2.0 + (n - 0.47) * 0.75 * (0.3 + p.y);
        float width = 0.16 + 0.55 * pow(1.0 - p.y, 2.2) + 0.2 * smoothstep(0.35, 0.9, p.y / max(reach, 0.05));
        float body = 1.0 - smoothstep(width * 0.45, width, abs(x));
        float top = 1.0 - smoothstep(reach * 0.62, reach, p.y + (0.5 - n2) * 0.55);
        float torn = smoothstep(0.22, 0.62, n2 * 0.7 + n * 0.5 - k * 0.45 + 0.12);
        float al = clamp(body * top * torn * 1.5, 0.0, 1.0) * color.a * smoothstep(0.0, 0.05, p.y);
        vec3 c = mix(vec3(0.42, 0.62, 0.74), vec3(0.97, 0.99, 1.0), smoothstep(0.3, 0.72, n2 + p.y * 0.18));
        gl_FragColor = vec4(c * al, al * 0.92);
    } else {
        vec2 p = uv;
        float n = fbm(p * 3.1 + vec2(seed, -Time * 0.35));
        float n2 = fbm(p * 5.7 + vec2(-seed, -Time * 0.55));
        float r = length(p - 0.5) * 2.0;
        float d = (1.0 - smoothstep(0.1, 0.98, r + (n - 0.48) * 1.5)) * (0.45 + n2) * color.a;
        d = clamp(d, 0.0, 0.95);
        vec3 c = mix(vec3(0.035, 0.03, 0.03), vec3(0.3, 0.28, 0.27), smoothstep(0.3, 0.75, n2 + (p.y - 0.5) * 0.35));
        c += vec3(0.85, 0.28, 0.03) * color.b * (1.0 - smoothstep(0.1, 0.75, p.y)) * (0.4 + n);
        gl_FragColor = vec4(c * d, d);
    }
}
"#;

const GLASS: &str = r#"#version 100
varying lowp vec4 color;
void main() {
    gl_FragColor = color;
}
"#;

#[cfg(target_arch = "wasm32")]
extern "C" {
    fn bs_depth_mask(on: i32);
}

#[cfg(not(target_arch = "wasm32"))]
unsafe fn bs_depth_mask(_on: i32) {}

/// Runs `draw` depth tested but without writing depth. Queued geometry is pushed to the GPU
/// either side so the mask applies to exactly these draws.
fn without_depth_writes(draw: impl FnOnce()) {
    // SAFETY: called from the render thread, between complete draw calls.
    unsafe {
        get_internal_gl().flush();
        bs_depth_mask(0);
    }
    draw();
    unsafe {
        get_internal_gl().flush();
        bs_depth_mask(1);
    }
}

pub struct Shaders {
    water: Material,
    fire: Material,
    see_through: Material,
}

fn pipeline(blend: Option<BlendState>, depth_write: bool) -> PipelineParams {
    PipelineParams { depth_test: Comparison::LessOrEqual, depth_write, color_blend: blend, ..Default::default() }
}

impl Shaders {
    pub fn new() -> Self {
        let v3 = |n: &str| UniformDesc::new(n, UniformType::Float3);
        let f1 = |n: &str| UniformDesc::new(n, UniformType::Float1);
        let water_src = format!("{NOISE}{WATER}");
        let water = load_material(
            ShaderSource::Glsl { vertex: VERTEX, fragment: &water_src },
            MaterialParams {
                pipeline_params: pipeline(None, true),
                uniforms: vec![f1("Time"), f1("Sea"), f1("Grid"), f1("Squares"), f1("Pixel"), v3("GridCol"), UniformDesc::new("BoardA", UniformType::Float2), UniformDesc::new("BoardB", UniformType::Float2), v3("AxU"), v3("AxV"), v3("AxN"), v3("CamPos"), v3("LightDir"), v3("Deep"), v3("Shallow"), v3("SkyLo"), v3("SkyHi"), v3("SunCol"), v3("FogCol"), v3("Focus")],
                textures: vec![],
            },
        )
        .expect("water shader");
        let fire_src = format!("{NOISE}{FIRE}");
        let premultiplied = BlendState::new(Equation::Add, BlendFactor::One, BlendFactor::OneMinusValue(BlendValue::SourceAlpha));
        let fire = load_material(
            ShaderSource::Glsl { vertex: VERTEX, fragment: &fire_src },
            MaterialParams { pipeline_params: pipeline(Some(premultiplied), true), uniforms: vec![f1("Time")], textures: vec![] },
        )
        .expect("fire shader");
        let alpha = BlendState::new(Equation::Add, BlendFactor::Value(BlendValue::SourceAlpha), BlendFactor::OneMinusValue(BlendValue::SourceAlpha));
        let see_through = load_material(
            ShaderSource::Glsl { vertex: VERTEX, fragment: GLASS },
            MaterialParams { pipeline_params: pipeline(Some(alpha), true), uniforms: vec![], textures: vec![] },
        )
        .expect("see-through shader");
        Shaders { water, fire, see_through }
    }

    /// Alpha-blended triangles that are depth tested but never occlude anything.
    pub fn glass(&self, chunks: Vec<(Vec<Vertex>, Vec<u16>)>) {
        if chunks.is_empty() {
            return;
        }
        without_depth_writes(|| {
            gl_use_material(&self.see_through);
            for (vertices, indices) in chunks {
                draw_mesh(&Mesh { vertices, indices, texture: None });
            }
            gl_use_default_material();
        });
    }
}

// ------------------------------------------------------------------ water

pub struct Water {
    pub u: Vec3,
    pub v: Vec3,
    pub n: Vec3,
    pub cam: Vec3,
    pub light: Vec3,
    pub deep: Color,
    pub shallow: Color,
    pub sky_lo: Color,
    pub sky_hi: Color,
    pub sun: Color,
    pub fog: Color,
    pub focus: Vec3,
    pub sea: bool,
    pub grid: bool,
    /// Open sea only: where the projected grids start.
    pub boards: [Vec2; 2],
    /// Squares along each side of a board.
    pub squares: f32,
    pub time: f32,
}

fn c3(c: Color) -> Vec3 {
    vec3(c.r, c.g, c.b)
}

fn vtx(p: Vec3, uv: Vec2, c: Color) -> Vertex {
    Vertex::new(p.x, p.y, p.z, uv.x, uv.y, c)
}

impl Shaders {
    fn begin_water(&self, w: &Water) {
        let m = &self.water;
        m.set_uniform("Time", w.time % 600.0);
        m.set_uniform("Sea", if w.sea { 1.0f32 } else { 0.0 });
        m.set_uniform("Grid", if w.grid { 0.58f32 } else if w.sea { 0.0 } else { 0.28 });
        m.set_uniform("GridCol", c3(crate::scheme::light()));
        m.set_uniform("Squares", w.squares);
        // the width of one screen pixel at unit distance, in board squares
        let pixel = 2.0 * (crate::world3d::FOVY * 0.5).tan() / (screen_height() * screen_dpi_scale()).max(1.0);
        m.set_uniform("Pixel", pixel * w.squares / 10.0);
        m.set_uniform("BoardA", w.boards[0]);
        m.set_uniform("BoardB", w.boards[1]);
        m.set_uniform("AxU", w.u);
        m.set_uniform("AxV", w.v);
        m.set_uniform("AxN", w.n);
        m.set_uniform("CamPos", w.cam);
        m.set_uniform("LightDir", w.light.normalize());
        m.set_uniform("Deep", c3(w.deep));
        m.set_uniform("Shallow", c3(w.shallow));
        m.set_uniform("SkyLo", c3(w.sky_lo));
        m.set_uniform("SkyHi", c3(w.sky_hi));
        m.set_uniform("SunCol", c3(w.sun));
        m.set_uniform("FogCol", c3(w.fog));
        m.set_uniform("Focus", w.focus);
        gl_use_material(m);
    }

    /// One flat pool of water. Corners go round the quad; `uv` are wave-space coordinates.
    pub fn water_quad(&self, w: &Water, p: [Vec3; 4], uv: [Vec2; 4]) {
        self.begin_water(w);
        let vertices = (0..4).map(|k| vtx(p[k], uv[k], BLACK)).collect();
        draw_mesh(&Mesh { vertices, indices: vec![0, 1, 2, 0, 2, 3], texture: None });
        gl_use_default_material();
    }

    /// A heaving 10 x 10 pool: `point` maps cell coordinates and a height onto the board, and
    /// `swell` (0..1) at each corner whitens the crests.
    pub fn water_pool(&self, w: &Water, cells: usize, point: &dyn Fn(f32, f32) -> (Vec3, f32)) {
        self.begin_water(w);
        let mut vertices: Vec<Vertex> = Vec::with_capacity(2800);
        let mut indices: Vec<u16> = Vec::with_capacity(4200);
        let step = 10.0 / cells as f32;
        for iy in 0..cells {
            for ix in 0..cells {
                let base = vertices.len() as u16;
                for (dx, dy) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                    let (x, y) = ((ix + dx) as f32 * step, (iy + dy) as f32 * step);
                    let (p, swell) = point(x, y);
                    vertices.push(vtx(p, vec2(x, y) * (w.squares / 10.0), Color::new(swell.clamp(0.0, 1.0), 0.0, 0.0, 1.0)));
                }
                indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
                if indices.len() > 4200 {
                    let mesh = Mesh { vertices: std::mem::take(&mut vertices), indices: std::mem::take(&mut indices), texture: None };
                    draw_mesh(&mesh);
                }
            }
        }
        if !indices.is_empty() {
            draw_mesh(&Mesh { vertices, indices, texture: None });
        }
        gl_use_default_material();
    }

    /// A tessellated, displaced patch of open sea: `cells` x `cells` squares from (x0, z0).
    pub fn water_grid(&self, w: &Water, x0: f32, z0: f32, step: f32, cells: usize, height: &dyn Fn(f32, f32) -> f32) {
        self.begin_water(w);
        let mut vertices: Vec<Vertex> = Vec::with_capacity(2800);
        let mut indices: Vec<u16> = Vec::with_capacity(4200);
        for iz in 0..cells {
            for ix in 0..cells {
                let base = vertices.len() as u16;
                for (dx, dz) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                    let x = x0 + (ix + dx) as f32 * step;
                    let z = z0 + (iz + dz) as f32 * step;
                    vertices.push(vtx(vec3(x, height(x, z), z), vec2(x, z), BLACK));
                }
                indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
                if indices.len() > 4200 {
                    let mesh = Mesh { vertices: std::mem::take(&mut vertices), indices: std::mem::take(&mut indices), texture: None };
                    draw_mesh(&mesh);
                }
            }
        }
        if !indices.is_empty() {
            draw_mesh(&Mesh { vertices, indices, texture: None });
        }
        gl_use_default_material();
    }
}

// ------------------------------------------------------------------ fire

/// A one-off explosion or water burst.
pub struct Blast {
    pub pos: Vec3,
    pub n: Vec3,
    pub age: f32,
    pub life: f32,
    pub seed: f32,
    pub water: bool,
}

fn rnd(seed: f32, k: f32) -> f32 {
    ((seed * 12.9898 + k * 78.233).sin() * 43758.547).abs().fract()
}

/// A burning spot: base position, noise seed and size.
pub struct Fire {
    pub pos: Vec3,
    pub seed: f32,
    pub size: f32,
}

#[derive(Default)]
struct Batch {
    v: Vec<Vertex>,
    i: Vec<u16>,
}

impl Batch {
    fn quad(&mut self, p: [Vec3; 4], c: Color) {
        let base = self.v.len() as u16;
        let uv = [vec2(0.0, 0.0), vec2(1.0, 0.0), vec2(1.0, 1.0), vec2(0.0, 1.0)];
        for k in 0..4 {
            self.v.push(vtx(p[k], uv[k], c));
        }
        self.i.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        if self.i.len() > 4200 {
            self.flush();
        }
    }

    fn flush(&mut self) {
        if !self.i.is_empty() {
            let mesh = Mesh { vertices: std::mem::take(&mut self.v), indices: std::mem::take(&mut self.i), texture: None };
            draw_mesh(&mesh);
        }
    }
}

impl Shaders {
    /// Turbulent smoke columns with licking flames in front. `right`/`up` are the camera axes.
    pub fn fires(&self, list: &[Fire], right: Vec3, up: Vec3, t: f32) {
        without_depth_writes(|| self.fire_columns(list, right, up, t));
    }

    fn fire_columns(&self, list: &[Fire], right: Vec3, up: Vec3, t: f32) {
        if list.is_empty() {
            return;
        }
        self.fire.set_uniform("Time", t % 600.0);
        gl_use_material(&self.fire);
        let mut b = Batch::default();
        let rise = (Vec3::Y * 0.7 + up * 0.55).normalize();
        let wind = vec3(0.75, 0.0, -0.35);
        for f in list {
            let s = f.size;
            // a thick, uneven column of smoke
            for k in 0..13 {
                let r1 = rnd(f.seed, k as f32);
                let ph = (t * (0.15 + r1 * 0.07) + k as f32 / 13.0 + f.seed * 0.173).fract();
                let jitter = vec3((f.seed * 3.1 + k as f32 * 2.4 + t * 0.7).sin(), 0.0, (f.seed * 1.7 + k as f32 * 4.1 + t * 0.5).cos()) * (0.1 + ph * 0.3);
                let c = f.pos + rise * (0.6 + ph * 3.3) * s + (wind * ph.powf(1.45) * 1.55 + jitter) * s;
                let half = (0.28 + ph * (0.74 + r1 * 0.42)) * s;
                let alpha = (ph / 0.09).min(1.0) * (1.0 - ph).powf(0.8);
                let glow = (1.0 - ph * 3.6).max(0.0);
                let col = Color::new((f.seed * 0.137 + k as f32 * 0.11).fract(), 1.0, glow, alpha);
                b.quad([c - right * half - up * half, c + right * half - up * half, c + right * half + up * half, c - right * half + up * half], col);
            }
        }
        for f in list {
            let s = f.size;
            let square = |b: &mut Batch, c: Vec3, half: f32, col: Color| {
                b.quad([c - right * half - up * half, c + right * half - up * half, c + right * half + up * half, c - right * half + up * half], col);
            };
            // burning gas boiling off the deck: hot and broad at the foot, cooling to soot as it climbs
            let mut lobes: Vec<(f32, Vec3, f32, f32)> = (0..20)
                .map(|k| {
                    let kf = k as f32;
                    let clock = t * (0.7 + rnd(f.seed, kf + 50.0) * 0.55) + rnd(f.seed, kf + 51.0);
                    let ph = clock.fract();
                    let life = clock.floor() % 89.0;
                    let dx = (rnd(f.seed + life, kf + 52.0) - 0.5) * 0.74;
                    let dz = (rnd(f.seed + life, kf + 53.0) - 0.5) * 0.5;
                    let curl = (ph * 5.0 + kf * 1.9 + t * 1.3).sin() * 0.13 * ph;
                    let pos = f.pos + (vec3(dx, 0.0, dz) * (1.0 - ph * 0.72) + vec3(curl + ph * ph * 0.3, 0.0, -ph * ph * 0.1)) * s + rise * (0.04 + ph.powf(1.15) * (1.15 + rnd(f.seed + life, kf + 54.0) * 0.55)) * s;
                    let half = s * (0.15 + (ph * std::f32::consts::PI).sin().max(0.0) * (0.16 + rnd(f.seed, kf + 55.0) * 0.13)) * (1.0 - ph * 0.3);
                    (ph, pos, half, rnd(f.seed, kf + 56.0) + life * 0.017)
                })
                .collect();
            // oldest first, so the white-hot young ones sit in front
            lobes.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (ph, pos, half, seed) in lobes {
                let alpha = (ph / 0.1).min(1.0) * (1.0 - ph * ph).max(0.0);
                square(&mut b, pos, half, Color::new(seed.fract(), 0.33, 0.27 + ph * 0.66, alpha));
            }
            // a few translucent licks that stretch above the boil
            for k in 0..4 {
                let kf = k as f32;
                let clock = t * (0.9 + rnd(f.seed, kf + 60.0) * 0.6) + rnd(f.seed, kf + 61.0);
                let ph = clock.fract();
                let life = clock.floor() % 83.0;
                let swell = (ph * std::f32::consts::PI).sin().max(0.0);
                let dx = (rnd(f.seed + life, kf + 62.0) - 0.5) * 0.5;
                let base = f.pos + vec3(dx, -0.05 + ph * 0.35, (rnd(f.seed + life, kf + 63.0) - 0.5) * 0.3) * s;
                let hw = (0.2 + 0.18 * swell) * s;
                let top = rise * (0.8 + rnd(f.seed + life, kf + 64.0) * 0.85) * (0.4 + 0.6 * swell) * s;
                let col = Color::new((rnd(f.seed, kf + 65.0) + life * 0.013).fract(), 0.0, 0.0, swell * 0.78);
                b.quad([base - right * hw, base + right * hw, base + right * hw + top, base - right * hw + top], col);
            }
        }
        b.flush();
        gl_use_default_material();
    }
}

impl Shaders {
    /// Flash, rolling fireball and mushrooming smoke for hits; towering spray for misses.
    pub fn blasts(&self, list: &[Blast], right: Vec3, up: Vec3, t: f32) {
        without_depth_writes(|| self.burst(list, right, up, t));
    }

    fn burst(&self, list: &[Blast], right: Vec3, up: Vec3, t: f32) {
        if list.iter().all(|b| b.age < 0.0) {
            return;
        }
        self.fire.set_uniform("Time", t % 600.0);
        gl_use_material(&self.fire);
        let mut b = Batch::default();
        let square = |b: &mut Batch, c: Vec3, half: f32, col: Color| {
            b.quad([c - right * half - up * half, c + right * half - up * half, c + right * half + up * half, c - right * half + up * half], col);
        };
        for bl in list.iter().filter(|b| b.age >= 0.0) {
            let a = bl.age;
            let rise = (bl.n * 0.6 + Vec3::Y * 0.8).normalize_or_zero();
            if bl.water {
                for k in 0..7 {
                    let kf = k as f32;
                    let delay = if k == 0 { 0.0 } else { rnd(bl.seed, kf) * 0.14 };
                    let u = (a - delay) / (1.05 + rnd(bl.seed, kf + 9.0) * 0.35);
                    if !(0.0..1.0).contains(&u) {
                        continue;
                    }
                    let (w, h) = if k == 0 { (1.15, 3.2) } else { (0.75, 1.1 + rnd(bl.seed, kf + 3.0) * 1.1) };
                    let side = if k == 0 { 0.0 } else { (rnd(bl.seed, kf + 5.0) - 0.5) * 1.3 };
                    let base = bl.pos + right * (side * (0.4 + u)) - rise * 0.08;
                    let hw = w * (0.35 + u * 0.4);
                    let col = Color::new(rnd(bl.seed, kf), 0.66, u, 1.0 - (u - 0.75).max(0.0) * 4.0);
                    b.quad([base - right * hw, base + right * hw, base + right * hw + rise * h, base - right * hw + rise * h], col);
                }
                continue;
            }
            let c = bl.pos + bl.n * 0.25;
            // smoke mushrooming up behind the fire
            for k in 0..12 {
                let kf = k as f32;
                let start = 0.08 + rnd(bl.seed, kf) * 0.35;
                let u = a - start;
                if u < 0.0 {
                    continue;
                }
                let ang = rnd(bl.seed, kf + 1.0) * std::f32::consts::TAU;
                let out = right * ang.cos() + up * ang.sin() * 0.5;
                let climb = (1.0 - (-u * 1.3).exp()) * (1.2 + rnd(bl.seed, kf + 2.0) * 2.0);
                let p = c + rise * climb + out * ((1.0 - (-u * 3.0).exp()) * 0.75) + vec3(0.5, 0.0, -0.2) * (u * u * 0.2);
                let half = 0.3 + (1.0 - (-u * 1.6).exp()) * 0.75;
                let fade = (1.0 - a / bl.life).max(0.0);
                let col = Color::new(rnd(bl.seed, kf + 4.0), 1.0, (1.0 - u * 1.5).max(0.0), (u / 0.2).min(1.0) * fade.powf(0.8) * 0.92);
                square(&mut b, p, half, col);
            }
            // the fireball: lobes bursting outward and cooling
            if a < 1.35 {
                for k in 0..13 {
                    let kf = k as f32;
                    let ang = rnd(bl.seed, kf + 20.0) * std::f32::consts::TAU;
                    let reach = if k == 0 { 0.0 } else { 0.35 + rnd(bl.seed, kf + 21.0) * 0.8 };
                    let out = right * ang.cos() + up * ang.sin() * 0.8;
                    let grow = 1.0 - (-a * 6.5).exp();
                    let p = c + out * (reach * grow) + rise * (a * (0.35 + rnd(bl.seed, kf + 22.0) * 0.8));
                    let half = if k == 0 { 0.4 + grow * 0.95 } else { 0.22 + grow * (0.34 + rnd(bl.seed, kf + 23.0) * 0.36) };
                    let heat = (a / (0.8 + rnd(bl.seed, kf + 24.0) * 0.45)).min(1.0);
                    let alpha = 1.0 - ((a - 0.62) / 0.55).clamp(0.0, 1.0);
                    square(&mut b, p, half, Color::new(rnd(bl.seed, kf + 25.0), 0.33, heat, alpha));
                }
            }
            // the initial flash
            if a < 0.14 {
                let f = a / 0.14;
                square(&mut b, c, 1.0 + f * 2.4, Color::new(0.3, 0.33, 0.0, (1.0 - f) * 0.95));
            }
        }
        b.flush();
        gl_use_default_material();
    }
}

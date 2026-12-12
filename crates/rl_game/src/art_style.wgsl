// Art-style prototypes: one full-screen pass after tonemapping.
// See art_style.rs. Every style starts from the finished colour image plus the
// depth prepass; nothing here touches the scene's materials.
//
//   1 polished     outlines, depth-darkening AO, haze, grade, painted ground
//   2 diorama      saturated toy paint, flock grain, studio backdrop, vignette
//   3 watercolour  Kuwahara washes, wobble, edge darkening, pigment
//                  turbulence and granulation, paper, pen lines
//   4 engraving    tonal hatching on cream paper, ink outlines, pale
//                  misregistered hand-colouring
//   5 pixel        low-res point sampling, ordered dither, 31-colour palette,
//                  1-pixel outlines
//   6 ligne        ligne claire: flat cel bands, uniform black outlines
//   7 photo        film/lens look: land detail, desaturated grass, haze,
//                  aberration, grain

struct ArtStyle {
    world_from_clip: mat4x4<f32>,
    params: vec4<f32>,   // mode, time, near, pixel size
    size: vec4<f32>,     // viewport w, h, camera distance
};

@group(0) @binding(0) var screen: texture_2d<f32>;
@group(0) @binding(1) var depth_tex: texture_depth_2d;
@group(0) @binding(2) var<uniform> st: ArtStyle;

const SKY_FAR: f32 = 1.0e6;

// ---------------------------------------------------------------- helpers

fn dims() -> vec2<i32> {
    return vec2<i32>(textureDimensions(screen));
}

fn clampc(c: vec2<i32>) -> vec2<i32> {
    return clamp(c, vec2<i32>(0), dims() - vec2<i32>(1));
}

fn col(c: vec2<i32>) -> vec3<f32> {
    return max(textureLoad(screen, clampc(c), 0).rgb, vec3<f32>(0.0));
}

fn raw_depth(c: vec2<i32>) -> f32 {
    return textureLoad(depth_tex, clampc(c), 0);
}

// Distance along the view axis (reverse-Z, infinite far plane).
fn lin(c: vec2<i32>) -> f32 {
    let d = raw_depth(c);
    if d <= 0.0 {
        return SKY_FAR;
    }
    return st.params.z / d;
}

fn world_at(c: vec2<i32>) -> vec3<f32> {
    let d = max(raw_depth(c), 1.0e-7);
    let uv = (vec2<f32>(c) + 0.5) / vec2<f32>(dims());
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, d, 1.0);
    let w = st.world_from_clip * ndc;
    return w.xyz / w.w;
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

fn to_lin(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((max(c, vec3<f32>(0.0)) + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

fn saturate3(c: vec3<f32>, k: f32) -> vec3<f32> {
    let l = luma(c);
    return clamp(mix(vec3<f32>(l), c, k), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn hash(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2<f32>(123.34, 456.21));
    q = q + dot(q, q + 45.32);
    return fract(q.x * q.y);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash(i);
    let b = hash(i + vec2<f32>(1.0, 0.0));
    let c = hash(i + vec2<f32>(0.0, 1.0));
    let d = hash(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    var v = 0.0;
    var a = 0.5;
    var q = p;
    for (var i = 0; i < 5; i = i + 1) {
        v = v + a * noise(q);
        q = q * 2.03 + vec2<f32>(17.1, 9.7);
        a = a * 0.5;
    }
    return v;
}

// Resolution scale: tuned at 1600 px wide.
fn rs() -> f32 {
    return f32(dims().x) / 1600.0;
}

// Silhouette strength at c: how much nearer this pixel is than its
// neighbours `r` pixels away (relative), so lines sit on the near object.
fn silhouette(c: vec2<i32>, r: i32, thresh: f32) -> f32 {
    let d = lin(c);
    var e = 0.0;
    var o = array<vec2<i32>, 8>(
        vec2<i32>(r, 0), vec2<i32>(-r, 0), vec2<i32>(0, r), vec2<i32>(0, -r),
        vec2<i32>(r, r), vec2<i32>(-r, r), vec2<i32>(r, -r), vec2<i32>(-r, -r));
    for (var i = 0; i < 8; i = i + 1) {
        let n = lin(c + o[i]);
        let rel = (n - d) / max(d, 0.01);
        e = max(e, rel);
    }
    return smoothstep(thresh, thresh * 2.5, e);
}

// How small the object under c is on screen: the share of 8 directions,
// R pixels out, that land on something farther away. A lone figure is
// surrounded (near 1); the edge of a wood or a whole formation is not.
fn smallness(c: vec2<i32>, rr: i32) -> f32 {
    let d = lin(c);
    if d >= SKY_FAR {
        return 0.0;
    }
    var o = array<vec2<i32>, 8>(
        vec2<i32>(1, 0), vec2<i32>(-1, 0), vec2<i32>(0, 1), vec2<i32>(0, -1),
        vec2<i32>(1, 1), vec2<i32>(-1, 1), vec2<i32>(1, -1), vec2<i32>(-1, -1));
    var n = 0.0;
    for (var i = 0; i < 8; i = i + 1) {
        let q = lin(c + o[i] * rr);
        if (q - d) / max(d, 0.01) > 0.006 {
            n = n + 1.0;
        }
    }
    return smoothstep(2.5, 5.0, n);
}

// Cast shadows of packed ranks merge into one dark blot at battle scale.
// Painters and engravers treat a shadow as a light glaze over the ground,
// so: pixels on the ground (no silhouette) much darker than their
// surroundings are lifted toward a cool tint of the local ground colour.
fn soften_shadow(c: vec2<i32>, s: vec3<f32>, r: i32, sil: f32) -> vec3<f32> {
    let around = box_blur_srgb(c, 4 * r);
    let k = smoothstep(0.04, 0.18, luma(around) - luma(s)) * (1.0 - sil);
    let glaze = around * vec3<f32>(0.82, 0.84, 0.95);
    return mix(s, glaze, k * 0.85);
}

// Figures read by their paint: brighten and saturate small things.
fn figure_paint(s: vec3<f32>) -> vec3<f32> {
    return saturate3(s * 1.25 + 0.04, 1.6);
}

// Colour edge (Sobel on luma, sRGB), for interior lines.
fn colour_edge(c: vec2<i32>, r: i32) -> f32 {
    var l: array<f32, 9>;
    var k = 0;
    for (var y = -1; y <= 1; y = y + 1) {
        for (var x = -1; x <= 1; x = x + 1) {
            l[k] = luma(to_srgb(col(c + vec2<i32>(x, y) * r)));
            k = k + 1;
        }
    }
    let gx = (l[2] + 2.0 * l[5] + l[8]) - (l[0] + 2.0 * l[3] + l[6]);
    let gy = (l[6] + 2.0 * l[7] + l[8]) - (l[0] + 2.0 * l[1] + l[2]);
    return length(vec2<f32>(gx, gy));
}

// Depth darkening (Luft et al. 2006): a cheap ambient occlusion from the
// difference between depth and its local average.
fn depth_ao(c: vec2<i32>, r: i32) -> f32 {
    let d = lin(c);
    if d >= SKY_FAR {
        return 0.0;
    }
    var s = 0.0;
    var n = 0.0;
    for (var y = -2; y <= 2; y = y + 1) {
        for (var x = -2; x <= 2; x = x + 1) {
            let dn = min(lin(c + vec2<i32>(x, y) * r), d * 1.5);
            s = s + dn;
            n = n + 1.0;
        }
    }
    let avg = s / n;
    return clamp((d - avg) / d * 6.0, 0.0, 1.0);
}

// Generalised 4-sector Kuwahara filter: the flattest quadrant's mean.
// Turns shaded surfaces into flat washes but keeps their edges.
fn kuwahara(c: vec2<i32>, r: i32, step: i32) -> vec3<f32> {
    var best = vec3<f32>(0.0);
    var best_var = 1.0e9;
    for (var q = 0; q < 4; q = q + 1) {
        let sx = select(-1, 1, (q & 1) == 1);
        let sy = select(-1, 1, (q & 2) == 2);
        var m = vec3<f32>(0.0);
        var m2 = vec3<f32>(0.0);
        var n = 0.0;
        for (var y = 0; y <= r; y = y + 1) {
            for (var x = 0; x <= r; x = x + 1) {
                let s = to_srgb(col(c + vec2<i32>(x * sx, y * sy) * step));
                m = m + s;
                m2 = m2 + s * s;
                n = n + 1.0;
            }
        }
        m = m / n;
        let v = m2 / n - m * m;
        let vs = v.r + v.g + v.b;
        if vs < best_var {
            best_var = vs;
            best = m;
        }
    }
    return best;
}

fn box_blur_srgb(c: vec2<i32>, r: i32) -> vec3<f32> {
    var s = vec3<f32>(0.0);
    var n = 0.0;
    for (var y = -2; y <= 2; y = y + 1) {
        for (var x = -2; x <= 2; x = x + 1) {
            s = s + to_srgb(col(c + vec2<i32>(x, y) * r));
            n = n + 1.0;
        }
    }
    return s / n;
}

// Paper: fibres and tooth, a soft emboss, tinted parchment like the HUD.
fn paper(p: vec2<f32>) -> vec3<f32> {
    let base = vec3<f32>(0.953, 0.918, 0.835);
    let grain = fbm(p * 0.35) * 0.6 + noise(p * 1.7) * 0.4;
    let fibre = noise(vec2<f32>(p.x * 0.04, p.y * 0.9)) * 0.5 + noise(vec2<f32>(p.x * 0.9, p.y * 0.05)) * 0.5;
    let h0 = fbm(p * 0.5);
    let h1 = fbm((p + vec2<f32>(1.0, 1.0)) * 0.5);
    let emboss = (h1 - h0) * 0.6;
    let blotch = fbm(p * 0.004) - 0.5;
    return base * (0.94 + 0.06 * grain + 0.03 * fibre + emboss) * (1.0 + blotch * 0.08);
}

// Pigment density (Bousseau et al. 2006): d > 0 darkens like extra
// pigment, d < 0 thins it out, and white stays white.
fn pigment(c: vec3<f32>, d: f32) -> vec3<f32> {
    return clamp(c * (vec3<f32>(1.0) - (vec3<f32>(1.0) - c) * d), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn vignette(uv: vec2<f32>, k: f32) -> f32 {
    let q = uv - 0.5;
    return 1.0 - k * dot(q, q) * 2.2;
}

fn bayer4(c: vec2<i32>) -> f32 {
    var m = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);
    let x = c.x & 3;
    let y = c.y & 3;
    return (m[y * 4 + x] + 0.5) / 16.0;
}

fn hexc(h: u32) -> vec3<f32> {
    return vec3<f32>(f32((h >> 16u) & 255u), f32((h >> 8u) & 255u), f32(h & 255u)) / 255.0;
}

// --------------------------------------------------------------- styles

fn style_polished(c: vec2<i32>, uv: vec2<f32>) -> vec3<f32> {
    let r = max(1, i32(round(rs())));
    var s = to_srgb(col(c));
    let d = lin(c);
    let sky = d >= SKY_FAR;
    if !sky {
        // Painted ground: slow colour variation anchored to the land.
        let w = world_at(c);
        let v = fbm(w.xz * 0.025) - 0.5;
        let v2 = fbm(w.xz * 0.22) - 0.5;
        s = s * (1.0 + v * 0.16 + v2 * 0.05);
        s = mix(s, s * vec3<f32>(1.04, 1.0, 0.9), clamp(v * 2.0 + 0.5, 0.0, 1.0) * 0.4);
        // Contact shadows / ambient occlusion.
        let ao = depth_ao(c, 2 * r);
        s = s * (1.0 - 0.45 * ao);
        // Soft outline on the near side of silhouettes.
        let small = smallness(c, 5 * r);
        let e = silhouette(c, r, 0.04) * (1.0 - small * 0.7);
        s = mix(s, s * vec3<f32>(0.28, 0.24, 0.22), e * 0.75);
        s = mix(s, figure_paint(s), small * 0.6);
        // Aerial haze toward a warm sky.
        let haze = 1.0 - exp(-d / 3200.0);
        s = mix(s, vec3<f32>(0.80, 0.84, 0.88), haze * 0.55);
    }
    // Grade: cool shadows, warm highlights, gentle S-curve, a touch of saturation.
    let l = luma(s);
    s = s + mix(vec3<f32>(-0.02, 0.0, 0.035), vec3<f32>(0.035, 0.015, -0.03), smoothstep(0.2, 0.8, l));
    s = saturate3(s, 1.12);
    s = mix(s, s * s * (3.0 - 2.0 * s), 0.35);
    s = s * vignette(uv, 0.35);
    return to_lin(clamp(s, vec3<f32>(0.0), vec3<f32>(1.0)));
}

fn style_diorama(c: vec2<i32>, uv: vec2<f32>) -> vec3<f32> {
    let r = max(1, i32(round(rs())));
    var s = to_srgb(col(c));
    let d = lin(c);
    if d >= SKY_FAR {
        // Studio backdrop: a painted card behind the table.
        let g = mix(vec3<f32>(0.70, 0.80, 0.90), vec3<f32>(0.93, 0.90, 0.82), smoothstep(0.0, 0.6, uv.y));
        let cl = smoothstep(0.55, 0.75, fbm(vec2<f32>(c) * vec2<f32>(0.004, 0.012)));
        s = mix(g, vec3<f32>(0.97, 0.96, 0.93), cl * 0.6);
    } else {
        let w = world_at(c);
        // Static-grass flock: fine grains anchored to the model, fading with distance.
        let fade = clamp(1.0 - d / 900.0, 0.0, 1.0);
        let fl = noise(w.xz * 9.0) * 0.6 + noise(w.xz * 23.0) * 0.4;
        let tuft = smoothstep(0.62, 0.8, noise(w.xz * 2.2));
        s = s * (1.0 + (fl - 0.5) * 0.35 * fade);
        s = mix(s, s * vec3<f32>(1.15, 1.1, 0.7), tuft * 0.35 * fade);
        // Big patches of differently dyed flock.
        let patchv = fbm(w.xz * 0.012) - 0.5;
        s = s * (1.0 + patchv * 0.22);
        // Model-like contact shadows.
        let ao = depth_ao(c, 2 * r);
        s = s * (1.0 - 0.55 * ao);
        // Enamel paint: punchy and bright, thin dark wash in the recesses.
        let e = silhouette(c, r, 0.05);
        s = mix(s, s * 0.45, e * 0.5);
    }
    s = saturate3(s, 1.35);
    s = mix(s, s * s * (3.0 - 2.0 * s), 0.5);
    s = s * 1.05;
    s = s * vignette(uv, 0.55);
    return to_lin(clamp(s, vec3<f32>(0.0), vec3<f32>(1.0)));
}

// Which glaze layer a value falls in: watercolour is built up in a few
// transparent glazes, each with a hard, slightly darker edge. Thresholds are
// jittered by a slow noise so the edges meander like a brush's.
fn glaze_band(l: f32, n: f32) -> f32 {
    return floor(clamp(l * 3.2 + (n - 0.5) * 0.9, 0.0, 3.99));
}

fn style_watercolour(c: vec2<i32>, uv: vec2<f32>) -> vec3<f32> {
    let r = max(1, i32(round(rs())));
    let p = vec2<f32>(c);
    // 1. Hand tremor: shift where the paint is read from by a slow noise.
    let wob = vec2<f32>(noise(p / 38.0), noise(p / 38.0 + 31.7)) - 0.5;
    let cw = c + vec2<i32>(round(wob * 5.0 * rs()));
    let d = lin(cw);
    let pap = paper(p / rs());
    if d >= SKY_FAR {
        // A loose wash of blue, dropped wet onto paper and left to bloom.
        let wash = smoothstep(0.25, 0.75, fbm(p * 0.0035 + vec2<f32>(3.0, 0.0)) + (0.5 - uv.y) * 0.9);
        let sky = mix(vec3<f32>(1.0), vec3<f32>(0.62, 0.74, 0.86), wash * 0.75);
        return to_lin(pigment(sky, (fbm(p * 0.02) - 0.5) * 0.4) * pap);
    }
    let w = world_at(cw);
    // 2. Abstraction: broad areas become flat washes; small things (figures,
    // guns) are painted with a fine brush and kept as they are.
    let small = smallness(cw, 5 * r);
    let detail = max(small, silhouette(cw, r, 0.03));
    var s0 = soften_shadow(cw, to_srgb(col(cw)), r, detail);
    var s = mix(kuwahara(cw, 3, r), s0, detail);
    s = mix(s, figure_paint(s), small);
    // 3. Wet-in-wet: the hue drifts between sap green and yellow ochre over
    // the land, anchored to the world so it does not swim with the camera.
    let drift = fbm(w.xz * 0.006);
    s = mix(s, s * vec3<f32>(1.18, 1.02, 0.78), smoothstep(0.35, 0.75, drift) * (1.0 - detail) * 0.7);
    s = saturate3(s, 0.8);
    // 4. Glazes: flatten the value into a few layers with meandering edges.
    let n = fbm(w.xz * 0.05 + p * 0.004);
    let l = max(luma(s), 0.001);
    let band = glaze_band(l, n);
    let lq = (band + 0.55) / 3.2;
    s = mix(s, s * (lq / l), 0.55 * (1.0 - detail));
    // Transparent pigment: the paper shows through, so lift the whole value.
    s = mix(s, vec3<f32>(1.0), 0.3 * (1.0 - detail) + 0.08);
    // 5. Edge darkening: pigment pools where a glaze ends.
    var edge = 0.0;
    var o = array<vec2<i32>, 4>(vec2<i32>(3, 0), vec2<i32>(-3, 0), vec2<i32>(0, 3), vec2<i32>(0, -3));
    for (var i = 0; i < 4; i = i + 1) {
        let q = cw + o[i] * r;
        let lq2 = luma(to_srgb(col(q)));
        if glaze_band(lq2, n) != band {
            edge = 1.0;
        }
    }
    // 6. Turbulent flow and granulation in the pigment.
    let turb = (fbm(w.xz * 0.03) - 0.5) + (fbm(p * 0.012) - 0.5) * 0.6;
    let gran = (noise(p * 0.9 / rs()) - 0.5) * (1.0 - luma(s));
    let dens = (edge * 0.55 + turb * 0.6 + gran * 0.9) * (1.0 - detail * 0.7);
    s = pigment(s, dens);
    // 7. The paper under everything, and the painting fading out at its edges.
    s = s * pap;
    let border = min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y));
    let fade = smoothstep(0.0, 0.07, border + (fbm(p * 0.01) - 0.5) * 0.06);
    s = mix(pap, s, fade);
    // 8. Pen lines: a thin sepia nib on the silhouettes.
    let pen = silhouette(c + vec2<i32>(round(wob * 2.0)), r, 0.06) * (1.0 - small * 0.85);
    s = mix(s, vec3<f32>(0.24, 0.17, 0.12), pen * 0.5);
    return to_lin(clamp(s, vec3<f32>(0.0), vec3<f32>(1.0)));
}
// One family of parallel lines at angle a (radians), spacing sp pixels.
// Lines swell with the darkness t, as an engraver's burin does.
fn hatch(p: vec2<f32>, a: f32, sp: f32, t: f32) -> f32 {
    let dir = vec2<f32>(cos(a), sin(a));
    let u = dot(p, vec2<f32>(-dir.y, dir.x)) / sp;
    // Wobble the line so it looks cut by hand.
    let wv = (noise(vec2<f32>(dot(p, dir) * 0.02, floor(u))) - 0.5) * 0.35;
    let f = abs(fract(u + wv) - 0.5) * 2.0; // 0 at line centre
    let width = clamp(t, 0.0, 1.0) * 0.9;
    return 1.0 - smoothstep(width - 0.25, width + 0.05, f);
}

fn style_engraving(c: vec2<i32>, uv: vec2<f32>) -> vec3<f32> {
    let r = max(1, i32(round(rs())));
    let p = vec2<f32>(c) / rs();
    let pap = paper(p);
    let ink = vec3<f32>(0.16, 0.11, 0.08);
    let d = lin(c);
    // Hand colouring: pale, loose and a little off register.
    let off = vec2<i32>(round((vec2<f32>(noise(p / 60.0), noise(p / 60.0 + 9.0)) - 0.5) * 8.0 * rs())) + vec2<i32>(2, 1);
    var tint = box_blur_srgb(c + off, 2 * r);
    tint = saturate3(tint, 0.75);
    tint = mix(vec3<f32>(1.0), tint, 0.45);
    let s0 = to_srgb(col(c));
    var l = luma(s0);
    // Figures are coloured by hand in full strength, so the sides read.
    let small = smallness(c, 5 * r);
    let detail = max(small, silhouette(c, r, 0.03));
    // Side colours (blue and red coats, the blocks, flags) keep full colour.
    let side = max(smoothstep(0.08, 0.2, s0.b - max(s0.r, s0.g)), smoothstep(0.15, 0.3, s0.r - max(s0.g, s0.b)));
    tint = mix(tint, figure_paint(s0), max(small, side));
    l = mix(l, luma(soften_shadow(c, s0, r, detail)), 0.6);
    var out = pap * tint;
    if d >= SKY_FAR {
        // An engraved sky: fine horizontal rules, closer near the top.
        let t = clamp(0.55 - uv.y * 1.2, 0.0, 1.0) * 0.6;
        let h = hatch(p, 0.0, 3.2, t * (0.6 + 0.4 * fbm(p * 0.01)));
        out = mix(pap * mix(vec3<f32>(1.0), vec3<f32>(0.85, 0.9, 0.97), 0.5), ink, h * 0.8);
        return to_lin(out);
    }
    // Tone from the render, pushed apart so lights stay open.
    l = clamp((l - 0.05) * 1.5, 0.0, 1.0);
    let dark = 1.0 - l;
    var h = hatch(p, 0.785, 4.2, dark * 1.4 - 0.32);
    h = max(h, hatch(p, -0.6, 4.6, dark * 1.6 - 0.85));
    h = max(h, hatch(p, 0.1, 3.4, dark * 2.0 - 1.5));
    // Stipple the mid-tones on far ground so distance stays light.
    let far = clamp(d / 2500.0, 0.0, 1.0);
    h = h * (1.0 - far * 0.6) * (1.0 - max(detail * 0.6, small * 0.9));
    out = mix(out, ink, h * 0.85);
    // Ink contours.
    let e = max(silhouette(c, r, 0.035), clamp(colour_edge(c, r) * 1.6 - 0.35, 0.0, 1.0) * 0.6);
    out = mix(out, ink, e * 0.9 * (1.0 - small * 0.75));
    return to_lin(clamp(out, vec3<f32>(0.0), vec3<f32>(1.0)));
}

const PAL_N: i32 = 31;

fn palette(i: i32) -> vec3<f32> {
    var p = array<u32, 31>(
        0x14141eu, 0x2b2b3au, 0x4a4a5au, 0x7a7a86u, 0xb4b4b8u, 0xeae6d8u,
        0x1f3d2bu, 0x2e5a31u, 0x467a35u, 0x6b9a3du, 0x9cbb55u, 0xc9d67au,
        0x3b2a20u, 0x5e4130u, 0x8a6142u, 0xb48a5cu, 0xd8b98au,
        0x3a5f8au, 0x5f8dbfu, 0x9cc3e0u, 0xd2e6f0u,
        0x1e2f6eu, 0x34489cu, 0x5a70c8u,
        0x6a1a20u, 0xa52a2au, 0xd8503cu,
        0xe8c26au, 0xf0d8a8u, 0x6e6a3au, 0x9a9060u);
    return hexc(p[i]);
}

fn nearest_pal(s: vec3<f32>) -> vec3<f32> {
    var best = palette(0);
    var bd = 1.0e9;
    for (var i = 0; i < PAL_N; i = i + 1) {
        let q = palette(i);
        let dv = (s - q) * vec3<f32>(0.9, 1.2, 0.7);
        let dd = dot(dv, dv);
        if dd < bd {
            bd = dd;
            best = q;
        }
    }
    return best;
}

fn style_pixel(c: vec2<i32>) -> vec3<f32> {
    let b = max(2, i32(round(st.params.w * rs())));
    let cell = c / b;
    let ctr = cell * b + vec2<i32>(b / 2);
    // Point-sample the cell centre: crisp low-res pixels.
    var s = to_srgb(col(ctr));
    let d = lin(ctr);
    // 1-pixel outline at the low resolution: this cell sits in front of a neighbour.
    var e = 0.0;
    var o = array<vec2<i32>, 4>(vec2<i32>(1, 0), vec2<i32>(-1, 0), vec2<i32>(0, 1), vec2<i32>(0, -1));
    for (var i = 0; i < 4; i = i + 1) {
        let n = lin(ctr + o[i] * b);
        if (n - d) / max(d, 0.01) > 0.08 {
            e = 1.0;
        }
    }
    s = saturate3(s, 1.15);
    s = mix(s, s * 0.45, e * 0.8);
    // Ordered dither between palette entries.
    let dth = (bayer4(cell) - 0.5) * 0.09;
    s = nearest_pal(clamp(s + vec3<f32>(dth), vec3<f32>(0.0), vec3<f32>(1.0)));
    return to_lin(s);
}

fn style_ligne(c: vec2<i32>, uv: vec2<f32>) -> vec3<f32> {
    let r = max(1, i32(round(rs())));
    let d = lin(c);
    if d >= SKY_FAR {
        return to_lin(mix(vec3<f32>(0.55, 0.75, 0.92), vec3<f32>(0.86, 0.93, 0.97), smoothstep(0.0, 0.5, uv.y)));
    }
    // Flat colour: no gradients, only a hard shadow tone.
    let small = smallness(c, 5 * r);
    let detail = max(small, silhouette(c, r, 0.03));
    var s = mix(kuwahara(c, 2, r), soften_shadow(c, to_srgb(col(c)), r, detail), detail);
    s = mix(s, figure_paint(s), small);
    let w = world_at(c);
    // Ground is one flat colour per field (world-anchored), not a gradient.
    let lb = luma(box_blur_srgb(c, 4 * r));
    let k = select(1.0, 0.72, lb < 0.2);
    s = s * k;
    s = mix(s, vec3<f32>(1.0), 0.18 * (1.0 - small));
    s = saturate3(s, 1.1) * (1.0 + (step(0.5, fbm(w.xz * 0.004)) - 0.5) * 0.06 * (1.0 - detail));
    // Clean, even black line.
    let e = max(silhouette(c, r, 0.035), clamp(colour_edge(c, r) * 1.2 - 0.45, 0.0, 1.0) * 0.5);
    s = mix(s, vec3<f32>(0.05, 0.05, 0.07), e * (1.0 - small * 0.8));
    return to_lin(clamp(s, vec3<f32>(0.0), vec3<f32>(1.0)));
}
// Multi-scale grass and soil anchored to the land. Each octave fades out as
// it gets smaller than a few pixels, as a texture's mip chain would.
fn ground_detail(w: vec2<f32>, foot: f32) -> vec4<f32> {
    var v = 0.0;
    var gx = 0.0;
    var gy = 0.0;
    var scale = 0.25;
    var amp = 0.5;
    for (var i = 0; i < 6; i = i + 1) {
        let k = smoothstep(foot * 2.0, foot * 6.0, scale);
        let q = w / scale + vec2<f32>(f32(i) * 13.7, f32(i) * 7.3);
        let n0 = noise(q);
        let e = 0.15;
        gx = gx + (noise(q + vec2<f32>(e, 0.0)) - n0) / e * amp * k;
        gy = gy + (noise(q + vec2<f32>(0.0, e)) - n0) / e * amp * k;
        v = v + (n0 - 0.5) * amp * k;
        scale = scale * 2.6;
        amp = amp * 0.8;
    }
    return vec4<f32>(v, gx, gy, 0.0);
}

fn style_photo(c: vec2<i32>, uv: vec2<f32>) -> vec3<f32> {
    let r = max(1, i32(round(rs())));
    // Lens: lateral chromatic aberration grows toward the corners.
    let q = uv - 0.5;
    let ca = vec2<i32>(round(q * dot(q, q) * 10.0 * rs()));
    var s = vec3<f32>(col(c + ca).r, col(c).g, col(c - ca).b);
    s = to_srgb(s);
    let s_in = s;
    // Side colours (blocks, red and blue coats) are kept as they are.
    let side = max(smoothstep(0.08, 0.2, s.b - max(s.r, s.g)), smoothstep(0.15, 0.3, s.r - max(s.g, s.b)));
    let d = lin(c);
    if d < SKY_FAR {
        let w = world_at(c);
        let small = smallness(c, 5 * r);
        let sil = silhouette(c, r, 0.03);
        let ground = (1.0 - small) * (1.0 - sil);
        // Real grass is far less saturated and yellower than toy green.
        let gr = smoothstep(0.05, 0.2, s.g - max(s.r, s.b));
        s = mix(s, saturate3(s * vec3<f32>(1.05, 0.97, 0.82), 0.62), gr);
        // Field-scale variation: dry, trampled and lush patches.
        let macro_v = fbm(w.xz * 0.008);
        let dry = smoothstep(0.55, 0.75, fbm(w.xz * 0.03 + vec2<f32>(5.0, 1.0)));
        s = mix(s, s * vec3<f32>(1.25, 1.12, 0.85), dry * gr * 0.6);
        s = s * (0.85 + 0.3 * macro_v * gr + 0.15 * (1.0 - gr));
        // Fine detail with lighting from its slope (sun from the upper left).
        let foot = d * 0.62 / f32(dims().y);
        let gd = ground_detail(w.xz, foot);
        let lit = 1.0 + (gd.y * 0.5 - gd.z * 0.7) * 0.12;
        s = s * mix(1.0, (1.0 + gd.x * 0.5) * lit, ground);
        // Contact shadows / ambient occlusion.
        s = s * (1.0 - 0.5 * depth_ao(c, 2 * r));
        // Aerial perspective: distance turns blue-grey and loses contrast.
        let haze = 1.0 - exp(-d / 1800.0);
        s = mix(s, vec3<f32>(0.70, 0.76, 0.84), haze * 0.6);
    }
    // Film: highlight roll-off, gentle contrast, cool shadows, warm lights.
    s = s * 1.14;
    s = s / (1.0 + max(s - 0.8, vec3<f32>(0.0)) * 1.5);
    s = mix(s, s * s * (3.0 - 2.0 * s), 0.25);
    let l = luma(s);
    s = s + mix(vec3<f32>(-0.01, 0.005, 0.02), vec3<f32>(0.02, 0.01, -0.015), smoothstep(0.2, 0.8, l));
    s = saturate3(s, 0.92);
    s = mix(s, s_in, side * 0.8);
    s = s * vignette(uv, 0.45);
    // Grain, a little stronger in the shadows.
    let g = hash(vec2<f32>(c) + fract(st.params.y) * 97.0) - 0.5;
    s = s + g * (0.035 - 0.02 * l);
    return to_lin(clamp(s, vec3<f32>(0.0), vec3<f32>(1.0)));
}

// Industrial top-down: an earthy, gritty sprite-game look. Dense land-anchored
// grit (dirt, pebbles, scrub), a muted brown-olive palette, hard dark shadows,
// crisp 1-pixel outlines and a slight sharpen, as if every object were a
// pre-rendered sprite. Side colours stay vivid so armies read on the dirt.
fn style_industrial(c: vec2<i32>, uv: vec2<f32>) -> vec3<f32> {
    let r = max(1, i32(round(rs())));
    // Sharpen: a pre-rendered sprite is crisp, not soft.
    let c0 = to_srgb(col(c));
    let nb = (to_srgb(col(c + vec2<i32>(r, 0))) + to_srgb(col(c - vec2<i32>(r, 0)))
        + to_srgb(col(c + vec2<i32>(0, r))) + to_srgb(col(c - vec2<i32>(0, r)))) * 0.25;
    var s = clamp(c0 + (c0 - nb) * 0.6, vec3<f32>(0.0), vec3<f32>(1.0));
    let s_in = s;
    let side = max(smoothstep(0.08, 0.2, s.b - max(s.r, s.g)), smoothstep(0.15, 0.3, s.r - max(s.g, s.b)));
    let d = lin(c);
    if d >= SKY_FAR {
        return to_lin(vec3<f32>(0.18, 0.17, 0.15));
    }
    let w = world_at(c);
    let small = smallness(c, 5 * r);
    let sil = silhouette(c, r, 0.03);
    let ground = (1.0 - small) * (1.0 - sil);
    // Earthy palette: grass becomes dusty olive and brown, water slate grey.
    let l = luma(s);
    let gr = smoothstep(0.05, 0.2, s.g - max(s.r, s.b));
    let earth = mix(vec3<f32>(0.30, 0.25, 0.17), vec3<f32>(0.52, 0.47, 0.32), smoothstep(0.2, 0.7, l));
    s = mix(saturate3(s, 0.55), earth, gr * 0.7);
    // Dirt patches and worn ground, anchored to the land.
    let patch_v = fbm(w.xz * 0.02);
    s = mix(s, s * vec3<f32>(0.82, 0.74, 0.62), smoothstep(0.5, 0.7, patch_v) * ground * 0.7);
    // Grit: pebbles and scrub, with tiny cast shadows from a low sun.
    let foot = d * 0.62 / f32(dims().y);
    let fade = smoothstep(foot * 2.0, foot * 5.0, 0.6);
    let peb = smoothstep(0.78, 0.9, noise(w.xz * 2.2));
    let peb_sh = smoothstep(0.78, 0.9, noise((w.xz + vec2<f32>(0.18, -0.12)) * 2.2));
    let scrub = smoothstep(0.7, 0.85, noise(w.xz * 0.9 + vec2<f32>(9.0, 3.0)));
    let gritn = noise(w.xz * 6.0) - 0.5;
    var g = 1.0 + gritn * 0.18 * fade;
    g = g * (1.0 - peb_sh * 0.35 * fade) * (1.0 + peb * 0.25 * fade);
    s = s * mix(1.0, g, ground);
    s = mix(s, vec3<f32>(0.25, 0.27, 0.15), scrub * ground * fade * 0.5);
    // Hard shadows: crush the darks so cast shadows read as solid shapes.
    let ll = luma(s);
    s = s * mix(0.55, 1.0, smoothstep(0.12, 0.3, ll));
    s = s * (1.0 - 0.45 * depth_ao(c, 2 * r));
    // Crisp dark outline on every object, figures included (as on sprites).
    let e = silhouette(c, r, 0.025);
    s = mix(s, vec3<f32>(0.08, 0.07, 0.06), e * 0.85);
    // Units keep their colours, punched up to read on the dirt.
    s = mix(s, figure_paint(s_in), max(side, small * 0.5) * 0.85);
    // Mild haze toward a dusty brown, gentle contrast.
    let haze = 1.0 - exp(-d / 2600.0);
    s = mix(s, vec3<f32>(0.45, 0.41, 0.34), haze * 0.5);
    s = mix(s, s * s * (3.0 - 2.0 * s), 0.3);
    return to_lin(clamp(s, vec3<f32>(0.0), vec3<f32>(1.0)));
}

@fragment
fn fragment(@builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    let c = vec2<i32>(floor(pos.xy));
    let mode = i32(st.params.x + 0.5);
    var o: vec3<f32>;
    switch mode {
        case 1: { o = style_polished(c, uv); }
        case 2: { o = style_diorama(c, uv); }
        case 3: { o = style_watercolour(c, uv); }
        case 4: { o = style_engraving(c, uv); }
        case 5: { o = style_pixel(c); }
        case 6: { o = style_ligne(c, uv); }
        case 7: { o = style_photo(c, uv); }
        case 8: { o = style_industrial(c, uv); }
        default: { o = col(c); }
    }
    return vec4<f32>(o, 1.0);
}

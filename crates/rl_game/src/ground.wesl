// Ground fragment shader: the painted model table, blending to a hand-drawn
// survey map of about 1810 as the camera climbs.
//
// The table: brushed flock with sun-dried and lush patches, plough furrows in
// the fields, cobbles and trodden yards in the towns, wet earth and snow from
// the weather, bare rock on the steep faces.
//
// The map: laid paper with fibre and foxing, hand-tinted watercolour washes
// that pool at their edges, relief in hachures (strokes down the fall line,
// heavier where it is steeper, in rows between form lines), woods as little
// inked trees, towns in carmine. It is drawn unlit, as paper is read, so it
// stays legible at night and under cloud.
import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::alpha_discard,
};
import bevy_pbr::render::mesh_view_bindings::globals;

@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@else
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

struct MapParams {
    // x: map blend 0..1, y: form-line interval (m), z: line width (px),
    // w: map symbol size (m): a wood's tree, the hachure rows
    map: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> survey: MapParams;
// terrain: x snow cover 0..1, y wetness 0..1, z snowline (m), w rain 0..1.
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> weather: vec4<f32>;
// xy: render origin in world metres.
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var<uniform> origin: vec4<f32>;
// graphics: clouds and sun (see cloud_shade), wind: xy direction, z m/s.
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var<uniform> sky: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var<uniform> sun: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var<uniform> wind: vec4<f32>;

// graphics: the cloud field, the same as `clouds::cover` in clouds.rs, so the
// shadows lie under the clouds drawn in the sky.
//   sky: xy shift (render x / -z to cloud-field metres), z cover 0..1,
//        w cloud base (render y)
//   sun: xyz toward the sun (or moon), w shadow strength
fn cloud_hash(i: i32, j: i32) -> u32 {
    var x = (bitcast<u32>(i) * 0x9E3779B9u) ^ (bitcast<u32>(j) * 0x85EBCA6Bu);
    x = x ^ (x >> 15u);
    x = x * 0x2C1B3C6Du;
    return x ^ (x >> 12u);
}

fn cloud_cover(q: vec2<f32>, cover: f32) -> f32 {
    let size = 420.0;
    let cell = floor(q / size);
    var d = 0.0;
    for (var dj = -1; dj <= 1; dj++) {
        for (var di = -1; di <= 1; di++) {
            let i = i32(cell.x) + di;
            let j = i32(cell.y) + dj;
            let h = cloud_hash(i, j);
            if f32(h & 0xffffu) / 65536.0 < cover {
                let jit = vec2(f32((h >> 16u) & 0xffu), f32(h >> 24u)) / 255.0;
                let centre = (vec2(f32(i), f32(j)) + 0.2 + 0.6 * jit) * size;
                let h2 = cloud_hash(i32(h & 0x7fffffffu), 7);
                let r = size * (0.34 + 0.24 * f32(h2 & 0xffu) / 255.0) * (0.8 + 0.6 * cover * cover);
                d = max(d, smoothstep(r, r * 0.45, length(q - centre)));
            }
        }
    }
    return d;
}

// graphics: rings spreading on a puddle where raindrops land: the slope
// they put on the water, to bend its normal.
fn ripples(p: vec2<f32>, t: f32) -> vec2<f32> {
    let size = 0.7;
    let base = floor(p / size);
    var g = vec2(0.0);
    for (var j = 0; j <= 1; j++) {
        for (var i = 0; i <= 1; i++) {
            let cell = base + vec2(f32(i), f32(j)) - 0.5;
            let h = hash2(cell);
            let centre = (cell + vec2(h, hash2(cell + 17.0)) * 0.8 + 0.1) * size;
            let age = fract(t * 1.3 + h * 7.0);
            let d = p - centre;
            let dist = length(d);
            let x = (dist - age * 0.35) * 28.0;
            g = g + d / max(dist, 1e-3) * exp(-x * x) * (1.0 - age);
        }
    }
    return g;
}

// How much cloud shadow falls on a render-space point, 0..strength.
fn cloud_shade(p: vec3<f32>, sky: vec4<f32>, sun: vec4<f32>) -> f32 {
    if sun.w <= 0.0 || sun.y <= 0.02 {
        return 0.0;
    }
    let q = p + sun.xyz * ((sky.w - p.y) / sun.y);
    return cloud_cover(vec2(q.x, -q.z) + sky.xy, sky.z) * sun.w;
}

// The staff map (overlay.rs): x0, y0, size of the square it covers in world
// metres, and its strength 0..1; an sRGB texture with alpha.
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var<uniform> overlay_rect: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var overlay_tex: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(108) var overlay_smp: sampler;

// The staff map over this point: colour and how much of it to lay on.
fn staff_map(w: vec2<f32>) -> vec4<f32> {
    if overlay_rect.w <= 0.0 {
        return vec4(0.0);
    }
    let uv = (w - overlay_rect.xy) / overlay_rect.z;
    if any(uv < vec2(0.0)) || any(uv > vec2(1.0)) {
        return vec4(0.0);
    }
    let c = textureSampleLevel(overlay_tex, overlay_smp, uv, 0.0);
    // Fade out toward the edge of the square, so it has no hard border.
    let edge = min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y));
    return vec4(c.rgb, c.a * overlay_rect.w * smoothstep(0.0, 0.06, edge));
}

const INK: vec3<f32> = vec3(0.20, 0.13, 0.08);
const PAPER: vec3<f32> = vec3(0.90, 0.85, 0.72);

// A line of `width` pixels wherever `v` crosses a whole number.
fn isoline(v: f32, width: f32) -> f32 {
    let d = abs(fract(v + 0.5) - 0.5);
    let w = max(fwidth(v), 1e-5) * width;
    return 1.0 - smoothstep(w * 0.5, w, d);
}

fn hash2(p: vec2<f32>) -> f32 {
    return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash2(i);
    let b = hash2(i + vec2(1.0, 0.0));
    let c = hash2(i + vec2(0.0, 1.0));
    let d = hash2(i + vec2(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm(p: vec2<f32>) -> f32 {
    return value_noise(p) * 0.5 + value_noise(p * 2.03 + 7.1) * 0.25 + value_noise(p * 4.1 + 3.3) * 0.125 + value_noise(p * 8.3 + 1.7) * 0.0625;
}

// How much detail survives at this scale: 1 when a feature of `size` metres
// covers several pixels, 0 when it would shimmer.
fn keep(p: vec2<f32>, size: f32) -> f32 {
    return 1.0 - smoothstep(0.25, 0.9, length(fwidth(p / size)));
}

// Painted-ground detail: tufts and patches of a brushed base coat.
fn ground_detail(xz: vec2<f32>) -> f32 {
    let coarse = value_noise(xz / 23.0);
    let mid = value_noise(xz / 5.5);
    let fine = value_noise(xz / 1.3);
    return 1.0 + (coarse - 0.5) * 0.24 + (mid - 0.5) * 0.18 * keep(xz, 5.5) + (fine - 0.5) * 0.14 * keep(xz, 1.3);
}

// Plough furrows: each strip (the same 70 x 42 m cells that colour the
// fields) runs its own way, ridges catching the light.
fn furrows(w: vec2<f32>) -> f32 {
    let cell = floor(w / vec2(70.0, 42.0));
    let r = hash2(cell + vec2(3.0, 11.0));
    let ang = select(0.0, 1.5708, r > 0.5) + (hash2(cell) - 0.5) * 0.25;
    let dir = vec2(cos(ang), sin(ang));
    let u = dot(w, dir) / 1.1;
    let ridge = sin(u * 6.2832);
    let fade = 1.0 - smoothstep(0.2, 0.6, fwidth(u));
    // Ridge and furrow: the plough's lands, about 7 m across, crowned in
    // the middle, which still read from a hill when the furrows do not.
    let lands = u / 6.5;
    let crown = sin(lands * 6.2832);
    let fade_l = 1.0 - smoothstep(0.2, 0.6, fwidth(lands));
    return ridge * fade * 0.8 + crown * fade_l * 0.6;
}

// Cobbles: stones about 0.45 m across with dark joints.
fn cobbles(w: vec2<f32>) -> f32 {
    let p = w / 0.45;
    let i = floor(p);
    var f1 = 9.0;
    var f2 = 9.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let c = i + vec2(f32(x), f32(y));
            let o = vec2(hash2(c), hash2(c + 17.0)) * 0.8 + 0.1;
            let d = length(c + o - p);
            if d < f1 {
                f2 = f1;
                f1 = d;
            } else if d < f2 {
                f2 = d;
            }
        }
    }
    let joint = smoothstep(0.0, 0.12, f2 - f1);
    let fade = keep(w, 0.45);
    return mix(1.0, 0.72 + 0.28 * joint, fade);
}

// A little inked tree for the woods: a round crown and a stem, one per
// jittered cell of `s` metres.
fn tree_mark(w: vec2<f32>, s: f32) -> f32 {
    let p = w / s;
    let cell = floor(p);
    let o = vec2(hash2(cell), hash2(cell + 5.0)) * 0.4 + 0.3;
    let q = p - cell - o;
    // Map north is up the paper: +y in world.
    let crown = abs(length(q - vec2(0.0, 0.06)) - 0.17);
    let stem = max(abs(q.x), abs(q.y + 0.18) - 0.08);
    let px = length(fwidth(p));
    let line = min(crown, stem);
    return 1.0 - smoothstep(px * 0.6, px * 1.4, line);
}

// Hachures: short strokes down the fall line, in rows between form lines,
// closer and heavier where the ground is steeper (Lehmann's rule).
fn hachures(w: vec2<f32>, h: f32, n: vec3<f32>, s: f32) -> f32 {
    let slope = sqrt(max(1.0 - n.y * n.y, 0.0));
    // Downhill in world xy (render z points south).
    let down = normalize(vec2(n.x, -n.z) + vec2(1e-5, 0.0));
    let across = vec2(-down.y, down.x);
    let spacing = s * 0.3;
    let u = dot(w, across) / spacing + value_noise(w / (s * 0.8)) * 0.6;
    let d = abs(fract(u) - 0.5);
    let px = max(fwidth(u), 1e-4);
    // Steeper: fatter strokes.
    let weight = mix(0.05, 0.34, smoothstep(0.1, 0.75, slope));
    let stroke = 1.0 - smoothstep(weight - px, weight + px, d);
    // Rows: a small gap at each form line, so the strokes stand in tiers.
    let row = fract(h / survey.map.y + value_noise(w / (s * 2.0)) * 0.15);
    let rowgap = smoothstep(0.0, 0.12, row) * (1.0 - smoothstep(0.9, 1.0, row));
    // Too fine to draw: let a tone stand in for the strokes.
    let resolvable = 1.0 - smoothstep(0.3, 0.7, px);
    let tone = weight;
    return mix(tone, stroke * rowgap, resolvable) * smoothstep(0.08, 0.2, slope);
}

// Laid paper: fibre, a mottled tone, and the odd foxing spot.
fn paper(w: vec2<f32>, s: f32) -> vec3<f32> {
    let mottled = fbm(w / (s * 9.0));
    let fibre = value_noise(w / (s * 0.12) * vec2(1.0, 0.25));
    var c = PAPER * (0.94 + 0.08 * mottled + 0.03 * (fibre - 0.5) * keep(w, s * 0.12));
    // Foxing: rusty spots where damp got into the sheet.
    let fox = smoothstep(0.74, 0.86, fbm(w / (s * 4.0) + vec2(31.0, 7.0)));
    c = mix(c, vec3(0.78, 0.62, 0.42), fox * 0.3);
    return c;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let t = survey.map.x;
    let xz = in.world_position.xz;
    // World metres (x east, y north), for patterns tied to the land.
    let w = vec2(xz.x + origin.x, -xz.y + origin.y);
    var field_w = 0.0;
    var town_w = 0.0;
@if(VERTEX_UVS_A) {
    field_w = in.uv.x;
    town_w = in.uv.y;
}
    // The model-table ground gets its brushwork; the map stays clean.
    let detail = mix(ground_detail(xz), 1.0, t);
    // Sun-dried and lush patches: a slow drift between warm and cool greens.
    let warmth = value_noise(xz / 61.0 + vec2(17.0, 5.0));
    let hue = mix(vec3(1.06, 1.02, 0.86), vec3(0.94, 1.0, 1.06), warmth);
    let tint = mix(hue, vec3(1.0), t);
    let unmapped_rgb = pbr_input.material.base_color.rgb;
    var base = unmapped_rgb * detail * tint;
    // Furrows in the ploughland and cobbles in the towns, gone on the map.
    let table = 1.0 - t;
    base = base * (1.0 + 0.16 * furrows(w) * field_w * table);
    let plot = smoothstep(0.66, 0.78, value_noise(w / 9.0 + vec2(9.0, 2.0)));
    let trod = value_noise(w / 6.0) * 0.6 + value_noise(w / 2.0) * 0.4;
    var yard_c = vec3(1.04, 0.98, 0.9) * (0.82 + 0.3 * trod) * cobbles(w);
    // Kitchen gardens behind the houses: dark soil and green rows.
    let rows = 0.9 + 0.1 * sin(w.x * 5.0) * keep(w, 1.3);
    yard_c = mix(yard_c, vec3(0.80, 0.86, 0.62) * rows, plot * 0.4);
    let yard = mix(vec3(1.0), yard_c, town_w);
    base = base * mix(vec3(1.0), yard, table);
    // graphics: wind over the grass. Gusts roll across the open ground as
    // long soft bands, the blades bowing pale where they catch the light.
    let along = dot(w, wind.xy * vec2(1.0, -1.0));
    let gust = sin(along / 23.0 - globals.time * (0.6 + wind.z * 0.25) + value_noise(w / 40.0) * 4.0);
    let open = (1.0 - town_w) * (1.0 - field_w * 0.5) * clamp(wind.z / 4.0, 0.15, 1.0);
    base = base * (1.0 + 0.05 * gust * open * table);
    pbr_input.material.base_color = vec4(base, pbr_input.material.base_color.a);
    // terrain: wet earth darkens and shines; snow lies on what faces up,
    // everywhere after a fall, and on the peaks above the snowline.
    let h0 = in.world_position.y;
    let up = pbr_input.N.y;
    if h0 > 0.3 && t < 1.0 {
        let wet = weather.y * (1.0 - t);
        pbr_input.material.base_color = vec4(pbr_input.material.base_color.rgb * (1.0 - 0.32 * wet), pbr_input.material.base_color.a);
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.45, wet);
        // graphics: after rain, mud between the grass and puddles standing in
        // the flat hollows, dark and glassy, ringed by the drops still falling.
        let dry_snow = 1.0 - weather.x;
        let mud = smoothstep(0.45, 0.62, value_noise(w / 3.1 + vec2(11.0, 4.0)) * 0.7 + value_noise(w / 0.9) * 0.3)
            * smoothstep(0.3, 0.75, wet) * dry_snow;
        pbr_input.material.base_color = vec4(mix(pbr_input.material.base_color.rgb, vec3(0.20, 0.145, 0.095) * (0.85 + 0.3 * value_noise(w * 2.0)), mud * 0.6), pbr_input.material.base_color.a);
        let pool = smoothstep(0.64, 0.71, value_noise(w / 5.5 + vec2(3.0, 7.0)) * 0.75 + value_noise(w / 1.6) * 0.25);
        let puddle = pool * smoothstep(0.965, 0.99, up) * smoothstep(0.4, 0.85, wet) * dry_snow;
        if puddle > 0.0 {
            pbr_input.material.base_color = vec4(mix(pbr_input.material.base_color.rgb, vec3(0.07, 0.075, 0.08), puddle * 0.85), pbr_input.material.base_color.a);
            pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.06, puddle);
            if weather.w > 0.0 {
                let g = ripples(w, globals.time) * 0.35 * weather.w * puddle;
                pbr_input.N = normalize(pbr_input.N + vec3(g.x, 0.0, -g.y));
            }
        }
        let drift = value_noise(xz / 9.0) * 0.5 + value_noise(xz / 37.0) * 0.5;
        let lies = smoothstep(0.55, 0.85, up + drift * 0.25);
        let fall = weather.x * lies;
        let line = weather.z + (drift - 0.5) * 80.0;
        let cap = smoothstep(line - 10.0, line + 25.0, h0) * smoothstep(0.35, 0.7, up + drift * 0.2);
        let snow = clamp(max(fall, cap), 0.0, 1.0) * (1.0 - t * 0.6);
        // Bare rock shows on steep faces: grey stone in strata.
        let steep = smoothstep(0.86, 0.62, up) * (1.0 - t);
        let strata = value_noise(vec2(xz.x / 45.0 + xz.y / 60.0, h0 / 2.6)) * 0.6 + value_noise(xz / 3.0) * 0.4;
        let stone = vec3(0.46, 0.44, 0.40) * (0.75 + 0.5 * strata);
        pbr_input.material.base_color = vec4(mix(pbr_input.material.base_color.rgb, stone, steep * 0.7), pbr_input.material.base_color.a);
        let white = vec3(0.74, 0.76, 0.80) * (0.94 + 0.06 * detail);
        pbr_input.material.base_color = vec4(mix(pbr_input.material.base_color.rgb, white, snow), pbr_input.material.base_color.a);
        pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.8, snow);
    }

    // graphics: the shadow of a passing cloud.
    let shadow = cloud_shade(in.world_position.xyz, sky, sun) * (1.0 - t);
    pbr_input.material.base_color = vec4(pbr_input.material.base_color.rgb * (1.0 - shadow), pbr_input.material.base_color.a);

    // The hand-drawn map, computed only where it shows.
    var map_rgb = vec3(0.0);
    if t > 0.0 {
        let s = max(survey.map.w, 10.0);
        let c = unmapped_rgb;
        let lum = dot(c, vec3(0.3, 0.55, 0.15));
        var m = paper(w, s);
        // Watercolour wash: the land's own hue, thinned and warmed, laid
        // unevenly and pooling a little darker at the edge of each pass.
        let blotch = fbm(w / (s * 3.0) + vec2(5.0, 9.0));
        let hue_c = c / max(max(c.r, max(c.g, c.b)), 1e-3);
        var wash = mix(vec3(1.0), hue_c * vec3(1.0, 0.97, 0.82), 0.32 + 0.15 * blotch);
        // Woods: a deeper green wash and inked trees.
        let wood = smoothstep(0.075, 0.035, lum) * smoothstep(0.0, 0.01, c.g - c.r);
        wash = mix(wash, vec3(0.62, 0.72, 0.50), wood * 0.85);
        // Towns: carmine, as the surveyors laid in built-up ground.
        wash = mix(wash, vec3(0.86, 0.52, 0.46), town_w * 0.85);
        // Ploughland: a thin straw wash.
        wash = mix(wash, vec3(0.97, 0.90, 0.70), field_w * 0.6);
        let edge = abs(fract(blotch * 3.0) - 0.5);
        wash = wash * (1.0 - 0.06 * smoothstep(0.42, 0.5, edge));
        m = m * wash;
        // Relief in hachures, inked in sepia.
        let hach = hachures(w, h0, pbr_input.N, s);
        m = mix(m, INK, clamp(hach, 0.0, 1.0) * 0.8);
        // Faint form lines every fifth interval, drawn freehand.
        let wob = (value_noise(w / (s * 1.5)) - 0.5) * survey.map.y * 0.3;
        let form = isoline((h0 + wob) / (survey.map.y * 5.0), survey.map.z * 0.9);
        m = mix(m, INK, form * 0.3);
        m = mix(m, INK, tree_mark(w, s) * wood * 0.85);
        // The sea bed under the water: the map's water colour (the water
        // shader draws the shore and its ripple lines on top).
        if h0 < 0.3 {
            m = paper(w, s) * vec3(0.66, 0.82, 0.90);
        }
        map_rgb = m;
        pbr_input.material.base_color = vec4(mix(pbr_input.material.base_color.rgb, m, t), pbr_input.material.base_color.a);
    }
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color
    );
    var out: FragmentOutput;
@if(PREPASS_PIPELINE) {
    out = deferred_output(in, pbr_input);
} @else {
    let lit = apply_pbr_lighting(pbr_input);
    // Paper is read, not lit: the map shows its own colours, with only a
    // whisper of modelling from a light in the north-west, as engravers drew.
    let shade = 0.9 + 0.1 * clamp(dot(pbr_input.N, normalize(vec3(-0.5, 0.8, -0.4))), 0.0, 1.0);
    out.color = vec4(mix(lit.rgb, map_rgb * shade * 1.12, t), lit.a);
    // The staff map is drawn unlit, like ink on the table: it reads at
    // night and under cloud.
    // Under a staff map the land goes quiet (half its colour), so the map's
    // own colours read true instead of mixing with the greens.
    let sm = staff_map(w);
    let quiet = overlay_rect.w * 0.6;
    let lum = dot(out.color.rgb, vec3(0.2126, 0.7152, 0.0722));
    out.color = vec4(mix(out.color.rgb, vec3(lum) * vec3(1.02, 1.0, 0.94), quiet), out.color.a);
    out.color = vec4(mix(out.color.rgb, sm.rgb, sm.a), out.color.a);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
}
    return out;
}

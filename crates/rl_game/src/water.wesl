// Water fragment shader: poured resin on the model table. The colour comes
// from how much water lies between the surface and the bed (read from the
// depth prepass): clear and sandy at the margin, green-blue over the shelf,
// dark where it is deep. A thin pale line marks the shore, and a slow ripple
// breaks up the reflection of the sky. In the map band it washes to the
// survey map's flat blue.
import bevy_pbr::{
    render::{
        pbr_fragment::pbr_input_from_standard_material,
        pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
        forward_io::{VertexOutput, FragmentOutput},
        view_transformations::depth_ndc_to_view_z,
        mesh_view_bindings::globals,
    },
};
@if(DEPTH_PREPASS)
import bevy_pbr::prepass::utils::prepass_depth;

struct WaterParams {
    // x: map blend 0..1, y: flow speed (m/s, rivers), z: rain 0..1, w: frozen 0..1
    look: vec4<f32>,
    // rgb: shallow tint, a: clarity (m of water before the bed is hidden)
    shallow: vec4<f32>,
    // rgb: deep colour, a: swell 0..1 (open sea 1, lakes a little)
    deep: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> water: WaterParams;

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

// Height of the ripples at a point; the normal comes from its slope.
fn ripples(p: vec2<f32>, t: f32, rain: f32) -> f32 {
    var h = 0.0;
    h += sin(dot(p, vec2(0.83, 0.55)) * 0.9 + t * 1.1) * 0.5;
    h += sin(dot(p, vec2(-0.42, 0.91)) * 1.7 + t * 1.6) * 0.25;
    h += (value_noise(p * 0.6 + vec2(t * 0.25, t * 0.17)) - 0.5) * 0.8;
    h += (value_noise(p * 2.3 - vec2(t * 0.4, -t * 0.3)) - 0.5) * 0.3;
    // Rain stipples the surface.
    h += (value_noise(p * 9.0 + vec2(t * 7.0, -t * 5.0)) - 0.5) * 0.35 * rain;
    return h;
}

// The open-sea swell: long crests rolling in from the south-west, a second
// shorter train across them, both bending with slow noise so no line is ruled.
fn swell(p: vec2<f32>, t: f32) -> f32 {
    let bend = (value_noise(p * 0.012) - 0.5) * 6.0;
    var h = sin(dot(p, vec2(0.6, 0.8)) * 0.16 + bend - t * 0.9);
    h += 0.5 * sin(dot(p, vec2(0.95, -0.3)) * 0.27 + bend * 0.7 - t * 1.3);
    h += 0.25 * sin(dot(p, vec2(-0.2, 0.98)) * 0.55 - t * 1.9);
    return h;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let t_map = water.look.x;
    let xz = in.world_position.xz;
    let time = globals.time;

    // How much water the eye looks through to reach the bed.
    var thick = 1000.0;
@if(DEPTH_PREPASS) {
    let bed_z = depth_ndc_to_view_z(prepass_depth(in.position, 0u));
    let top_z = depth_ndc_to_view_z(in.position.z);
    thick = max(top_z - bed_z, 0.0);
}
    // A pixel covers more ground far off; keep the shore line a few pixels wide.
    let px = max(length(fwidth(xz)), 0.02);

    let clarity = water.shallow.a;
    let deep_t = 1.0 - exp(-thick / clarity);
    var colour = mix(water.shallow.rgb, water.deep.rgb, deep_t);
    // Resin is see-through at the margin and opaque over the deep.
    var alpha = clamp(0.35 + 0.65 * smoothstep(0.0, clarity * 0.8, thick), 0.0, 1.0);

    // The shore: a pale wet line where the water meets the land, broken by noise.
    let n = value_noise(xz * 0.35 + vec2(time * 0.05, 0.0));
    let line_w = max(0.35 + 0.5 * n, px * 1.5);
    let shore = (1.0 - smoothstep(0.0, line_w, thick)) * (1.0 - t_map);
    colour = mix(colour, vec3(0.80, 0.82, 0.78), shore * 0.55);
    alpha = max(alpha, shore * 0.8);

    // Ripples, fading out where one pixel spans many of them.
    let rain = water.look.z;
    let flow = vec2(water.look.y, 0.0);
    let p = xz + flow * time;
    let e = 0.15;
    let h0 = ripples(p, time, rain);
    let hx = ripples(p + vec2(e, 0.0), time, rain);
    let hz = ripples(p + vec2(0.0, e), time, rain);
    let fade = (1.0 - smoothstep(0.08, 0.6, px)) * (1.0 - t_map) * (1.0 - water.look.w);
    let amp = 0.05 * fade;
    var bump = vec3(-(hx - h0) / e * amp, 1.0, -(hz - h0) / e * amp);

    // Swell and surf, for the sea (and a little on lakes). Storms raise it.
    let sw = water.deep.a * (1.0 - t_map) * (1.0 - water.look.w) * (1.0 + rain * 1.2);
    if sw > 0.0 {
        let se = 0.8;
        let s0 = swell(xz, time);
        let sx = swell(xz + vec2(se, 0.0), time);
        let sz = swell(xz + vec2(0.0, se), time);
        let samp = 0.35 * sw * (1.0 - smoothstep(0.5, 4.0, px));
        bump += vec3(-(sx - s0) / se * samp, 0.0, -(sz - s0) / se * samp);
        // Crests catch the light and whiten in a blow, over open water.
        let crest = smoothstep(0.9, 1.5, s0) * deep_t * (0.15 + 0.6 * rain);
        colour = mix(colour, vec3(0.86, 0.90, 0.90), crest * sw * 0.5);
        // Surf: bands of foam rolling in over the last few metres of water,
        // each one born out on the shelf and spent at the beach.
        let reach = 4.0 * sw;
        let band = fract(thick / 1.6 + time * 0.22 + value_noise(xz * 0.05) * 2.0);
        let ridge = smoothstep(0.75, 0.95, band) * (1.0 - smoothstep(0.95, 1.0, band));
        let broken = smoothstep(0.35, 0.7, value_noise(xz * 0.4 + vec2(time * 0.3, 0.0)));
        let surf = ridge * broken * (1.0 - smoothstep(0.2, reach, thick)) * smoothstep(0.0, 0.25, thick);
        // The wash: a sheet of foam right at the waterline.
        let wash = (1.0 - smoothstep(0.0, 0.6 + 0.4 * sin(time * 0.7 + n * 6.0), thick)) * 0.6;
        let foam = clamp((surf + wash * broken) * sw, 0.0, 1.0) * (1.0 - smoothstep(0.3, 2.0, px));
        colour = mix(colour, vec3(0.93, 0.95, 0.94), foam * 0.8);
        alpha = max(alpha, foam * 0.9);
    }
    pbr_input.N = normalize(bump);
    pbr_input.world_normal = pbr_input.N;

    // Ice: pale, matt and still.
    let ice = water.look.w;
    colour = mix(colour, vec3(0.70, 0.76, 0.80), ice * 0.8);
    pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, 0.55, ice);
    alpha = mix(alpha, 1.0, ice);

    pbr_input.material.base_color = vec4(colour, alpha);
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);

    // The survey map: a pale blue wash on the paper, an inked shore, and
    // the engraver's water lining, lines following the coast that thin out
    // to sea. Unlit, like the ground's map.
    if t_map > 0.0 {
        var m = vec3(0.90, 0.85, 0.72) * vec3(0.64, 0.82, 0.92) * (0.96 + 0.06 * value_noise(xz / 300.0));
        let ink = vec3(0.20, 0.13, 0.08);
        let step = water.look.y;
        let k = thick / 2.0;
        // Where the bed jumps (an edge, nothing below) the lines would smear.
        let dk_raw = fwidth(k);
        let dk = clamp(dk_raw, 1e-4, 0.6);
        let smooth_bed = 1.0 - smoothstep(1.0, 2.5, dk_raw);
        let near = abs(fract(k + 0.5) - 0.5);
        // Lines one pixel wide, fainter with each one out from the shore.
        let lining = (1.0 - smoothstep(dk * 0.6, dk * 1.4, near)) * (1.0 - smoothstep(0.5, 7.0, k)) * smooth_bed;
        // Rivers and lakes are too small for lining: just the bank.
        let lined = select(1.0, 0.25, step > 0.0);
        m = mix(m, ink * 1.6, lining * 0.55 * lined);
        // The coast: a firm line.
        let coast = (1.0 - smoothstep(dk * 1.0, dk * 2.2, k)) * smooth_bed;
        m = mix(m, ink, coast * 0.85);
        out.color = vec4(mix(out.color.rgb, m * 1.12, t_map), mix(out.color.a, 1.0, t_map));
    }
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}

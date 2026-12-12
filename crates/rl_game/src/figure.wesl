// Figure vertex shader: Bevy's mesh vertex stage plus a marching gait.
// Every figure of one type shares a mesh and this material, so Bevy draws
// them all in one instanced batch. The per-figure MeshTag carries:
//   bits 0..15  a phase seed, so files don't step in lockstep
//   bits 16..20 what the figure is doing: see `pose` below
import bevy_pbr::render::{
    mesh_functions,
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    view_transformations::position_world_to_clip,
    mesh_view_bindings::globals,
};

struct FigureParams {
    // x: leg swing amplitude (radians), y: bob height (m)
    gait: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> figure: FigureParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> sky: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var<uniform> sun: vec4<f32>;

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

// How much cloud shadow falls on a render-space point, 0..strength.
fn cloud_shade(p: vec3<f32>, sky: vec4<f32>, sun: vec4<f32>) -> f32 {
    if sun.w <= 0.0 || sun.y <= 0.02 {
        return 0.0;
    }
    let q = p + sun.xyz * ((sky.w - p.y) / sun.y);
    return cloud_cover(vec2(q.x, -q.z) + sky.xy, sky.z) * sun.w;
}

// graphics: the pose of one figure this frame. Shared word for word with
// `figure.wesl` / `figure_prepass.wesl` so shadows and depth match.
//   bit 16 moving: legs swing, body bobs
//   bit 17 quadruped: diagonal leg pairs, faster gait; at rest the head
//          dips and the tail swishes
//   bit 18 at ease: men out of the fight shift their weight and look about
//   bit 19 beating: a drummer's sticks and forearms beat the drum
//   bit 20 flag: the colour's cloth ripples
//   bit 21 still: the fallen, and anything else that must not stir
//   bits 22..30 the musket drill: see `drill_place`
//   bit 31 folk: not a soldier, never drills; then bit 22 is dancing (a man
//          at the bivouac hops and turns) and bit 23 a skirt (walks
//          without swinging legs)
fn fidget(t: f32, seed: f32, rate: f32) -> f32 {
    // Mostly still, now and then a slow movement and back.
    let w = sin(t * rate + seed * 2.7) * 0.5 + 0.5;
    let k = clamp((w - 0.62) / 0.3, 0.0, 1.0);
    return k * k * (3.0 - 2.0 * k);
}

// --- drill: the musket manual (shared word for word with the prepass) ---
// The soldier mesh parks his arms, musket and rammer far above him (y = 20,
// 30, 40, 50; see `meshes::soldier`), each in its own frame. `drill_place`
// puts them where the manual exercise has them this frame.
//   bits 22..23 drill: 0 shouldered, 1 reload cycle, 2 make ready, 3 present
//   bits 24..30 progress through the reload cycle, 0..127
// Keyframes of the reload cycle (times shared with `rl_sim::drill::manual`):
// a = musket centre (x, y, z) and pitch, b = left arm, right arm, body lean,
// musket roll, c = rammer shown, rammer depth.
struct Key {
    t: f32,
    a: vec4<f32>,
    b: vec4<f32>,
};

struct Placed {
    p: vec3<f32>,
    n: vec3<f32>,
};

const SHOULDER_A = vec4<f32>(-0.3, 1.25, 0.02, 0.0);
const SHOULDER_B = vec4<f32>(0.0, 0.0, 0.0, 0.12);
const PRESENT_A = vec4<f32>(-0.1, 1.38, -0.77, -1.5708);
const PRESENT_B = vec4<f32>(1.45, 1.15, 0.0, 0.0);
const FIRE_A = vec4<f32>(-0.1, 1.41, -0.68, -1.40);
const FIRE_B = vec4<f32>(1.3, 1.0, 0.1, 0.0);
const READY_A = vec4<f32>(-0.08, 1.22, -0.32, -0.25);
const READY_B = vec4<f32>(0.9, 0.75, 0.0, 0.0);
const PRIME_A = vec4<f32>(-0.02, 1.05, -0.42, -1.05);
const PRIME_B = vec4<f32>(0.85, 0.55, -0.04, 0.0);
const LOAD_A = vec4<f32>(0.02, 0.74, -0.36, -0.1);

fn drill_key(i: i32) -> Key {
    var keys = array<Key, 15>(
        Key(0.00, FIRE_A, FIRE_B),
        Key(0.05, PRESENT_A, PRESENT_B),
        Key(0.10, READY_A, READY_B),
        Key(0.12, PRIME_A, PRIME_B),
        Key(0.19, PRIME_A, vec4(0.85, 0.35, -0.04, 0.0)),
        Key(0.22, LOAD_A, vec4(0.75, 0.3, -0.06, 0.0)),
        Key(0.27, LOAD_A, vec4(0.75, -0.45, -0.06, 0.0)),
        Key(0.33, LOAD_A, vec4(0.75, 2.0, -0.04, 0.0)),
        Key(0.40, LOAD_A, vec4(0.75, 2.7, -0.03, 0.0)),
        Key(0.70, LOAD_A, vec4(0.75, 2.6, -0.03, 0.0)),
        Key(0.76, LOAD_A, vec4(0.75, 2.3, -0.04, 0.0)),
        Key(0.82, LOAD_A, vec4(0.75, 0.3, -0.04, 0.0)),
        Key(0.88, SHOULDER_A, SHOULDER_B),
        Key(0.94, READY_A, READY_B),
        Key(1.00, PRESENT_A, PRESENT_B),
    );
    return keys[i];
}

fn rot_x(v: vec3<f32>, a: f32) -> vec3<f32> {
    let c = cos(a);
    let s = sin(a);
    return vec3(v.x, v.y * c - v.z * s, v.y * s + v.z * c);
}

fn rot_z(v: vec3<f32>, a: f32) -> vec3<f32> {
    let c = cos(a);
    let s = sin(a);
    return vec3(v.x * c - v.y * s, v.x * s + v.y * c, v.z);
}

fn drill_place(p_in: vec3<f32>, n_in: vec3<f32>, tag: u32, t: f32) -> Placed {
    var out: Placed;
    out.p = p_in;
    out.n = n_in;
    let drill = select((tag >> 22u) & 3u, 0u, (tag & 0x80000000u) != 0u);
    let parked = p_in.y > 15.0;
    if !parked && drill == 0u {
        return out;
    }
    let part = select(0, i32(round(p_in.y / 10.0)), parked);
    let local = p_in - vec3(0.0, f32(part) * 10.0, 0.0);
    let f = f32((tag >> 24u) & 127u) / 127.0;
    let seed = f32(tag & 0xffffu);
    var a = SHOULDER_A;
    var b = SHOULDER_B;
    var ram = 0.0;
    var depth = 0.0;
    if drill == 1u {
        var i = 0;
        loop {
            if i >= 13 || drill_key(i + 1).t > f {
                break;
            }
            i = i + 1;
        }
        let k0 = drill_key(i);
        let k1 = drill_key(i + 1);
        let u = smoothstep(0.0, 1.0, clamp((f - k0.t) / max(k1.t - k0.t, 0.001), 0.0, 1.0));
        a = mix(k0.a, k1.a, u);
        b = mix(k0.b, k1.b, u);
        // Two strokes of the rammer, hand up and down with it.
        if f > 0.38 && f < 0.78 {
            ram = 1.0;
            let r = clamp((f - 0.40) / 0.30, 0.0, 1.0);
            depth = 0.36 * (0.5 - 0.5 * cos(r * 12.566));
            b.y = b.y - depth * 1.1;
        }
    } else if drill == 2u {
        a = READY_A;
        b = READY_B;
    } else if drill == 3u {
        a = PRESENT_A;
        b = PRESENT_B;
        // Holding the aim: a slow small wander of the muzzle.
        a.w = a.w + sin(t * 1.3 + seed) * 0.02;
    }
    if !parked {
        // The body: only the lean.
    } else if part == 2 {
        let r = rot_x(rot_z(local, b.w), a.w);
        out.p = a.xyz + r;
        out.n = rot_x(rot_z(n_in, b.w), a.w);
    } else if part == 3 || part == 4 {
        let right = part == 4;
        let swing = select(b.x, b.y, right);
        // Arms come in toward the musket as they come up.
        let inward = 0.3 * smoothstep(0.3, 1.2, abs(swing)) * select(1.0, -1.0, right);
        let pivot = vec3(select(-0.25, 0.25, right), 1.3, -0.02);
        out.p = pivot + rot_z(rot_x(local, swing), inward);
        out.n = rot_z(rot_x(n_in, swing), inward);
    } else {
        // The rammer: above the muzzle while ramming, else folded away.
        let muzzle = a.xyz + rot_x(rot_z(vec3(0.0, 0.72, 0.0), b.w), a.w);
        out.p = muzzle + vec3(0.0, 0.4 - depth, 0.0) + local * ram;
        out.n = n_in;
    }
    // Recoil and the lean of the loading: the body above the hips leans.
    if abs(b.z) > 0.001 && out.p.y > 0.85 {
        out.p = vec3(0.0, 0.85, 0.0) + rot_x(out.p - vec3(0.0, 0.85, 0.0), b.z);
        out.n = rot_x(out.n, b.z);
    }
    return out;
}
// --- end drill ---

fn pose(p_in: vec3<f32>, tag: u32, t: f32) -> vec3<f32> {
    var p = drill_place(p_in, vec3<f32>(0.0, 1.0, 0.0), tag, t).p;
    if (tag & 0x200000u) != 0u {
        return p;
    }
    let seed = f32(tag & 0xffffu);
    let moving = (tag & 0x10000u) != 0u;
    let quad = (tag & 0x20000u) != 0u;
    let ease = (tag & 0x40000u) != 0u;
    let beat = (tag & 0x80000u) != 0u;
    if (tag & 0x100000u) != 0u {
        if p.y > 2.05 && p.x > 0.02 {
            p.z = p.z + sin(p.x * 3.2 - t * 3.6 + seed) * 0.11 * p.x + sin(p.x * 7.0 - t * 6.1) * 0.02 * p.x;
            p.y = p.y - p.x * p.x * 0.03 * (1.0 + sin(t * 0.9 + seed));
        }
        return p;
    }
    if (tag & 0x80400000u) == 0x80400000u {
        // A jig: hop on the beat, turn about, arms out.
        let hop = abs(sin(t * 5.5 + seed));
        if p.y > 0.8 && abs(p.x) > 0.18 && p.y < 1.4 {
            p.y = p.y + 0.18 * (abs(p.x) - 0.18) / 0.1 * hop;
        }
        let a = t * 1.7 + seed;
        let c = cos(a);
        let s = sin(a);
        p = vec3(p.x * c + p.z * s, p.y + hop * 0.12, -p.x * s + p.z * c);
        return p;
    }
    if beat && p.z < -0.18 && p.y > 1.02 {
        let side = select(0.0, 1.6, p.x > 0.0);
        p.y = p.y + max(sin(t * 10.0 + side), 0.0) * 0.07;
    }
    if moving {
        let rate = select(7.0, 11.0, quad);
        let ph = t * rate + seed * 0.37;
        let hip = select(0.77, 0.84, quad);
        if p.y < hip && (tag & 0x80800000u) != 0x80800000u {
            var side = select(-1.0, 1.0, p.x > 0.0);
            var pivot_z = 0.0;
            if quad {
                side = side * select(-1.0, 1.0, p.z > 0.0);
                pivot_z = select(-0.65, 0.6, p.z > 0.0);
            }
            let a = sin(ph) * figure.gait.x * side;
            let c = cos(a);
            let s = sin(a);
            let dy = p.y - hip;
            let dz = p.z - pivot_z;
            p = vec3(p.x, hip + dy * c - dz * s, pivot_z + dy * s + dz * c);
        }
        p.y = p.y + abs(sin(ph)) * figure.gait.y;
        return p;
    }
    if quad {
        // A horse at rest drops its head to crop and tosses it, and swishes.
        if p.z < -0.55 && p.y > 1.2 {
            let a = 0.45 * fidget(t, seed, 0.17) - 0.06 * fidget(t, seed + 3.0, 0.53);
            let c = cos(a);
            let s = sin(a);
            let dy = p.y - 1.25;
            let dz = p.z + 0.6;
            p = vec3(p.x, 1.25 + dy * c + dz * s, -0.6 - dy * s + dz * c);
        }
        if p.z > 0.86 && p.y < 1.42 {
            p.x = p.x + sin(t * 2.3 + seed) * 0.09 * (1.42 - p.y) * (0.3 + fidget(t, seed, 0.4));
        }
        return p;
    }
    // On foot and standing: a slow breath and sway for everyone; men at ease
    // shift their weight from foot to foot and turn their heads.
    let calm = select(0.4, 1.0, ease);
    if p.y > 1.36 && abs(p.x) < 0.23 {
        let look = (fidget(t, seed, 0.13) - fidget(t, seed + 5.0, 0.11)) * 0.6 * calm + sin(t * 0.3 + seed) * 0.05;
        let c = cos(look);
        let s = sin(look);
        p = vec3(p.x * c + p.z * s, p.y, -p.x * s + p.z * c);
    }
    if p.y > 0.9 {
        p.y = p.y + sin(t * 1.6 + seed * 0.9) * 0.006;
    }
    let lean = sin(t * 0.55 + seed * 1.3) * 0.012 + (fidget(t, seed + 1.0, 0.09) - fidget(t, seed + 7.0, 0.07)) * 0.05 * calm;
    let lc = cos(lean);
    let ls = sin(lean);
    p = vec3(p.x * lc - p.y * ls, p.x * ls + p.y * lc, p.z);
    return p;
}

@vertex
fn vertex(vin: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let v = decompress_vertex(vin, vin.instance_index);
    let tag = mesh_functions::get_tag(vin.instance_index);
    let p = pose(v.position, tag, globals.time);

    let world_from_local = mesh_functions::get_world_from_local(vin.instance_index);
    out.world_position = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(p, 1.0));
    out.position = position_world_to_clip(out.world_position.xyz);
@if(VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(drill_place(v.position, v.normal, tag, globals.time).n, vin.instance_index);
@if(VERTEX_COLORS) {
    // Hand-painted figures: each one's paint is a touch lighter or darker.
    var shade = 0.9 + 0.16 * fract(f32(tag & 0xffffu) * 0.6180339);
    // graphics: under a passing cloud.
    shade = shade * (1.0 - cloud_shade(world_from_local[3].xyz, sky, sun));
    out.color = vec4(v.color.rgb * shade, v.color.a);
}
@if(VERTEX_UVS_A)
    out.uv = v.uv;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vin.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vin.instance_index, world_from_local[3]);
    return out;
}

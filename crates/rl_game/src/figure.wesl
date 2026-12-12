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
//   bit 22 dancing: a man at the bivouac hops and turns to the singing
//   bit 23 skirt: walks without swinging legs (the skirt hides them)
fn fidget(t: f32, seed: f32, rate: f32) -> f32 {
    // Mostly still, now and then a slow movement and back.
    let w = sin(t * rate + seed * 2.7) * 0.5 + 0.5;
    let k = clamp((w - 0.62) / 0.3, 0.0, 1.0);
    return k * k * (3.0 - 2.0 * k);
}

fn pose(p_in: vec3<f32>, tag: u32, t: f32) -> vec3<f32> {
    var p = p_in;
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
    if (tag & 0x400000u) != 0u {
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
        if p.y < hip && (tag & 0x800000u) == 0u {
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
    out.world_normal = mesh_functions::mesh_normal_local_to_world(v.normal, vin.instance_index);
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

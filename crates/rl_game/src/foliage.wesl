// graphics: foliage vertex shader: the trees bend in the wind and darken
// under passing clouds. Vertex colour alpha carries how far up the tree a
// vertex is (terrain::tree_mesh); the colour is drawn opaque.
import bevy_pbr::render::{
    mesh_functions,
    forward_io::{Vertex, VertexOutput, decompress_vertex},
    view_transformations::position_world_to_clip,
    mesh_view_bindings::globals,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> sky: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> sun: vec4<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var<uniform> wind: vec4<f32>;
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

// graphics: how far a tree bends this moment. Vertex alpha is the height
// up the tree, 0 at the foot to 1 at the crown; gusts roll downwind.
fn sway(p: vec3<f32>, weight: f32, t: f32) -> vec3<f32> {
    let dir = normalize(vec2(wind.x, wind.y) + vec2(1e-4, 0.0));
    let speed = wind.z;
    let roll = dot(p.xz, dir) / 38.0 - t * (0.9 + speed * 0.12);
    let gust = 0.55 + 0.45 * sin(roll) * sin(roll * 0.37 + 1.7);
    let k = weight * weight;
    let lean = k * (0.06 + 0.07 * speed) * gust;
    let shiver = k * (0.03 + 0.012 * speed) * sin(t * (2.1 + speed * 0.2) + p.x * 0.31 + p.z * 0.17);
    let side = vec2(-dir.y, dir.x);
    let d = dir * (lean + shiver * 0.5) + side * shiver;
    return vec3(p.x + d.x, p.y - lean * 0.15, p.z + d.y);
}

@vertex
fn vertex(vin: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let v = decompress_vertex(vin, vin.instance_index);
    let world_from_local = mesh_functions::get_world_from_local(vin.instance_index);
    var weight = 0.0;
@if(VERTEX_COLORS)
    weight = v.color.a;
    let wp = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(v.position, 1.0));
    out.world_position = vec4(sway(wp.xyz, weight, globals.time), 1.0);
    out.position = position_world_to_clip(out.world_position.xyz);
@if(VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(v.normal, vin.instance_index);
@if(VERTEX_COLORS)
    out.color = vec4(v.color.rgb * (1.0 - cloud_shade(wp.xyz, sky, sun)), 1.0);
@if(VERTEX_UVS_A)
    out.uv = v.uv;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vin.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vin.instance_index, world_from_local[3]);
    return out;
}

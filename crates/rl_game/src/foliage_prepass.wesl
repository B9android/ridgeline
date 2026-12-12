// graphics: foliage prepass vertex shader: the same sway as `foliage.wesl`,
// so the depth prepass and the tree shadows bend with what is drawn.
import bevy_pbr::{
    prepass::io::{Vertex, VertexOutput, decompress_vertex},
    render::{
        mesh_functions,
        view_transformations::position_world_to_clip,
    },
};
import bevy_render::globals::Globals;

// The prepass view bind group carries the globals at binding 1.
@group(0) @binding(1) var<uniform> globals: Globals;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var<uniform> wind: vec4<f32>;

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
    var weight = 0.0;
@if(VERTEX_COLORS)
    weight = v.color.a;
    let world_from_local = mesh_functions::get_world_from_local(vin.instance_index);
    let wp = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(v.position, 1.0));
    out.world_position = vec4(sway(wp.xyz, weight, globals.time), 1.0);
    out.position = position_world_to_clip(out.world_position.xyz);
@if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}
@if(VERTEX_UVS_A)
    out.uv = v.uv;
@if(VERTEX_UVS_B)
    out.uv_b = v.uv_b;
@if(NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(v.normal, vin.instance_index);
@if(NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_TANGENTS)
    out.world_tangent = mesh_functions::mesh_tangent_local_to_world(world_from_local, v.tangent, vin.instance_index);
@if(VERTEX_COLORS)
    out.color = v.color;
@if(MOTION_VECTOR_PREPASS) {
    out.previous_world_position = out.world_position;
}
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vin.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vin.instance_index, world_from_local[3]);
    return out;
}

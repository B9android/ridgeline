// Figure prepass vertex shader: the same marching gait as `figure.wesl`, for
// the depth prepass and the shadow maps, so marching legs swing in their
// shadows too and the depth the tilt-shift reads matches what is drawn.
import bevy_pbr::{
    prepass::io::{Vertex, VertexOutput, decompress_vertex},
    render::{
        mesh_functions,
        view_transformations::position_world_to_clip,
    },
};
import bevy_render::globals::Globals;

struct FigureParams {
    // x: leg swing amplitude (radians), y: bob height (m)
    gait: vec4<f32>,
};

// The prepass view bind group carries the globals at binding 1.
@group(0) @binding(1) var<uniform> globals: Globals;
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> figure: FigureParams;

fn gait(p_in: vec3<f32>, tag: u32) -> vec3<f32> {
    var p = p_in;
    let moving = (tag & 0x10000u) != 0u;
    let quad = (tag & 0x20000u) != 0u;
    if moving {
        let rate = select(7.0, 11.0, quad);
        let ph = globals.time * rate + f32(tag & 0xffffu) * 0.37;
        let hip = select(0.77, 0.84, quad);
        if p.y < hip {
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
    }
    return p;
}

@vertex
fn vertex(vin: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let v = decompress_vertex(vin, vin.instance_index);
    let tag = mesh_functions::get_tag(vin.instance_index);
    let p = gait(v.position, tag);
    let world_from_local = mesh_functions::get_world_from_local(vin.instance_index);
    out.world_position = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(p, 1.0));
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
    let prev_model = mesh_functions::get_previous_world_from_local(vin.instance_index);
    out.previous_world_position = mesh_functions::mesh_position_local_to_world(prev_model, vec4<f32>(p, 1.0));
}
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = vin.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(
        vin.instance_index, world_from_local[3]);
    return out;
}

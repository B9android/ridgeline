// Figure vertex shader: Bevy's mesh vertex stage plus a marching gait.
// Every figure of one type shares a mesh and this material, so Bevy draws
// them all in one instanced batch. The per-figure MeshTag carries:
//   bits 0..15  a phase seed, so files don't step in lockstep
//   bit 16      moving (legs swing, body bobs)
//   bit 17      quadruped (diagonal leg pairs, faster gait)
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

@vertex
fn vertex(vin: Vertex) -> VertexOutput {
    var out: VertexOutput;
    let v = decompress_vertex(vin, vin.instance_index);
    let tag = mesh_functions::get_tag(vin.instance_index);
    let moving = (tag & 0x10000u) != 0u;
    let quad = (tag & 0x20000u) != 0u;
    var p = v.position;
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

    let world_from_local = mesh_functions::get_world_from_local(vin.instance_index);
    out.world_position = mesh_functions::mesh_position_local_to_world(world_from_local, vec4<f32>(p, 1.0));
    out.position = position_world_to_clip(out.world_position.xyz);
@if(VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(v.normal, vin.instance_index);
@if(VERTEX_COLORS) {
    // Hand-painted figures: each one's paint is a touch lighter or darker.
    let shade = 0.9 + 0.16 * fract(f32(tag & 0xffffu) * 0.6180339);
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

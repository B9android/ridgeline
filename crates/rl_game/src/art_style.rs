//! Art-style prototypes (`--style <name>`): one full-screen pass after
//! tonemapping that re-draws the finished frame as a painting, a print or
//! pixel art. It reads the colour and the depth prepass, so it can find
//! silhouettes (ink lines), ground vs. sky, and world positions (pigment and
//! flock anchored to the land, not the screen).
//!
//! Styles: `polished` (finished low poly), `diorama`, `watercolour`,
//! `engraving` (hand-coloured print), `pixel`, `ligne` (ligne-claire cel),
//! `photo` (film and lens look on the same models). Chosen in the book of
//! orders (Esc) under 'Art style', or with `--style` at launch.
//! Without `--style` nothing is added and the frame is untouched.
//!
//! Prototype only: written for side-by-side screenshots. The pass is modelled
//! on Bevy's `FullscreenMaterialPlugin`, plus the depth texture.

use crate::{GameSet, Launch};
use bevy::{
    core_pipeline::{Core3d, Core3dSystems, FullscreenShader, tonemapping::tonemapping},
    prelude::*,
    render::{
        Render, RenderApp, RenderStartup, RenderSystems,
        camera::ExtractedCamera,
        extract_component::{ComponentUniforms, DynamicUniformIndex, ExtractComponent, ExtractComponentPlugin, UniformComponentPlugin},
        render_resource::{
            BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, CachedRenderPipelineId, ColorTargetState, ColorWrites,
            FragmentState, Operations, PipelineCache, RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor,
            ShaderStages, ShaderType, TextureFormat, TextureSampleType,
            binding_types::{texture_2d, texture_depth_2d, uniform_buffer},
        },
        renderer::{RenderContext, RenderDevice, ViewQuery},
        view::{ExtractedView, ViewTarget},
    },
    core_pipeline::prepass::ViewPrepassTextures,
};
use std::collections::HashMap;

pub const STYLES: [&str; 9] = ["none", "polished", "diorama", "watercolour", "engraving", "pixel", "ligne", "photo", "texel"];

/// Style index for the shader, from the `--style` name.
pub fn style_index(name: &str) -> Option<u32> {
    let name = if name == "watercolor" { "watercolour" } else { name };
    STYLES.iter().position(|s| *s == name).map(|i| i as u32)
}

/// The per-camera uniform. `mode` picks the style in the shader.
#[derive(Component, Clone, Copy, ShaderType, Default, ExtractComponent)]
#[extract_app(RenderApp)]
pub struct ArtStyle {
    /// Render-space position from clip space (for world-anchored textures).
    pub world_from_clip: Mat4,
    /// x: mode, y: time (s), z: near plane, w: pixel size (pixel style).
    pub params: Vec4,
    /// Viewport size in pixels (xy), camera distance to focus (z).
    pub size: Vec4,
    /// Clip space from render space (texel style: re-projects texel centres).
    pub clip_from_world: Mat4,
    /// Texel style: the probe origin (xyz, render space, snapped to a world
    /// grid) and texels per cube face (w).
    pub probe: Vec4,
    /// Texel style: the previous probe origin (xyz) and the crossfade (w, 0..1).
    pub probe_prev: Vec4,
    /// Texel style: the probe's axes (right, up, forward) now and before.
    pub probe_basis: Mat4,
    pub probe_basis_prev: Mat4,
}

/// Texel style: where the probe sits. It only moves when the camera leaves
/// its grid cell; then the old and new grids crossfade by an ordered dither.
#[derive(Component, Default)]
struct TexelProbe {
    origin: Vec3,
    prev: Vec3,
    /// Snapped yaw and pitch of the probe's view, now and before.
    aim: Vec2,
    prev_aim: Vec2,
    fade: f32,
    step: f32,
    init: bool,
}

/// Probe axes (right, up, forward) for a snapped yaw and pitch.
fn probe_basis(aim: Vec2) -> Mat4 {
    let (sy, cy) = aim.x.sin_cos();
    let (sp, cp) = aim.y.sin_cos();
    let f = Vec3::new(cp * cy, sp, cp * sy);
    let r = f.cross(Vec3::Y).normalize();
    let u = r.cross(f);
    Mat4::from_cols(r.extend(0.0), u.extend(0.0), f.extend(0.0), Vec4::W)
}

pub struct ArtStylePlugin;

impl Plugin for ArtStylePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((ExtractComponentPlugin::<ArtStyle>::default(), UniformComponentPlugin::<ArtStyle>::default()))
            .add_systems(Update, (attach, update, hide_hud).chain().in_set(GameSet::Present).after(crate::camera::camera_control));
        bevy::asset::embedded_asset!(app, "art_style.wgsl");
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(Render, prepare_pipelines.in_set(RenderSystems::Prepare))
            .add_systems(Core3d, art_style_pass.after(tonemapping).in_set(Core3dSystems::PostProcess));
    }
}

/// The chosen style, an index into `STYLES`. Low poly (`none`) by default;
/// `--style` sets it at launch and the book of orders (Esc) changes it in
/// game. Nothing is added to the camera until a style is chosen.
#[derive(Resource, Clone, Copy, Default)]
pub struct ArtStyleChoice(pub u32);

/// Names shown in the book of orders, in `STYLES` order.
pub const STYLE_LABELS: [&str; 9] = ["Low poly", "Polished", "Diorama", "Watercolour", "Engraving", "Pixel", "Ligne claire", "Photo", "Texel pixel"];

/// Put the chosen style on the battle camera.
fn attach(
    launch: Res<Launch>,
    choice: Option<Res<ArtStyleChoice>>,
    mut cams: Query<(Entity, Option<&mut ArtStyle>), With<Camera3d>>,
    mut commands: Commands,
) {
    let mode = match choice {
        Some(c) => c.0,
        None => {
            let m = launch.style.as_deref().and_then(style_index).unwrap_or(0);
            commands.insert_resource(ArtStyleChoice(m));
            m
        }
    };
    for (e, st) in &mut cams {
        match st {
            Some(mut st) => {
                if st.params.x != mode as f32 {
                    st.params.x = mode as f32;
                }
            }
            // The pass reads a plain (single-sample) depth texture, hence MSAA off.
            None if mode != 0 => {
                commands.entity(e).insert((Msaa::Off, ArtStyle { params: Vec4::new(mode as f32, 0.0, 0.3, 4.0), ..default() }));
            }
            None => {}
        }
    }
}

fn update(
    time: Res<Time>,
    rig: Option<Res<crate::camera::CamRig>>,
    mut cams: Query<(Entity, &Camera, &GlobalTransform, &mut ArtStyle, Option<&mut TexelProbe>)>,
    mut commands: Commands,
) {
    for (e, cam, gt, mut st, probe) in &mut cams {
        let clip_from_world = cam.clip_from_view() * gt.affine().inverse();
        st.world_from_clip = Mat4::from(clip_from_world).inverse();
        st.clip_from_world = Mat4::from(clip_from_world);
        st.params.y = time.elapsed_secs();
        if let Some(sz) = cam.physical_viewport_size() {
            st.size.x = sz.x as f32;
            st.size.y = sz.y as f32;
        }
        let dist = rig.as_ref().map(|r| r.dist).unwrap_or(200.0);
        st.size.z = dist;
        let name = STYLES[st.params.x as usize];
        // Camera tweaks per style (depth of field is re-inserted every frame
        // by the camera rig, so override it here, after it).
        match name {
            // A tabletop model: strong tilt-shift.
            "diorama" => {
                commands.entity(e).insert(bevy::post_process::dof::DepthOfField {
                    mode: bevy::post_process::dof::DepthOfFieldMode::Bokeh,
                    focal_distance: dist,
                    aperture_f_stops: (0.7 / dist).max(0.0002),
                    ..default()
                });
            }
            // Paintings and prints are sharp all over; pixel art too.
            "watercolour" | "engraving" | "pixel" | "ligne" | "texel" => {
                commands.entity(e).remove::<bevy::post_process::dof::DepthOfField>();
            }
            _ => {}
        }
        if name == "texel" {
            let Some(mut pr) = probe else {
                commands.entity(e).insert(TexelProbe::default());
                continue;
            };
            texel_probe(&mut pr, &mut st, cam, gt.translation(), gt.forward().as_vec3(), dist, time.delta_secs());
        }
    }
}

/// Texel splatting, in screen space (after Ebert 2026, "Texel Splatting:
/// Perspective-Stable 3D Pixel Art"): the pixel grid is a fixed fan of rays
/// from a probe origin snapped to a world grid, not the screen. While the
/// camera stays in one cell every texel is the same ray from the same point,
/// so it stays on the same bit of ground or coat as the camera pans, turns
/// or zooms: no crawl. The paper uses a cube map for the fan; here it is one
/// image plane facing the camera's view snapped to 0.15 rad of yaw and
/// 0.1 rad of pitch, so texels at the centre are exactly the chosen size (a
/// cube face makes them up to half as big off its centre). Leaving the cell
/// or the snapped aim swaps grids under an ordered dither.
fn texel_probe(pr: &mut TexelProbe, st: &mut ArtStyle, cam: &Camera, eye: Vec3, fwd: Vec3, dist: f32, dt: f32) {
    // Cell size grows with zoom, in powers of two so it changes rarely.
    let step = 2f32.powf((dist * 0.05).max(1.0).log2().round());
    let snap = (eye / step).round() * step;
    let (ys, ps) = (0.15, 0.1);
    let aim = Vec2::new((fwd.z.atan2(fwd.x) / ys).round() * ys, (fwd.y.clamp(-1.0, 1.0).asin() / ps).round() * ps);
    if !pr.init {
        *pr = TexelProbe { origin: snap, prev: snap, aim, prev_aim: aim, fade: 1.0, step, init: true };
    } else if pr.fade >= 1.0 && (snap != pr.origin || step != pr.step || aim != pr.aim) {
        pr.prev = pr.origin;
        pr.prev_aim = pr.aim;
        pr.origin = snap;
        pr.aim = aim;
        pr.step = step;
        pr.fade = 0.0;
    } else if pr.fade < 1.0 {
        pr.fade = (pr.fade + dt / 0.35).min(1.0);
    }
    // Texels per unit of tan on the probe plane, so one texel spans `cell`
    // screen pixels at the centre: height * cot(fov / 2) / (2 * cell).
    let h = st.size.y.max(1.0);
    let cell = (st.params.w * st.size.x / 1600.0).round().max(2.0);
    let k = h * cam.clip_from_view().y_axis.y / (2.0 * cell);
    st.probe = pr.origin.extend(k);
    st.probe_prev = pr.prev.extend(pr.fade);
    st.probe_basis = probe_basis(pr.aim);
    st.probe_basis_prev = probe_basis(pr.prev_aim);
}

/// `--no-hud`: hide the parchment panels so the 3D view can be compared.
fn hide_hud(launch: Res<Launch>, mut nodes: Query<&mut Visibility, (With<Node>, Without<ChildOf>)>) {
    if !launch.no_hud {
        return;
    }
    for mut v in &mut nodes {
        *v = Visibility::Hidden;
    }
}

#[derive(Resource)]
struct ArtStylePipeline {
    layout: BindGroupLayoutDescriptor,
    shader: Handle<Shader>,
    vertex: bevy::render::render_resource::VertexState,
    ids: HashMap<TextureFormat, CachedRenderPipelineId>,
}

fn init_pipeline(mut commands: Commands, asset_server: Res<AssetServer>, fullscreen: Res<FullscreenShader>) {
    let layout = BindGroupLayoutDescriptor::new(
        "art_style_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (texture_2d(TextureSampleType::Float { filterable: true }), texture_depth_2d(), uniform_buffer::<ArtStyle>(true)),
        ),
    );
    commands.insert_resource(ArtStylePipeline {
        layout,
        shader: asset_server.load("embedded://ridgeline_game/art_style.wgsl"),
        vertex: fullscreen.to_vertex_state(),
        ids: HashMap::new(),
    });
}

#[derive(Component)]
struct ArtStylePipelineId(CachedRenderPipelineId);

fn prepare_pipelines(
    mut commands: Commands,
    cache: Res<PipelineCache>,
    mut p: ResMut<ArtStylePipeline>,
    views: Query<(Entity, &ExtractedView), (With<ExtractedCamera>, With<ArtStyle>)>,
) {
    for (e, view) in &views {
        let fmt = view.target_format;
        let id = if let Some(id) = p.ids.get(&fmt) {
            *id
        } else {
            let desc = RenderPipelineDescriptor {
                label: Some("art_style_pipeline".into()),
                layout: vec![p.layout.clone()],
                vertex: p.vertex.clone(),
                fragment: Some(FragmentState {
                    shader: p.shader.clone(),
                    targets: vec![Some(ColorTargetState { format: fmt, blend: None, write_mask: ColorWrites::ALL })],
                    ..default()
                }),
                ..default()
            };
            let id = cache.queue_render_pipeline(desc);
            p.ids.insert(fmt, id);
            id
        };
        commands.entity(e).insert(ArtStylePipelineId(id));
    }
}

fn art_style_pass(
    view: ViewQuery<(&ViewTarget, &ViewPrepassTextures, &DynamicUniformIndex<ArtStyle>, &ArtStylePipelineId)>,
    cache: Res<PipelineCache>,
    p: Res<ArtStylePipeline>,
    uniforms: Res<ComponentUniforms<ArtStyle>>,
    device: Res<RenderDevice>,
    mut ctx: RenderContext,
) {
    let (target, prepass, index, id) = view.into_inner();
    let Some(pipeline) = cache.get_render_pipeline(id.0) else { return };
    let Some(depth) = prepass.depth_only_view() else { return };
    let Some(binding) = uniforms.uniforms().binding() else { return };
    let post = target.post_process_write();
    let bind_group = device.create_bind_group(
        "art_style_bind_group",
        &cache.get_bind_group_layout(&p.layout),
        &BindGroupEntries::sequential((post.source, depth, binding.clone())),
    );
    let desc = RenderPassDescriptor {
        label: Some("art_style_pass"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: post.destination,
            depth_slice: None,
            resolve_target: None,
            ops: Operations::default(),
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    };
    let mut pass = ctx.command_encoder().begin_render_pass(&desc);
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &bind_group, &[index.index()]);
    pass.draw(0..3, 0..1);
}

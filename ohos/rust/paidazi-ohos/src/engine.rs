//! The Paidazi (Bevy) app on the XComponent surface.

use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use bevy::core_pipeline::Core3d;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::camera::CameraRenderGraph;
use bevy::render::settings::{Backends, RenderCreation, WgpuFeatures, WgpuSettings};
use bevy::text::FontSize;
use bevy::window::{CursorMoved, Window, WindowPlugin};
use bevy::input::mouse::MouseButton;
use bevy::asset::{Asset, AssetPlugin};
use bevy::pbr::{
    Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin, StandardMaterial,
};
use bevy::render::material_bind_groups::FallbackBuffer;
use bevy::render::mesh::MeshVertexBufferLayoutRef;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    AsBindGroup, AsBindGroupError, BindGroupBuilder, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindlessDescriptor, PreparedBindGroup, RenderPipelineDescriptor,
    SpecializedMeshPipelineError,
};
use bevy::render::render_resource::{BindlessSlabResourceLimit, PipelineCache};
use bevy::render::renderer::RenderDevice;
use bevy::render::storage::GpuShaderBuffer;
use bevy::ecs::system::SystemParamItem;
use bevy::material::AlphaMode;
use bevy::shader::ShaderRef;
use bevy::reflect::TypePath;

static STARTED: AtomicBool = AtomicBool::new(false);

pub fn start() {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    match thread::Builder::new()
        .name("paidazi-loop".to_owned())
        .spawn(run)
    {
        Ok(_) => log::info!("Started the Paidazi Bevy thread"),
        Err(error) => log::error!("Could not start the Bevy thread: {error}"),
    }
}

const ASSET_ROOT: &str = "/data/storage/el2/base/haps/entry/files/assets";

const LITE_SHADER: &str = r#"
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::pbr_fragment;
import bevy_pbr::render::pbr_functions as functions;
import bevy_pbr::render::pbr_lighting as lighting;
import bevy_pbr::render::mesh_view_bindings as view_bindings;
import bevy_pbr::render::clustered_forward as clustering;
import bevy_pbr::render::pbr_ambient as ambient;

@fragment
fn fragment(
    vertex_output: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    var pbr_input = pbr_fragment::pbr_input_from_standard_material(vertex_output, is_front);

    var li: lighting::LightingInput;
    let n = pbr_input.N;
    let v = pbr_input.V;
    let nv = max(dot(n, v), 0.0001);
    let perceptual_roughness = pbr_input.material.perceptual_roughness;
    let roughness = lighting::perceptualRoughnessToRoughness(perceptual_roughness);
    let metallic = pbr_input.material.metallic;
    li.layers[lighting::LAYER_BASE].N = n;
    li.layers[lighting::LAYER_BASE].R = reflect(-v, n);
    li.layers[lighting::LAYER_BASE].NdotV = nv;
    li.layers[lighting::LAYER_BASE].perceptual_roughness = perceptual_roughness;
    li.layers[lighting::LAYER_BASE].roughness = roughness;
    li.P = pbr_input.world_position.xyz;
    li.V = v;
    li.diffuse_color = functions::calculate_diffuse_color(
        pbr_input.material.base_color.rgb,
        metallic,
        0.0,
        0.0,
    );
    li.metallic = metallic;
    li.F0_dielectric = functions::calculate_F0_dielectric(pbr_input.material.reflectance);
    li.F0_metallic = pbr_input.material.base_color.rgb;
    li.F_ab = lighting::F_AB(perceptual_roughness, nv);

    var color = vec3<f32>(0.0);
    let count = view_bindings::lights.n_directional_lights;
    for (var i: u32 = 0u; i < count; i = i + 1u) {
        color += lighting::directional_light(i, &li, true);
    }

    let view_z = dot(vec4<f32>(
        view_bindings::view.view_from_world[0].z,
        view_bindings::view.view_from_world[1].z,
        view_bindings::view.view_from_world[2].z,
        view_bindings::view.view_from_world[3].z
    ), pbr_input.world_position);
    let cluster_index = clustering::view_fragment_cluster_index(
        pbr_input.frag_coord.xy, view_z, pbr_input.is_orthographic);
    let ranges = clustering::unpack_clusterable_object_index_ranges(cluster_index);

    for (var i: u32 = ranges.first_point_light_index_offset;
            i < ranges.first_spot_light_index_offset; i = i + 1u) {
        let light_id = clustering::get_clusterable_object_id(i);
        let contrib = lighting::point_light(light_id, &li, true, true);
        color += contrib;
    }
    for (var i: u32 = ranges.first_spot_light_index_offset;
            i < ranges.first_rect_light_index_offset; i = i + 1u) {
        let light_id = clustering::get_clusterable_object_id(i);
        let contrib = lighting::spot_light(light_id, &li, true);
        color += contrib;
    }

    color += ambient::ambient_light(
        pbr_input.world_position,
        pbr_input.N,
        pbr_input.V,
        nv,
        li.diffuse_color,
        functions::calculate_F0(pbr_input.material.base_color.rgb, metallic, pbr_input.material.reflectance),
        perceptual_roughness,
        vec3<f32>(1.0),
    );

    let lit = color + pbr_input.material.emissive.rgb * pbr_input.material.base_color.a;
    var out: FragmentOutput;
    out.color = functions::main_pass_post_lighting_processing(
        pbr_input,
        vec4<f32>(lit, pbr_input.material.base_color.a),
    );
    return out;
}
"#;

/// A StandardMaterial look-alike that uses the same material bind group and
/// specialization, but a lean fragment shader. Bevy's stock PBR fragment
/// shader crashes the Maleoon (HarmonyOS) Vulkan shader compiler.
#[derive(Asset, TypePath, Clone)]
struct LiteMaterial(StandardMaterial);

impl AsBindGroup for LiteMaterial {
    type Data = <StandardMaterial as AsBindGroup>::Data;
    type Param = <StandardMaterial as AsBindGroup>::Param;

    fn label() -> &'static str {
        <StandardMaterial as AsBindGroup>::label()
    }

    fn as_bind_group(
        &self,
        layout_descriptor: &BindGroupLayoutDescriptor,
        render_device: &RenderDevice,
        pipeline_cache: &PipelineCache,
        fallback_buffer: &FallbackBuffer,
        shader_buffer_assets: &RenderAssets<GpuShaderBuffer>,
        param: &mut SystemParamItem<'_, '_, Self::Param>,
    ) -> Result<PreparedBindGroup, AsBindGroupError> {
        <StandardMaterial as AsBindGroup>::as_bind_group(
            &self.0,
            layout_descriptor,
            render_device,
            pipeline_cache,
            fallback_buffer,
            shader_buffer_assets,
            param,
        )
    }

    fn bind_group_data(&self) -> Self::Data {
        <StandardMaterial as AsBindGroup>::bind_group_data(&self.0)
    }

    fn build_bind_group(
        &self,
        layout: &BindGroupLayout,
        render_device: &RenderDevice,
        param: &mut SystemParamItem<'_, '_, Self::Param>,
        force_no_bindless: bool,
        output: &mut BindGroupBuilder,
    ) -> Result<(), AsBindGroupError> {
        <StandardMaterial as AsBindGroup>::build_bind_group(
            &self.0,
            layout,
            render_device,
            param,
            force_no_bindless,
            output,
        )
    }

    fn bind_group_layout_entries(
        render_device: &RenderDevice,
        force_no_bindless: bool,
    ) -> Vec<BindGroupLayoutEntry> {
        <StandardMaterial as AsBindGroup>::bind_group_layout_entries(render_device, force_no_bindless)
    }

    fn bindless_slot_count() -> Option<BindlessSlabResourceLimit> {
        <StandardMaterial as AsBindGroup>::bindless_slot_count()
    }

    fn bindless_supported(device: &RenderDevice) -> bool {
        <StandardMaterial as AsBindGroup>::bindless_supported(device)
    }

    fn bindless_descriptor() -> Option<BindlessDescriptor> {
        <StandardMaterial as AsBindGroup>::bindless_descriptor()
    }
}

impl Material for LiteMaterial {
    fn vertex_shader() -> ShaderRef {
        ShaderRef::Default
    }

    fn fragment_shader() -> ShaderRef {
        "lite.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode {
        self.0.alpha_mode()
    }

    fn enable_prepass() -> bool {
        false
    }

    fn enable_shadows() -> bool {
        false
    }

    fn specialize(
        pipeline: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        <StandardMaterial as Material>::specialize(
            pipeline,
            descriptor,
            layout,
            MaterialPipelineKey::<StandardMaterial> {
                mesh_key: key.mesh_key,
                bind_group_data: key.bind_group_data,
            },
        )
    }
}

fn run() {
    log::info!("Paidazi OHOS host: starting Bevy PoC");
    let _ = std::fs::create_dir_all(ASSET_ROOT);
    let _ = std::fs::write(format!("{ASSET_ROOT}/lite.wesl"), LITE_SHADER);
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                file_path: ASSET_ROOT.to_owned(),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "牌搭子".to_owned(),
                    ..default()
                }),
                ..default()
            })
            .set(RenderPlugin {
                render_creation: RenderCreation::Automatic(Box::new(WgpuSettings {
                    backends: Some(Backends::VULKAN),
                    features: WgpuFeatures::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES,
                    disabled_features: Some(WgpuFeatures::all()),
                    ..default()
                })),
                synchronous_pipeline_compilation: true,
                ..default()
            })
            .disable::<bevy::log::LogPlugin>(),
    );
    app.add_plugins(MaterialPlugin::<LiteMaterial>::default());
    app.add_systems(Startup, setup);
    app.add_systems(Update, (spin, log_input, frame_log));
    app.add_systems(Last, last_log);
    app.run();
    log::info!("Paidazi Bevy app exited");
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<LiteMaterial>>,
) {
    commands.spawn(AmbientLight {
        color: Color::WHITE,
        brightness: 300.0,
        ..default()
    });
    commands.spawn((
        Name::new("PoC cube"),
        Mesh3d(meshes.add(Cuboid::new(1.2, 1.2, 1.2))),
        MeshMaterial3d(materials.add(LiteMaterial(StandardMaterial {
            base_color: Color::srgb(0.18, 0.55, 0.85),
            ..default()
        }))),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 8_000.0,
            ..default()
        },
        Transform::from_xyz(3.0, 5.0, 2.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Camera3d::default(),
        CameraRenderGraph::new(Core3d),
        Transform::from_xyz(0.0, 1.6, 5.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Text::new("Paidazi OHOS"),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(24.0),
            left: Val::Px(24.0),
            ..default()
        },
        TextFont {
            font_size: FontSize::Px(36.0),
            ..default()
        },
        TextColor(Color::WHITE),
    ));
    log::info!("PoC scene spawned");
}

fn spin(time: Res<Time>, mut cubes: Query<&mut Transform, With<Mesh3d>>) {
    for mut transform in &mut cubes {
        transform.rotate_y(time.delta_secs() * 0.6);
    }
}

fn log_input(
    mut moves: MessageReader<CursorMoved>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut last_log: Local<f32>,
    time: Res<Time>,
) {
    for event in moves.read() {
        if time.elapsed_secs() - *last_log > 0.25 {
            *last_log = time.elapsed_secs();
            log::info!("cursor at {:?}", event.position);
        }
    }
    if buttons.just_pressed(MouseButton::Left) {
        log::info!("mouse left pressed");
    }
}

fn frame_log(mut frames: Local<u32>) {
    *frames += 1;
    if *frames <= 3 || *frames % 60 == 1 {
        log::info!("Update frame {}", *frames);
    }
}

fn last_log(mut frames: Local<u32>) {
    *frames += 1;
    if *frames <= 3 || *frames % 60 == 1 {
        log::info!("Last frame {}", *frames);
    }
}

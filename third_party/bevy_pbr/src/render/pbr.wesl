import package::{
    render::{
        pbr_types,
        pbr_functions::alpha_discard,
        pbr_fragment::pbr_input_from_standard_material,
    },
    decal::clustered::apply_decals,
};

@if(PREPASS_PIPELINE)
import package::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@else
import package::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::main_pass_post_lighting_processing,
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
};
@if(!LEAN_PBR && !PREPASS_PIPELINE) import package::render::pbr_functions::apply_pbr_lighting;
@if(LEAN_PBR && !PREPASS_PIPELINE) import package::render::pbr_functions as functions;
@if(LEAN_PBR && !PREPASS_PIPELINE) import package::render::pbr_lighting as lighting;
@if(LEAN_PBR && !PREPASS_PIPELINE) import package::render::mesh_view_bindings as view_bindings;
@if(LEAN_PBR && !PREPASS_PIPELINE) import package::render::clustered_forward as clustering;
@if(LEAN_PBR && !PREPASS_PIPELINE && ENVIRONMENT_MAP) import package::light_probe::environment_map;
@if(LEAN_PBR && !PREPASS_PIPELINE) import package::render::pbr_ambient as ambient;

@if(VISIBILITY_RANGE_DITHER)
import package::render::pbr_functions::visibility_range_dither;

@if(MESHLET_MESH_MATERIAL_PASS)
import package::meshlet::visibility_buffer_resolve::resolve_vertex_output;

@if(MATERIAL_OIT_ENABLED)
import bevy_core_pipeline::oit::draw::oit_draw;

@if(FORWARD_DECAL)
import package::decal::forward::get_forward_decal_info;

@fragment
fn fragment(
@if(MESHLET_MESH_MATERIAL_PASS)
    @builtin(position) frag_coord: vec4<f32>,
@if(!MESHLET_MESH_MATERIAL_PASS)
    vertex_output: VertexOutput,
@if(!MESHLET_MESH_MATERIAL_PASS)
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
@if(MESHLET_MESH_MATERIAL_PASS)
    let vertex_output = resolve_vertex_output(frag_coord);
@if(MESHLET_MESH_MATERIAL_PASS)
    let is_front = true;

    var in = vertex_output;

    // If we're in the crossfade section of a visibility range, conditionally
    // discard the fragment according to the visibility pattern.
@if(VISIBILITY_RANGE_DITHER)
    visibility_range_dither(in.position, in.visibility_range_dither);

@if(FORWARD_DECAL)
    let forward_decal_info = get_forward_decal_info(in);
@if(FORWARD_DECAL)
    in.world_position = forward_decal_info.world_position;
@if(FORWARD_DECAL)
    in.uv = forward_decal_info.uv;

    // generate a PbrInput struct from the StandardMaterial bindings
    var pbr_input = pbr_input_from_standard_material(in, is_front);

    // alpha discard
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color
    );

    // clustered decals
    apply_decals(&pbr_input);

    // write the gbuffer, lighting pass id, and optionally normal and motion_vector textures
@if(PREPASS_PIPELINE)
    let out = deferred_output(in, pbr_input);
    // in forward mode, we calculate the lit color immediately, and then apply some post-lighting effects here.
    // in deferred mode the lit color and these effects will be calculated in the deferred lighting shader
@if(!PREPASS_PIPELINE)
    var out: FragmentOutput;
@if(!PREPASS_PIPELINE)
    if (pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
@if(LEAN_PBR) out.color = lean_apply_pbr_lighting(pbr_input);
@if(!LEAN_PBR) out.color = apply_pbr_lighting(pbr_input);
    } else {
        out.color = pbr_input.material.base_color;
    }

    // apply in-shader post processing (fog, alpha-premultiply, and also tonemapping, debanding if the camera is non-hdr)
    // note this does not include fullscreen postprocessing effects like bloom.
@if(!PREPASS_PIPELINE)
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);

@if(MATERIAL_OIT_ENABLED) {
    let alpha_mode = pbr_input.material.flags & pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_RESERVED_BITS;
    if alpha_mode == pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_BLEND {
        // The fragments will only be drawn during the oit resolve pass.
        oit_draw(in.position, vec4(out.color.rgb * out.color.a, out.color.a));
        discard;
    }
    // Both `Premultiplied` and `Add` colors are premultiplied in `premultiply_alpha()`
    if alpha_mode == pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_PREMULTIPLIED
        || alpha_mode == pbr_types::STANDARD_MATERIAL_FLAGS_ALPHA_MODE_ADD {
        // The fragments will only be drawn during the oit resolve pass.
        oit_draw(in.position, out.color);
        discard;
    }
}

@if(FORWARD_DECAL)
        out.color.a = min(forward_decal_info.alpha, out.color.a);

        return out;
}

// HarmonyOS / Maleoon workaround: the stock apply_pbr_lighting shader aborts the
// Maleoon 910 Vulkan shader compiler. This lean version keeps the same lighting
// functions and inputs, minus shadows / environment probes / rect lights.
// Only compiled when LEAN_PBR is defined (set on OHOS in StandardMaterial::specialize);
// desktop keeps the stock apply_pbr_lighting.
@if(LEAN_PBR && !PREPASS_PIPELINE)
fn lean_apply_pbr_lighting(pbr_input: pbr_types::PbrInput) -> vec4<f32> {
    let base_color = pbr_input.material.base_color;
    let metallic = pbr_input.material.metallic;
    let perceptual_roughness = pbr_input.material.perceptual_roughness;
    let roughness = lighting::perceptualRoughnessToRoughness(perceptual_roughness);
    let nv = max(dot(pbr_input.N, pbr_input.V), 0.0001);

    var li: lighting::LightingInput;
    li.layers[lighting::LAYER_BASE].N = pbr_input.N;
    li.layers[lighting::LAYER_BASE].R = reflect(-pbr_input.V, pbr_input.N);
    li.layers[lighting::LAYER_BASE].NdotV = nv;
    li.layers[lighting::LAYER_BASE].perceptual_roughness = perceptual_roughness;
    li.layers[lighting::LAYER_BASE].roughness = roughness;
    li.P = pbr_input.world_position.xyz;
    li.V = pbr_input.V;
    li.diffuse_color = functions::calculate_diffuse_color(base_color.rgb, metallic, 0.0, 0.0);
    li.metallic = metallic;
    li.F0_dielectric = functions::calculate_F0_dielectric(pbr_input.material.reflectance);
    li.F0_metallic = base_color.rgb;
    li.F_ab = lighting::F_AB(perceptual_roughness, nv);

    @if(STANDARD_MATERIAL_CLEARCOAT) {
        let ccr = pbr_input.material.clearcoat_perceptual_roughness;
        li.layers[lighting::LAYER_CLEARCOAT].N = pbr_input.clearcoat_N;
        li.layers[lighting::LAYER_CLEARCOAT].R = reflect(-pbr_input.V, pbr_input.clearcoat_N);
        li.layers[lighting::LAYER_CLEARCOAT].NdotV = max(dot(pbr_input.clearcoat_N, pbr_input.V), 0.0001);
        li.layers[lighting::LAYER_CLEARCOAT].perceptual_roughness = ccr;
        li.layers[lighting::LAYER_CLEARCOAT].roughness = lighting::perceptualRoughnessToRoughness(ccr);
        li.clearcoat_strength = pbr_input.material.clearcoat;
    }

    var direct_light = vec3<f32>(0.0);

    let view_z = dot(vec4<f32>(
        view_bindings::view.view_from_world[0].z,
        view_bindings::view.view_from_world[1].z,
        view_bindings::view.view_from_world[2].z,
        view_bindings::view.view_from_world[3].z
    ), pbr_input.world_position);
    let cluster_index = clustering::view_fragment_cluster_index(
        pbr_input.frag_coord.xy, view_z, pbr_input.is_orthographic);
    var ranges = clustering::unpack_clusterable_object_index_ranges(cluster_index);

    for (var i: u32 = ranges.first_point_light_index_offset;
            i < ranges.first_spot_light_index_offset; i = i + 1u) {
        let light_id = clustering::get_clusterable_object_id(i);
        direct_light += lighting::point_light(light_id, &li, true, true);
    }
    for (var i: u32 = ranges.first_spot_light_index_offset;
            i < ranges.first_rect_light_index_offset; i = i + 1u) {
        let light_id = clustering::get_clusterable_object_id(i);
        direct_light += lighting::spot_light(light_id, &li, true);
    }
    let n_directional_lights = view_bindings::lights.n_directional_lights;
    for (var i: u32 = 0u; i < n_directional_lights; i = i + 1u) {
        direct_light += lighting::directional_light(i, &li, true);
    }

    var indirect_light = vec3<f32>(0.0);
    @if(ENVIRONMENT_MAP) {
        let environment_light = environment_map::environment_map_light(
            &li,
            &ranges,
            false,
        );
        indirect_light += environment_light.diffuse * pbr_input.diffuse_occlusion;
        indirect_light += environment_light.specular * pbr_input.specular_occlusion;
    }

    var color = direct_light + indirect_light;
    color += ambient::ambient_light(
        pbr_input.world_position,
        pbr_input.N,
        pbr_input.V,
        nv,
        li.diffuse_color,
        functions::calculate_F0(base_color.rgb, metallic, pbr_input.material.reflectance),
        perceptual_roughness,
        pbr_input.diffuse_occlusion,
    );
    // The stock function folds exposure into the final color and scales
    // emission by it too; without this the scene is blown out.
    color *= view_bindings::view.exposure;
    var emissive_light = pbr_input.material.emissive.rgb * base_color.a;
    emissive_light *= mix(1.0, view_bindings::view.exposure, pbr_input.material.emissive.a);
    color += emissive_light;
    return vec4<f32>(color, base_color.a);
}

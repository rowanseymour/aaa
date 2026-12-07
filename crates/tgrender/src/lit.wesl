// Lit models: the sun's light as a StandardMaterial takes it, and the
// ambient light reflected at the material's own ambient colour, undamped.
// Shapes that blend while writing depth use it too.

import bevy_pbr::render::{
    mesh_view_bindings::{lights, view},
    pbr_fragment::pbr_input_from_standard_material,
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::{alpha_discard, apply_pbr_lighting, main_pass_post_lighting_processing},
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
};

struct Lit {
    // Ambient reflected as a factor of the base colour (rgb).
    ambient: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> lit: Lit;

@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );
    let base = pbr_input.material.base_color;

    var c = base;
    if (pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        // Bevy's own ambient term goes, for ours.
        pbr_input.diffuse_occlusion = vec3(0.0);
        c = apply_pbr_lighting(pbr_input);
        c = vec4(c.rgb + base.rgb * lit.ambient.rgb * lights.ambient_color.rgb * view.exposure, c.a);
    }
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr_input, c);
    return out;
}

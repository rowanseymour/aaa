// Additive models: lit as lit.wesl lights them, or their colour alone where
// unlit, then scaled by their source factor.

import bevy_pbr::render::{
    mesh_view_bindings::{lights, view},
    pbr_fragment::pbr_input_from_standard_material,
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    pbr_types::STANDARD_MATERIAL_FLAGS_UNLIT_BIT,
};

struct Glow {
    // Ambient reflected as a factor of the base colour (rgb) and source
    // factor (w): 0 one, 1 the colour, 2 alpha.
    params: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> glow: Glow;

@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let base = pbr_input.material.base_color;

    var lit = base.rgb;
    if (pbr_input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) == 0u {
        pbr_input.diffuse_occlusion = vec3(0.0);
        lit = apply_pbr_lighting(pbr_input).rgb
            + base.rgb * glow.params.rgb * lights.ambient_color.rgb * view.exposure;
    }
    let c = saturate(lit);
    var added = c;
    if glow.params.w == 1.0 {
        added = c * c;
    } else if glow.params.w == 2.0 {
        added = c * base.a;
    }

    var out: FragmentOutput;
    // Alpha 1 so the additive blend's premultiply leaves the colour be.
    out.color = main_pass_post_lighting_processing(pbr_input, vec4(added, 1.0));
    return out;
}

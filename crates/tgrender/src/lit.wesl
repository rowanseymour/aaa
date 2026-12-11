// Lit models, lit as lighting.wesl lights them at the material's own
// ambient colour. Shapes that blend while writing depth use it too.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::{alpha_discard, main_pass_post_lighting_processing},
};
import package::lighting::light;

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
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr_input, light(pbr_input, lit.ambient.rgb));
    return out;
}

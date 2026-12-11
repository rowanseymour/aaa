// Additive models: lit as lighting.wesl lights them, then scaled by their
// source factor.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::main_pass_post_lighting_processing,
};
import package::lighting::light;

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
    let pbr_input = pbr_input_from_standard_material(in, is_front);
    let base = pbr_input.material.base_color;
    let c = saturate(light(pbr_input, glow.params.rgb).rgb);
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

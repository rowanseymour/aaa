// Team-coloured models: the texture's alpha says how much of its own colour
// shows, the rest is the owner's; the result is opaque and lit as
// lighting.wesl lights it.

import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::main_pass_post_lighting_processing,
};
import package::lighting::light;

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> team_colour: vec4<f32>;
// Ambient reflected as a factor of the base colour (rgb).
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var<uniform> ambient: vec4<f32>;

@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let base = pbr_input.material.base_color;
    let painted = vec4(mix(team_colour.rgb, base.rgb, base.a), 1.0);
    pbr_input.material.base_color = painted;

    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr_input, light(pbr_input, ambient.rgb));
    return out;
}

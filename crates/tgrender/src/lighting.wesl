// Lighting as the game gives it: the sun's light as a StandardMaterial takes
// it, and the ambient light reflected at `ambient` times the base colour,
// undamped (see lit.rs). Unlit materials show their base colour as it is.

import bevy_pbr::render::{
    mesh_view_bindings::{lights, view},
    pbr_functions::apply_pbr_lighting,
    pbr_types::{PbrInput, STANDARD_MATERIAL_FLAGS_UNLIT_BIT},
};

fn light(input: PbrInput, ambient: vec3<f32>) -> vec4<f32> {
    let base = input.material.base_color;
    if (input.material.flags & STANDARD_MATERIAL_FLAGS_UNLIT_BIT) != 0u {
        return base;
    }
    // Bevy's own ambient term goes, for ours.
    var pbr_input = input;
    pbr_input.diffuse_occlusion = vec3(0.0);
    let c = apply_pbr_lighting(pbr_input);
    return vec4(c.rgb + base.rgb * ambient * lights.ambient_color.rgb * view.exposure, c.a);
}

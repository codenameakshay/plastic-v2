use super::n8_docs_scenes::render_suite;

fn render(name: &str) {
    render_suite("tools/code-render/n10_docs_scenes.mjs", name);
}

#[test]
fn n10_docs_closed_interior_blocks_sun_and_the_practical_lamp_lights_the_room() {
    render("^interior enclosure and lamp$");
}

#[test]
fn n10_docs_window_hdr_reflects_the_room_opening() {
    render("^interior window environment$");
}

#[test]
fn n10_docs_neon_exponential_fog_and_crane_are_visible() {
    render("^city signs, lights, fog and rooftop crane$");
}

#[test]
fn n10_docs_world_window_pitch_is_identical_on_differently_scaled_towers() {
    render("^window pitch survives tower scaling$");
}

#[test]
fn n10_docs_golden_hour_has_terrain_tint_a_downward_dolly_and_a_long_solar_shadow() {
    render("^golden hour terrain, inward and downward dolly, and long shadows$");
}

#[test]
fn n10_docs_solar_disc_and_hdr_highlight_follow_the_key_direction() {
    render("^sky disk and HDR highlight share the key direction$");
}

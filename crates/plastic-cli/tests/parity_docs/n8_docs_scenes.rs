use super::{Fixture, passed, run};
use std::process::Command;

pub(super) fn render_suite(suite: &str, name: &str) {
    let expected_name = name
        .strip_prefix('^')
        .and_then(|name| name.strip_suffix('$'))
        .expect("scene Node test filters must be anchored names");
    let f = Fixture::new();
    let cli = f.command();
    let mut node = Command::new("node");
    let report = passed(run(
        node.current_dir(super::support::repo())
            .envs(
                cli.get_envs()
                    .filter_map(|(key, value)| value.map(|value| (key, value))),
            )
            .env("TMPDIR", &f.dir.0)
            .args([
                "--test",
                "--test-reporter=tap",
                "--test-name-pattern",
                name,
                // Cargo receipts omit standalone *.test.mjs suites.
                suite,
            ]),
        None,
    ));
    let expected_pass = report.lines().any(|line| {
        let Some((_, rest)) = line.split_once(" - ") else {
            return false;
        };
        line.starts_with("ok ") && rest == expected_name
    });
    assert!(
        expected_pass,
        "selected Node test did not run and pass by exact name (or was skipped): {expected_name}\n{report}"
    );
}

#[test]
#[should_panic(expected = "selected Node test did not run and pass")]
fn node_filter_matching_no_tests_fails_closed() {
    render_suite("tools/code-render/n10_docs_scenes.mjs", "^NO_SUCH_TEST$");
}

fn render(name: &str) {
    render_suite("tools/code-render/n8_docs_scenes.mjs", name);
}

#[test]
fn n8_docs_interior_projects_the_window_frame_onto_planks_and_grounds_furniture() {
    render("^interior$");
}

#[test]
fn n8_docs_night_city_draws_instanced_windows_and_wet_street_reflections() {
    render("^night city$");
}

#[test]
fn n8_docs_golden_hour_draws_terrain_instanced_pines_and_a_reflective_sky() {
    render("^outdoor golden hour$");
}

#[test]
fn n8_docs_light_changes_shadow_coverage_softness_bounce_and_exposure() {
    render("^light controls$");
}

#[test]
fn n8_docs_materials_change_reflected_scattered_and_transmitted_light() {
    render("^material controls$");
}

#[test]
fn n8_docs_space_shader_noise_draws_continents_and_clouds() {
    render("^space shaders$");
}

use super::*;

#[test]
fn window_navigation_wraps_and_numeric_selection_reads_the_current_order() {
    let row = |pid, name: &str| OpenEditor { project: PathBuf::from(format!("/{name}.plastic")), name: name.into(), pid };
    let [a, b, c] = [row(10, "A"), row(20, "B"), row(30, "C")];
    let mut windows = [a.clone(), b.clone(), c.clone()];
    for (action, target) in [(ProjectMenu::Next, &b), (ProjectMenu::Previous, &c), (ProjectMenu::WindowIndex(2), &b)] {
        assert_eq!(selection(action, &a.project, &windows).as_ref(), Some(&target.project));
    }
    assert_eq!(selection(ProjectMenu::WindowIndex(9), &a.project, &windows), None);
    assert_eq!(selection(ProjectMenu::Next, &a.project, &windows[..1]), None);
    windows.swap(1, 2);
    assert_eq!(selection(ProjectMenu::Next, &a.project, &windows), Some(c.project.clone()));
    assert_eq!(selection(ProjectMenu::WindowIndex(2), &a.project, &windows), Some(c.project.clone()));
    assert_eq!(switch_request(&c.project), ["app", "switch", "/C.plastic"]);
}

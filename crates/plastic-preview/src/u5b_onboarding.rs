use super::*;
use std::fs;

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("plastic-onboarding-{}", crate::u5_projects::unique_suffix()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn launch(&self) -> Onboarding {
        let mut onboarding = Onboarding::at(Some(&self.0));
        onboarding.load().unwrap();
        onboarding
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn u5b_first_run_completion_and_reset_survive_relaunch() {
    let home = Home::new();
    let support = home.0.join("Library/Application Support/plastic");
    fs::create_dir_all(&support).unwrap();
    let unrelated = support.join("library-root.json");
    fs::write(&unrelated, b"\"/example/My Projects\"").unwrap();

    let mut first_run = home.launch();
    assert!(!first_run.completed);
    first_run.set_completed(true).unwrap();
    let mut restarted = home.launch();
    assert!(restarted.completed, "the welcome must stay dismissed after relaunch");

    restarted.set_completed(false).unwrap();
    assert!(!home.launch().completed, "reset must restore the welcome after relaunch");
    assert_eq!(fs::read(unrelated).unwrap(), b"\"/example/My Projects\"");
}

#[test]
fn u5b_failed_first_run_save_does_not_hide_welcome() {
    let home = Home::new();
    fs::write(home.0.join("Library"), b"not a directory").unwrap();
    let mut onboarding = Onboarding::at(Some(&home.0));
    assert!(onboarding.set_completed(true).is_err());
    assert!(!onboarding.completed);
}

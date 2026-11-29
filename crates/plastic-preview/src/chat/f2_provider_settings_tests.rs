use super::*;
use std::cell::Cell;
use std::os::unix::fs::PermissionsExt;

#[test]
fn f2_saved_disablement_blocks_dispatch_after_reopen() -> Result<()> {
    let scratch = super::super::tests::Scratch::new();
    let setup = Settings::at(Some(&scratch.0))?;
    let launches = Cell::new(0);
    let fake = || {
        launches.set(launches.get() + 1);
        Ok(())
    };
    setup.set(Provider::Claude, false)?;
    let reopened = Settings::at(Some(&scratch.0))?;
    assert!(reopened.dispatch(Provider::Claude, fake).is_err());
    assert_eq!(launches.get(), 0);
    reopened.dispatch(Provider::Codex, fake)?;
    setup.set(Provider::Claude, true)?;
    reopened.dispatch(Provider::Claude, fake)?;
    assert_eq!(launches.get(), 2);
    fs::write(&reopened.0, r#"{"claude":"disabled"}"#)?;
    assert!(reopened.dispatch(Provider::Claude, fake).is_err());
    assert_eq!(launches.get(), 2);
    Ok(())
}

#[test]
fn f2_agent_install_selects_only_the_requested_cask() {
    let brew = Path::new("/fake/brew");
    for (provider, cask) in [
        (Provider::Claude, "claude-code"),
        (Provider::Codex, "codex"),
    ] {
        let command = install_command(brew, provider);
        assert_eq!(command.get_program(), brew.as_os_str());
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            ["install", "--cask", cask]
        );
    }
}

#[test]
fn f2_fallback_provider_uses_its_own_model_and_effort() -> Result<()> {
    use super::super::{Model, models};

    let scratch = super::super::tests::Scratch::new();
    let fake = scratch.0.join("fake-agent");
    fs::write(&fake, include_bytes!("../../tests/chat/fake-agent.sh"))?;
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o700))?;
    let settings = Settings::at(Some(&scratch.0))?;
    settings.set(Provider::Claude, false)?;
    let enabled = settings.enabled()?;
    let available: Vec<_> = PROVIDERS
        .into_iter()
        .filter(|provider| enabled[*provider as usize])
        .map(|provider| (provider, fake.clone()))
        .collect();
    let selected = reconcile(&available, Some(Provider::Claude)).unwrap();
    assert_eq!(selected, Provider::Codex);
    let catalog = models::Catalog::discover(selected, &fake);
    let model = Model::new(Some(selected));
    let preferences = json!({"claude":{"model":"sonnet","effort":"high"},
        "codex":{"model":"fake-codex","effort":"low"}});
    assert_eq!(
        model
            .turn_choice(selected, &preferences, Some(&catalog))
            .unwrap()
            .json(),
        json!({"model":"fake-codex","effort":"low"})
    );
    let unsupported = json!({"codex":{"model":"fake-codex","effort":"high"}});
    assert_eq!(
        model
            .turn_choice(selected, &unsupported, Some(&catalog))
            .unwrap()
            .json(),
        json!({"model":"fake-codex","effort":null})
    );
    Ok(())
}

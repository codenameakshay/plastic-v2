use super::*;

#[test]
fn attachment_paths_reach_the_local_provider_without_import_or_shell_parsing() {
    let fixture = tests::Scratch::new();
    let image = fixture.0.join("reference (wide).PNG");
    std::fs::write(&image, b"not an image").unwrap();
    let mut request = Request {
        provider: Provider::Claude,
        agent: "/bin/false".into(),
        dir: fixture.0.clone(),
        playhead: 4.25,
        selection: vec![],
        session: None,
        choice: Default::default(),
        skills: vec![],
        user: "Match the layout".into(),
        attachments: vec![],
    };
    attachments::add(&mut request.attachments, &[image.clone(), fixture.0.join("missing"), fixture.0.clone(), image.clone()]);
    let paths = serde_json::json!([image.canonicalize().unwrap()]);
    for provider in PROVIDERS {
        request.provider = provider;
        let (command, input) = request.command(Path::new("/bin/false"), "test", None).unwrap();
        let input = match provider {
            Provider::Claude => serde_json::from_str::<serde_json::Value>(&input).unwrap()["message"]["content"][0]["text"]
                .as_str().unwrap().to_owned(),
            Provider::Codex => input,
        };
        assert_eq!(
            input,
            format!("Match the layout\n\nLocal files attached by the editor (references only, not timeline imports): {paths}")
        );
        assert!(!command.get_args().any(|arg| arg == image.as_os_str()));
    }
    assert_eq!(std::fs::read(&image).unwrap(), b"not an image");
}

#[test]
fn only_absolute_local_file_links_offer_a_reveal_target() {
    let paths: Vec<_> = attachments::linked_files(
        "[reference](</tmp/With spaces.png>) [web](<https://example.com/a>) [relative](<../secret>) \
         [network URL](<//example.com/a>) [file URL](<file:///tmp/file.txt>) [second](</tmp/file.txt>)"
    ).collect();
    assert_eq!(paths, [("reference", Path::new("/tmp/With spaces.png")), ("second", Path::new("/tmp/file.txt"))]);
    assert!(attachments::image(Path::new("/tmp/mixed.PNG")));
    assert!(!attachments::image(Path::new("/tmp/mixed.MOV")));
}

#[test]
fn reveal_delegates_only_an_existing_absolute_file_to_the_finder_selector() {
    let fixture = tests::Scratch::new();
    let file = fixture.0.join("Local file.txt");
    let bundle = fixture.0.join("Example.app");
    std::fs::write(&file, b"local reference").unwrap();
    std::fs::create_dir(&bundle).unwrap();
    let network_url = format!("/{}", file.display());
    for invalid in [Path::new("Local file.txt"), Path::new("https://example.com"), Path::new(&network_url), &bundle] {
        assert!(!attachments::reveal(invalid, |_| panic!("must not call Finder")));
    }
    assert!(attachments::reveal(&file, |selected| assert_eq!(selected, file)));
    std::fs::remove_file(&file).unwrap();
    assert!(!attachments::reveal(&file, |_| panic!("file was removed")));
}

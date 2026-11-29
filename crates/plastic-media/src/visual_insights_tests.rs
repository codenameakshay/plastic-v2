use super::*;

#[test]
fn vision_reads_text_from_a_silent_shot() -> Result<()> {
    let fixture = Scratch::new(&std::env::temp_dir())?;
    let root = &fixture.0;
    let bin = compile(include_str!("../../../tools/vision/test_frame.swift"), root, root)?;
    let png = root.join("fixture.png");
    ensure!(Command::new(bin).arg(&png).env("HOME", root)
        .env("PLASTIC_LIBRARY", root.join("library")).status()?.success(), "render Vision test frame");
    let source = root.join("title.mp4");
    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-loop", "1", "-framerate", "10", "-i"])
        .arg(png).args(["-t", "1", "-an", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&source).env("HOME", root).env("PLASTIC_LIBRARY", root.join("library")).output()?;
    ensure!(output.status.success(), "create title clip: {}", String::from_utf8_lossy(&output.stderr));

    let segments = analyze_cached(root, &source, Version::current(), || analyze(&source, root))?;
    assert_eq!(segments.len(), 1, "{segments:?}");
    assert_eq!((segments[0].from, segments[0].to), (0., 1.));
    assert!(segments[0].text.iter().any(|text| text == "PLASTIC"), "{segments:?}");
    assert_eq!(cached_visual_insights(root, &source), Some(segments));
    Ok(())
}

#[test]
fn cache_reuses_results_and_expires_on_source_and_version_changes() -> Result<()> {
    let fixture = Scratch::new(&std::env::temp_dir())?;
    let root = &fixture.0;
    let source = root.join("source");
    let shot = |name: &str| VisualSegment {
        from: 0., to: 1., labels: vec![name.into()], text: vec![],
    };

    fs::write(&source, b"first")?;
    let first = analyze_cached(root, &source, Version::current(), || Ok(vec![shot("first")]))?;
    assert_eq!(cached_visual_insights(root, &source), Some(first.clone()));
    assert_eq!(analyze_cached(root, &source, Version::current(), || {
        anyhow::bail!("same source must not run Vision again")
    })?, first);
    // A new inode with the same bytes still reuses the analysis.
    let identical = root.join("identical");
    fs::write(&identical, b"first")?;
    fs::rename(&identical, &source)?;
    assert_eq!(analyze_cached(root, &source, Version::current(), || {
        anyhow::bail!("identical source contents must reuse Vision results")
    })?, first);
    // Same length and path. Replacing the contents must still expire the result.
    fs::write(&source, b"other")?;
    assert_eq!(cached_visual_insights(root, &source), None);
    let second = analyze_cached(root, &source, Version::current(), || Ok(vec![shot("second")]))?;
    assert_eq!(second, [shot("second")]);

    let helper_change = Version { helper: "changed Swift source".into(), ..Version::current() };
    let third = analyze_cached(root, &source, helper_change, || Ok(vec![shot("third")]))?;
    assert_eq!(third, [shot("third")]);
    assert_eq!(cached_visual_insights(root, &source), None);

    let algorithm_change = Version { algorithm: "changed shot analysis".into(), helper: "changed Swift source".into() };
    assert_eq!(analyze_cached(root, &source, algorithm_change, || Ok(vec![shot("fourth")]))?, [shot("fourth")]);
    Ok(())
}

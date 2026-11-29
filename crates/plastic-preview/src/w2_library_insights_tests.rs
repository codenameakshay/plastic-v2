use super::*;

#[test]
fn mixed_search_shows_and_seeks_each_matching_source_range() -> Result<()> {
    let project: Project = serde_json::from_value(serde_json::json!({
        "id": "project", "name": "Insights fixture",
        "canvas": {"width": 320, "height": 180, "fps": 24, "sample_rate": 48000},
        "media": {
            "dialogue": {"type":"audio", "name":"Dialogue", "path":"Cargo.lock", "duration":10},
            "cutaway": {"type":"video", "name":"Cutaway with failed speech analysis", "path":"Cargo.toml", "duration":10,
                "width":320, "height":180, "has_audio":true}
        },
        "tracks": []
    }))?;
    let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let mut dialogue = ClipInsights::new(project.media["dialogue"].clone(),
        resolve_source(&project, dir, "dialogue", true)?);
    dialogue.speech = Some(Ok(segments(&[
        SpokenWord { text: "Use".into(), start: 1.25, end: 1.5 },
        SpokenWord { text: "Plastic.".into(), start: 1.6, end: 2.5 },
        SpokenWord { text: "Welcome.".into(), start: 7., end: 7.5 },
    ])));
    let source = resolve_source(&project, dir, "cutaway", true)?;
    let cutaway = ClipInsights::new(project.media["cutaway"].clone(), source.clone());
    assert!(can_analyze(&cutaway.media), "silent video needs an Insights action");
    let (send, result) = channel();
    let mut state = Insights {
        clips: BTreeMap::from([("cutaway".into(), cutaway), ("dialogue".into(), dialogue)]),
        pending: Some(InsightJob { id: "cutaway".into(), source,
            kinds: vec![AnalysisKind::Visual, AnalysisKind::Speech], result }),
        ..Insights::default()
    };
    let query = View::search("  pLaStIc  ");
    assert_eq!(state.loading_message(&query), Some("Loading insights"));
    assert_eq!(state.loading_message(&View::Clip("dialogue".into())), None);
    assert_eq!(state.hits(&project, &query, |_| true).count(), 1);
    send.send((AnalysisKind::Visual, Ok(visual_segments(vec![
        VisualSegment { from: 0., to: 3., labels: vec!["city".into()], text: vec![] },
        VisualSegment { from: 3., to: 4.5, labels: vec!["sign".into()], text: vec!["PLASTIC".into()] },
        VisualSegment { from: 4.5, to: 10., labels: vec!["plastic container".into()], text: vec![] },
    ]))))?;
    assert!(state.poll(&project, dir, true));
    send.send((AnalysisKind::Speech, Err(anyhow::anyhow!("Whisper model unavailable"))))?;
    assert!(state.poll(&project, dir, true));

    let mut ranges = Vec::new();
    let mut seeks = Vec::new();
    for (hit, _) in state.hits(&project, &query, |_| true) {
        let request = hit.seek_request();
        ranges.push((hit.id, request.range.clone(), hit.segment.text.as_str()));
        request.show(|id, start| seeks.push((id.to_owned(), start)));
    }
    assert_eq!(ranges, [
        ("cutaway", 3. ..4.5, "sign · PLASTIC"),
        ("cutaway", 4.5..10., "plastic container"),
        ("dialogue", 1.25..2.5, "Use Plastic."),
    ]);
    assert_eq!(seeks, [("cutaway".into(), 3.), ("cutaway".into(), 4.5), ("dialogue".into(), 1.25)]);
    let failures = state.failed_analyses("cutaway");
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].0.label(), "Speech");
    assert!(failures[0].1.contains("Whisper model unavailable"));
    assert_eq!(state.hits(&project, &query, |_| true).count(), 3,
        "a speech analyzer failure must not hide successful visual or other-clip speech rows");
    assert!(state.media_matches("cutaway", &project.media["cutaway"], "plastic"));
    assert!(!state.media_matches("dialogue", &project.media["dialogue"], "city"));
    assert_eq!(state.hits(&project, &query, |asset| matches!(asset.kind, MediaKind::Audio { .. }))
        .map(|(hit, _)| hit.id).collect::<Vec<_>>(), ["dialogue"]);
    drop(send);
    assert!(state.poll(&project, dir, true));
    assert_eq!(state.loading_message(&query), None);
    Ok(())
}

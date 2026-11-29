use super::*;

// Keep the loading receiver connected until the next design state.
pub(crate) struct Loading(#[allow(dead_code)] Sender<(AnalysisKind, Result<Vec<Segment>>)>);

pub(crate) fn show(editor: &mut Preview, state: &str) -> Result<Option<Loading>> {
    let id = "shot-a";
    let media = editor.project.media.get(id).context("insights need the synthetic lead shot")?;
    let source = resolve_source(&editor.project, &editor.dir, id, editor.no_activate)?;
    let mut clip = ClipInsights::new(media.clone(), source.clone());
    let insights = &mut editor.chrome.insights;
    insights.view = Some(View::Clip(id.into()));
    insights.status = None;
    insights.pending = None;
    editor.chrome.library_menu = None;
    let loading = match state {
        "insights-loading" => {
            let (sender, result) = channel();
            insights.pending = Some(InsightJob { id: id.into(), source,
                kinds: vec![AnalysisKind::Visual], result });
            Some(Loading(sender))
        }
        "insights-empty" => None,
        "insights-error" => {
            clip.visual = Some(Err("Frame analysis could not finish. Analyze the clip again.".into()));
            None
        }
        "insights-results" => {
            clip.visual = Some(Ok(vec![
                Segment { from: 0., to: 3.5, text: "Landscape · Teal sky · Wide shot".into() },
                Segment { from: 3.5, to: 7., text: "Landscape · Warm horizon · Slow movement".into() },
            ]));
            None
        }
        _ => anyhow::bail!("unknown design insights state"),
    };
    insights.clips.insert(id.into(), clip);
    Ok(loading)
}

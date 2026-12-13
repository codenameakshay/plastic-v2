use plastic_core::model::{Content, Item, Look, Track};
use plastic_core::motion;
use plastic_core::plan::shows_at_end;
use plastic_core::time::Time;
use std::ops::Range;

pub(crate) struct DrawWindow<'a> {
    pub index: usize,
    pub item: &'a Item,
    pub span: Range<Time>,
    pub transition_in_enabled: bool,
}

/// A bound matte can only duplicate a source clip's coverage. Keep hidden items
/// in the sort because the frame planner uses them to find neighbors.
pub(crate) fn draw_windows(track: &Track) -> impl Iterator<Item = DrawWindow<'_>> {
    let mut items: Vec<_> = track.items.iter().enumerate().filter(|(_, item)| item.bound_matte().is_none()).collect();
    let span_key = |item: &Item| (item.start, item.end);
    items.sort_by_key(|(_, item)| span_key(item));
    let mut last = None;
    let mut previous = None;
    items.into_iter().map(move |(index, item)| {
        if last.is_some_and(|other| span_key(other) < span_key(item)) {
            previous = last;
        }
        last = Some(item);
        let pre_roll = motion::preroll(previous, item).unwrap_or(Time::ZERO);
        let connected_glitch = matches!(item.content, Content::Video { .. } | Content::Image { .. } | Content::Text { .. })
            && look(item).and_then(|l| l.transition_in.as_ref()).is_some_and(|tr| tr.preset == "glitch")
            && previous.is_some_and(|p| !p.hidden && (p.end - item.start).0.abs() <= Time::from_millis(1).0
                && look(p).is_some_and(|l| l.transition_out.is_some()));
        let end = Time(item.end.0.saturating_add(i64::from(shows_at_end(track, item))));
        DrawWindow { index, item, span: item.start - pre_roll..end, transition_in_enabled: !connected_glitch }
    })
}

pub(crate) fn look(item: &Item) -> Option<&Look> {
    match &item.content {
        Content::Video { look, .. } | Content::Image { look, .. } | Content::Code { look, .. } | Content::Text { look, .. } => Some(look),
        _ => None,
    }
}

#[derive(serde::Serialize)]
pub(crate) struct LookWarning {
    pub item: String,
    pub graphic: String,
    pub error: String,
}

/// Render a saved frame. Retry each graphic on its own if prerendering fails.
/// Export continues to use the strict prerender path.
pub(crate) fn render_look_frame(
    frames: &mut plastic_render::export::Frames,
    frame: u64,
    root: &std::path::Path,
) -> anyhow::Result<(Vec<u8>, Vec<LookWarning>)> {
    use plastic_core::plan::{Source, plan_code_frame};
    use plastic_media::cancel::Cancel;
    use plastic_render::export::prerender_code;
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;

    let cancel = Cancel::new();
    plastic_render::export::prerender_retime(frames, frame..frame + 1, &cancel)?;
    let warm = |frames: &mut _| prerender_code(frames, frame..frame + 1, root, 1, &cancel);
    if warm(frames).is_ok() {
        return Ok((frames.render(frame)?.to_vec(), Vec::new()));
    }
    let original = frames.project.clone();
    let mut graphics = BTreeMap::<_, Vec<_>>::new();
    for layer in plan_code_frame(&original, frame) {
        if let Source::Code { media, at } = layer.source {
            graphics.entry((media, at)).or_default().push(layer.item.id.as_str());
        }
    }
    let select = |hide: &dyn Fn(&str) -> bool| {
        let mut project = (*original).clone();
        for item in project.tracks.iter_mut().flat_map(|track| &mut track.items) {
            if matches!(item.content, Content::Code { .. }) && hide(&item.id) {
                item.hidden = true;
            }
        }
        Arc::new(project)
    };
    let mut omitted = BTreeSet::new();
    let mut warnings = Vec::new();
    for ((media, _), items) in graphics {
        // Identical media at identical graphic times share a cache entry.
        frames.set_project(select(&|id| id != items[0]));
        if let Err(error) = warm(frames) {
            let graphic = original.media.get(media).map_or(media, |entry| &entry.name);
            let error = format!("{error:#}");
            for item in items {
                omitted.insert(item);
                warnings.push(LookWarning { item: item.into(), graphic: graphic.into(), error: error.clone() });
            }
        }
    }
    frames.set_project(select(&|id| omitted.contains(id)));
    let result = frames.render(frame).map(|rgba| (rgba.to_vec(), warnings));
    frames.set_project(original);
    result
}

/// `look --against`: the reference's frame at the same times, scored against ours.
pub(crate) const AGAINST_COLUMNS: usize = 10;

#[derive(Debug, PartialEq)]
pub(crate) enum Cell {
    Reference(usize),
    Project(usize),
    Blank,
}

/// Cells of the before/after sheet, row by row. A band is up to `max_columns` times wide: its reference
/// row, then its project row, so one column is one time. More times wrap into more bands. The last band
/// is padded with blanks so every row has the same number of columns.
pub(crate) fn against_layout(times: usize, max_columns: usize) -> (usize, Vec<Cell>) {
    let columns = times.min(max_columns).max(1);
    let mut cells = Vec::new();
    for band in (0..times).step_by(columns) {
        for row in [Cell::Reference, Cell::Project] {
            cells.extend((band..band + columns).map(|i| if i < times { row(i) } else { Cell::Blank }));
        }
    }
    (columns, cells)
}

pub(crate) struct Against {
    path: std::path::PathBuf,
    offset: f64,
    /// Seconds of picture; None for a still image, which has the same frame at every time.
    length: Option<f64>,
}

pub(crate) struct Pair {
    /// The reference frame, scaled like the project frame; None when it could not be read.
    pub frame: Option<std::path::PathBuf>,
    pub report: serde_json::Value,
}

impl Against {
    pub(crate) fn open(file: &str, offset: f64) -> anyhow::Result<Self> {
        anyhow::ensure!(offset.is_finite(), "--against-offset must be a finite number of seconds");
        let path = std::path::PathBuf::from(crate::shellexpand_home(file));
        let info = plastic_media::probe::probe(&path).map_err(|e| anyhow::anyhow!("read reference {}: {e:#}", path.display()))?;
        anyhow::ensure!(info.video.is_some(), "{} has no picture", path.display());
        // Stills report a frame-long duration, and ffmpeg returns nothing if you seek into one.
        Ok(Self { path, offset, length: (info.duration > 1.0).then_some(info.duration) })
    }

    pub(crate) fn offset(&self) -> f64 {
        self.offset
    }

    fn reference_rgba(&self, at: f64, w: u32, h: u32) -> anyhow::Result<Vec<u8>> {
        use anyhow::Context;
        let time = at + self.offset;
        anyhow::ensure!(time >= 0.0, "reference time {time:.3}s is before the start of the reference");
        let mut cmd = std::process::Command::new("ffmpeg");
        cmd.args(["-nostdin", "-v", "error"]);
        if self.length.is_some() {
            cmd.args(["-ss", &format!("{time:.3}")]);
        }
        // Fit inside the project frame without stretching; a different aspect gets black bars.
        let fit = format!("scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1");
        let out = cmd.arg("-i").arg(&self.path)
            .args(["-frames:v", "1", "-vf", &fit, "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"])
            .stdin(std::process::Stdio::null()).output().context("run ffmpeg for the reference")?;
        anyhow::ensure!(out.status.success() && out.stdout.len() == (w as usize) * (h as usize) * 4,
            "no reference frame at {time:.3}s{}{}", self.length.map_or(String::new(), |l| format!(" (the reference is {l:.3}s long)")),
            String::from_utf8_lossy(&out.stderr).trim().split('\n').next().filter(|e| !e.is_empty()).map_or(String::new(), |e| format!(": {e}")));
        Ok(out.stdout)
    }

    /// The reference frame at `at` + offset, written to `dir/against/name` like the project frame, with its SSIM
    /// (all channels, 1 = identical) and mean absolute difference (0..255) against `rgba`. A failure is reported, not raised.
    pub(crate) fn pair(&self, at: f64, canvas: plastic_core::model::Canvas, width: Option<u32>, rgba: &[u8], dir: &std::path::Path, name: &str) -> Pair {
        let attempt = || -> anyhow::Result<(std::path::PathBuf, serde_json::Value)> {
            let reference = self.reference_rgba(at, canvas.width, canvas.height)?;
            std::fs::create_dir_all(dir.join("against"))?;
            let path = dir.join("against").join(name);
            crate::agent_cli::look_frame(&path, canvas, width, &reference)?;
            let (mad, _) = crate::inspect::compare(&reference, rgba)?;
            let scratch = crate::TempDir::new()?;
            let (a, b) = (scratch.0.join("reference.png"), scratch.0.join("project.png"));
            crate::write_png(&a, canvas.width, canvas.height, &reference)?;
            crate::write_png(&b, canvas.width, canvas.height, rgba)?;
            let round = |x: f64, places: i32| (x * 10f64.powi(places)).round() / 10f64.powi(places);
            let report = serde_json::json!({ "frame": path, "time": at + self.offset, "ssim": round(ssim(&a, &b)?, 6), "mad": round(mad, 3) });
            Ok((path, report))
        };
        match attempt() {
            Ok((frame, report)) => Pair { frame: Some(frame), report },
            Err(error) => Pair { frame: None, report: serde_json::json!({ "time": at + self.offset, "error": format!("{error:#}") }) },
        }
    }
}

fn ssim(a: &std::path::Path, b: &std::path::Path) -> anyhow::Result<f64> {
    use anyhow::Context;
    let out = std::process::Command::new("ffmpeg").args(["-nostdin", "-hide_banner", "-v", "info", "-i"]).arg(a).arg("-i").arg(b)
        .args(["-lavfi", "ssim", "-f", "null", "-"]).stdin(std::process::Stdio::null()).output().context("run ffmpeg for SSIM")?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    parse_ssim(&stderr).with_context(|| format!("ffmpeg gave no SSIM: {}", stderr.trim()))
}

/// The all-channel score from ffmpeg's summary line: `SSIM R:0.9 G:0.9 B:0.9 All:0.9 (10.0)`.
fn parse_ssim(text: &str) -> Option<f64> {
    text.lines().rev().find(|l| l.contains("SSIM") && l.contains("All:"))?.split("All:").nth(1)?.split_whitespace().next()?.parse().ok()
}

/// Tiles reference over project frames, one column per time, in bands of at most AGAINST_COLUMNS.
pub(crate) fn against_sheet(project: &[std::path::PathBuf], reference: &[Option<std::path::PathBuf>], times: &[f64], offset: f64,
    canvas: plastic_core::model::Canvas, dir: &std::path::Path, sheet: &std::path::Path) -> anyhow::Result<()> {
    let (columns, cells) = against_layout(project.len(), AGAINST_COLUMNS);
    // A reference frame that could not be read shows as a black tile.
    let blank = dir.join("against").join("blank.png");
    std::fs::create_dir_all(dir.join("against"))?;
    let (w, h) = (64, (64 * u64::from(canvas.height) / u64::from(canvas.width.max(1))).max(1) as u32);
    crate::write_png(&blank, w, h, &vec![0u8; (w * h * 4) as usize])?;
    let (mut tiles, mut labels) = (Vec::new(), Vec::new());
    for cell in cells {
        let (tile, label) = match cell {
            Cell::Reference(i) => (reference[i].clone().unwrap_or_else(|| blank.clone()), format!("ref {:.2}s", times[i] + offset)),
            Cell::Project(i) => (project[i].clone(), format!("{:.2}s", times[i])),
            Cell::Blank => (blank.clone(), String::new()),
        };
        tiles.push(tile);
        labels.push(label);
    }
    crate::inspect::contact_sheet(&tiles, &labels, columns, (2400 / columns as u32).clamp(160, 480), sheet)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn look_against_layout_stacks_reference_over_project() {
        let (columns, cells) = against_layout(3, 10);
        assert_eq!(columns, 3);
        assert_eq!(cells, [Cell::Reference(0), Cell::Reference(1), Cell::Reference(2), Cell::Project(0), Cell::Project(1), Cell::Project(2)]);
    }

    #[test]
    fn look_against_layout_wraps_into_bands_and_pads_the_last() {
        let (columns, cells) = against_layout(12, 10);
        assert_eq!((columns, cells.len()), (10, 40));
        assert_eq!(cells[0], Cell::Reference(0));
        assert_eq!(cells[10], Cell::Project(0));
        assert_eq!(cells[19], Cell::Project(9));
        // Second band: reference row 10, 11 then 8 blanks, then project row.
        assert_eq!(&cells[20..22], [Cell::Reference(10), Cell::Reference(11)]);
        assert!(cells[22..30].iter().all(|c| *c == Cell::Blank));
        assert_eq!(&cells[30..32], [Cell::Project(10), Cell::Project(11)]);
        assert!(cells[32..].iter().all(|c| *c == Cell::Blank));
        // Every time appears once as reference and once as project, in the same column.
        for t in 0..12 {
            let at = |c: Cell| cells.iter().position(|x| *x == c).unwrap();
            assert_eq!(at(Cell::Reference(t)) % 10, at(Cell::Project(t)) % 10);
        }
        assert_eq!(against_layout(10, 10).1.len(), 20, "exactly full band needs no padding");
        assert_eq!(against_layout(1, 10), (1, vec![Cell::Reference(0), Cell::Project(0)]));
    }

    #[test]
    fn look_against_reads_the_all_channel_ssim() {
        let text = "[Parsed_ssim_0 @ 0x1] SSIM R:0.912345 (10.6) G:0.9 (10.0) B:0.9 (10.0) All:0.923456 (11.2)\n";
        assert_eq!(parse_ssim(text), Some(0.923456));
        assert_eq!(parse_ssim("SSIM R:1.000000 (inf) G:1.000000 (inf) B:1.000000 (inf) All:1.000000 (inf)"), Some(1.0));
        assert_eq!(parse_ssim("nothing here"), None);
    }
}

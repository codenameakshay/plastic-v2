use anyhow::{Context, Result, ensure};
use plastic_core::model::{Content, Item, Media, MediaKind, Project};
use plastic_core::time::Time;
use std::collections::BTreeSet;
use std::ops::Range;
use std::path::Path;

#[derive(clap::Args, Default)]
pub(crate) struct Window {
    /// Include timeline time from this second onward.
    #[arg(long)]
    pub from_time: Option<f64>,
    /// Exclude timeline time at and after this second.
    #[arg(long)]
    pub to_time: Option<f64>,
}

impl Window {
    pub fn bounds(&self) -> Result<Option<Range<Time>>> {
        if self.from_time.is_none() && self.to_time.is_none() {
            return Ok(None);
        }
        let time = |seconds, name| {
            Time::try_from_secs(seconds).filter(|_| seconds >= 0.0)
                .with_context(|| format!("{name} must be a finite, nonnegative timeline time in seconds"))
        };
        let start = time(self.from_time.unwrap_or(0.0), "from_time")?;
        let end = self.to_time.map(|seconds| time(seconds, "to_time")).transpose()?
            .unwrap_or(Time(i64::MAX));
        ensure!(start < end, "to_time must be after from_time");
        Ok(Some(start..end))
    }
}

pub(crate) fn overlaps(range: &Range<Time>, item: &Item) -> bool {
    item.start < range.end && range.start < item.end
}

#[derive(clap::Args, Default)]
pub(crate) struct VerifyOptions {
    #[command(flatten)]
    pub window: Window,
    /// Skip Whisper retakes and fragment confirmation. Still check cached words and acoustic joins.
    #[arg(long)]
    pub no_retakes: bool,
    /// Compare two Whisper passes over the audible edit with the captions. Propose cuts only.
    #[arg(long)]
    pub script_diff: bool,
    /// Delivery frame rate to check for gaps. Defaults to 60 fps.
    #[arg(long)]
    pub fps: Option<u32>,
}

pub(crate) fn media_in<'a>(project: &'a Project, items: impl Iterator<Item = &'a Item>) -> BTreeSet<&'a str> {
    let mut ids = BTreeSet::new();
    for item in items {
        ids.extend(item.content.media_sources());
        if let Content::Video { look, .. } = &item.content
            && let Some(matte) = &look.matte
        {
            ids.insert(matte.media.as_str());
        }
        if let Some(id) = item.content.media()
            && let Some(Media { kind: MediaKind::Code { assets, .. }, .. }) = project.media.get(id)
        {
            // Include files read by graphics, not just the code entry itself.
            ids.extend(assets.values().map(|asset| asset.media()));
        }
    }
    ids
}

#[derive(clap::Args, Default)]
pub(crate) struct SourceFilter {
    #[command(flatten)]
    pub window: Window,
    /// Track IDs or exact names, comma-separated. Implies a read-only TSX excerpt.
    #[arg(long, value_delimiter = ',')]
    pub tracks: Vec<String>,
    /// Find items by ID, name, text, or media. Literal, case-insensitive search.
    #[arg(long)]
    pub grep: Option<String>,
}

pub(crate) const EXCERPT_HEADER: &str =
    "// plastic:excerpt. Read-only timeline excerpt. Do not apply as a whole timeline.";

impl SourceFilter {
    pub fn active(&self) -> bool {
        self.window.from_time.is_some() || self.window.to_time.is_some()
            || !self.tracks.is_empty() || self.grep.is_some()
    }

    pub fn print(&self, dir: &Path, mut project: Project, rev: &str) -> Result<String> {
        if !self.active() {
            return plastic_core::history::print_source(dir, &project, rev);
        }
        let range = self.window.bounds()?;
        let grep = self.grep.as_ref().map(|query| query.to_lowercase());
        ensure!(grep.as_ref().is_none_or(|query| !query.trim().is_empty()), "grep must not be empty");
        let mut selected = Vec::new();
        for name in &self.tracks {
            let track = project.tracks.iter().find(|track| track.id == *name);
            let track = match track {
                Some(track) => track,
                None => {
                    let mut matching = project.tracks.iter().filter(|track| track.name == *name);
                    let track = matching.next().with_context(|| format!("unknown track {name:?}"))?;
                    ensure!(matching.next().is_none(), "track name {name:?} is ambiguous; use its ID");
                    track
                }
            };
            selected.push(track.id.clone());
        }
        project.tracks.retain_mut(|track| {
            if !selected.is_empty() && !selected.contains(&track.id) {
                return false;
            }
            track.items.retain(|item| {
                range.as_ref().is_none_or(|range| overlaps(range, item))
                    && grep.as_deref().is_none_or(|query| {
                        let contains = |value: &str| value.to_lowercase().contains(query);
                        contains(&item.id) || contains(&item.name)
                            || matches!(&item.content, Content::Text { text, .. } | Content::Caption { text, .. } if contains(text))
                            || item.content.media_sources().any(|id| {
                                contains(id) || project.media.get(id).is_some_and(|media| contains(&media.name))
                            })
                    })
            });
            !track.items.is_empty()
        });
        // Do not print unrelated markers or saved diagnostics. Keep the full
        // media map for stable src spelling, but omit its table from the excerpt.
        project.markers.clear();
        let source = plastic_core::tsx::print(&project, rev);
        let (_, body) = source.split_once("\n\nexport default (\n")
            .context("timeline source has no body")?;
        let body = body.strip_prefix("  <timeline ")
            .and_then(|body| body.strip_suffix("  </timeline>\n);\n"))
            .context("timeline source has no root")?;
        // The editor also accepts writes to timeline.tsx. Give this projection a
        // distinct root so even that parser cannot mistake it for a full edit.
        Ok(format!("// plastic:rev {rev}\n\nexport default (\n  <timeline-excerpt {body}  </timeline-excerpt>\n);\n"))
    }
}

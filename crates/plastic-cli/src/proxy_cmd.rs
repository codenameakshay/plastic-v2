use anyhow::{Context, Result, ensure};
use clap::Args;
use plastic_core::model::{MediaKind, Project};
use plastic_media::proxy::{ProxyStatus, proxy_status, remove};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(Args)]
pub struct ProxyArgs {
    #[arg(value_parser = crate::library::resolve_project)]
    pub project: PathBuf,
    /// Media IDs or names. Omit to build proxies for every video in the project.
    pub media: Vec<String>,
    #[arg(long, default_value = "1080", value_parser = ["720", "1080", "720p", "1080p"], conflicts_with = "remove")]
    pub res: String,
    #[arg(long, conflicts_with = "remove")]
    pub force: bool,
    #[arg(long, requires = "media")]
    pub remove: bool,
    /// Remove cached proxies that no longer match a source in this project.
    #[arg(long, conflicts_with_all = ["media", "force", "remove", "res"])]
    pub prune: bool,
}

pub fn run(args: ProxyArgs) -> Result<Value> {
    run_proxies(args, None, false)
}

pub fn run_with_fps(args: ProxyArgs, fps: Option<u32>) -> Result<Value> {
    run_proxies(args, fps, true)
}

fn run_proxies(args: ProxyArgs, fps: Option<u32>, skip_direct_play: bool) -> Result<Value> {
    let p = Project::load(&args.project)?;
    if args.prune {
        admit_proxy_mutation(&args.project)?;
        let removed = plastic_media::proxy::prune(&p, &args.project)?;
        return Ok(json!({ "project": args.project, "removed": removed }));
    }
    ensure!(!args.remove || args.media.len() == 1, "--remove takes one media ID or name");
    let ids = if args.media.is_empty() {
        p.media
            .iter()
            .filter_map(|(id, m)| matches!(m.kind, MediaKind::Video { .. }).then_some(id.as_str()))
            .collect()
    } else {
        let mut seen = BTreeSet::new();
        let mut ids = Vec::new();
        for query in &args.media {
            let id = media_id(&p, query)?;
            ensure!(args.remove || matches!(p.media[id].kind, MediaKind::Video { .. }), "{id} is not video media");
            if seen.insert(id) {
                ids.push(id);
            }
        }
        ids
    };
    let res = args.res.trim_end_matches('p').parse()?;
    let rows = ids
        .into_iter()
        .map(|id| {
            let removed = if args.remove {
                admit_proxy_mutation(&args.project)?;
                Some(remove(&p, &args.project, id)?)
            } else {
                None
            };
            let direct_play = !args.remove && skip_direct_play && !args.force && {
                let source = p.media_path(&args.project, id).context("missing media path")?;
                !plastic_media::proxy::needs_proxy(&source, res, fps)?
            };
            let status = if args.remove || direct_play {
                if direct_play {
                    admit_proxy_mutation(&args.project)?;
                    plastic_media::proxy::build_conform(&p, &args.project, id, args.force)?;
                }
                proxy_status(&p, &args.project, id)?
            } else {
                build_admitted(&p, &args.project, id, res, fps, args.force, |_| Ok(false))?
            };
            let mut row = json!({ "id": id, "proxy_status": status, "removed": removed });
            if let Some(conform) = plastic_media::proxy::conform_path(&p, &args.project, id).filter(|_| !args.remove) {
                row["conform"] = json!(conform);
            }
            Ok(row)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({ "project": args.project, "media": rows }))
}

pub fn status(project: &Project, dir: &Path, media: &str) -> Result<ProxyStatus> {
    proxy_status(project, dir, media_id(project, media)?)
}

/// Check writer admission for the explicit request, then let the existing
/// proxy manager own its sibling-cache locking and encoding lifecycle.
pub(crate) fn build_admitted(
    project: &Project,
    dir: &Path,
    id: &str,
    resolution: u32,
    fps: Option<u32>,
    force: bool,
    reuse: impl FnOnce(&Path) -> Result<bool>,
) -> Result<ProxyStatus> {
    admit_proxy_mutation(dir)?;
    let status = plastic_media::proxy::build_or_reuse(project, dir, id, resolution, fps, force, reuse)?;
    plastic_media::proxy::build_conform(project, dir, id, force)?;
    Ok(status)
}

/// Interlaced video on the timeline that has no deinterlaced conform yet, for `verify`.
pub(crate) fn interlace_findings(project: &Project, dir: &Path) -> Vec<crate::inspect::Finding> {
    let used: BTreeSet<&str> = project.tracks.iter().flat_map(|t| &t.items).filter_map(|item| match &item.content {
        plastic_core::model::Content::Video { media, .. } => Some(media.as_str()),
        _ => None,
    }).collect();
    used.into_iter().filter(|id| {
        plastic_media::proxy::conform_path(project, dir, id).is_none()
            && project.media_path(dir, id).is_some_and(|source| plastic_media::proxy::interlaced(&source).unwrap_or(false))
    }).map(|id| crate::inspect::Finding {
        severity: "warning",
        item: None,
        message: format!("media {id} is interlaced and has no deinterlaced conform, so it renders with combing"),
        fix: format!("Run plastic media proxy {} {id} to build the conform.", dir.display()),
    }).collect()
}

fn admit_proxy_mutation(dir: &Path) -> Result<()> {
    // The proxy cache is a sibling of the bundle. Admission protects explicit
    // requests, but the writer lock must not cover FFmpeg or sibling-cache IO.
    plastic_core::history::with_asset_write(dir, || Ok(()))
}

pub(crate) fn media_id<'a>(project: &'a Project, query: &str) -> Result<&'a str> {
    if let Some((id, _)) = project.media.get_key_value(query) {
        return Ok(id);
    }
    let mut matches = project
        .media
        .iter()
        .filter(|(_, m)| m.name.eq_ignore_ascii_case(query));
    let (id, _) = matches
        .next()
        .with_context(|| format!("unknown media {query}"))?;
    ensure!(
        matches.next().is_none(),
        "media name is ambiguous; use its id"
    );
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use plastic_core::model::{Content, Look};
    use std::fs;

    #[test]
    fn mcp_builds_a_proxy_and_reports_it_by_media_id() {
        let temp = crate::TempDir::new().unwrap();
        let (project, original) = fixture(&temp.0, false);
        let original_bytes = fs::read(&original).unwrap();
        let call = |name| {
            let request = json!({
                "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": { "name": name, "arguments": { "project": project, "media": "source" } }
            }).to_string();
            let mut reply = Vec::new();
            crate::mcp::serve_io(request.as_bytes(), &mut reply).unwrap();
            let response = serde_json::from_slice::<Value>(&reply).unwrap();
            let result = &response["result"];
            assert_eq!(result["isError"], false, "{result}");
            serde_json::from_str::<Value>(result["content"][0]["text"].as_str().unwrap()).unwrap()
        };
        assert_eq!(call("proxy_status")["proxy_status"], json!({"state": "none"}));
        let ready = call("make_proxy")["media"][0]["proxy_status"].clone();
        assert_eq!(ready["state"], "ready");
        assert_eq!(ready["resolution"], 720);
        assert!(Path::new(ready["path"].as_str().unwrap()).is_file());
        assert_eq!(call("proxy_status")["proxy_status"], ready);
        assert_eq!(fs::read(original).unwrap(), original_bytes);
    }

    #[test]
    fn proxy_remove_clears_cache_after_a_media_id_becomes_non_video() {
        let temp = crate::TempDir::new().unwrap();
        let (dir, original) = fixture(&temp.0, false);
        let built = run(args(&dir, "source", "720", false, false)).unwrap();
        let cached = Path::new(built["media"][0]["proxy_status"]["path"].as_str().unwrap());
        assert!(cached.is_file());

        let mut project = Project::load(&dir).unwrap();
        for track in &mut project.tracks {
            track.items.clear();
        }
        project.media.get_mut("source").unwrap().kind = MediaKind::Image { width: 160, height: 90 };
        project.save(&dir).unwrap();

        let error = run(args(&dir, "source", "720", false, false)).unwrap_err();
        assert!(error.to_string().contains("source is not video media"));
        let removed = run(args(&dir, "source", "720", false, true)).unwrap();
        assert_eq!(removed["media"], json!([{
            "id": "source", "proxy_status": {"state": "not_video"}, "removed": 1
        }]));
        assert!(!cached.exists());
        assert!(original.is_file());
    }

    use plastic_core::time::Time;
    use plastic_media::{probe::pts_index, proxy::preview_path, video::VideoSource};
    use std::process::Command;

    #[test]
    fn proxy_matches_vfr_seeks_and_can_be_rebuilt_removed_or_invalidated() {
        let temp = crate::TempDir::new().unwrap();
        let (dir, original) = fixture(&temp.0, true);
        let before = fs::read(&original).unwrap();
        let p = Project::load(&dir).unwrap();
        let first = run(args(&dir, "Source", "720", false, false)).unwrap();
        assert_eq!(first["media"][0]["proxy_status"]["state"], "ready");
        let proxy = preview_path(&p, &dir, "source").unwrap();
        let source_index = pts_index(&original).unwrap();
        assert_ne!(
            source_index.pts[1] - source_index.pts[0],
            source_index.pts[2] - source_index.pts[1]
        );
        // Each source frame has its own luma level. The VFR filter omits frames 2 and 5.
        // Read backwards as well as forwards to exercise decoder restarts.
        let mut source = VideoSource::open(&original).unwrap();
        let mut editing = VideoSource::open(&proxy).unwrap();
        for (frame, original_number) in [(5, 7), (1, 1), (4, 6), (0, 0)] {
            let at = source_index.time(frame);
            let picked = editing.index.nearest(at);
            assert_eq!(editing.index.time(picked), at);
            let a = source.frame(frame).unwrap();
            let b = editing.frame(picked).unwrap();
            let expected_y = 20 + 17 * original_number;
            for (label, decoded) in [("original", a), ("proxy", b)] {
                assert!(
                    decoded[0].abs_diff(expected_y) <= 3,
                    "{label}: wrong frame at {at:?}; Y={}, expected {expected_y}",
                    decoded[0]
                );
            }
        }
        let metadata = proxy.metadata().unwrap();
        let unfinished = proxy.with_file_name(".123-7.partial.mov");
        let unrelated = proxy.with_file_name("readme.txt");
        fs::write(&unfinished, b"interrupted encode").unwrap();
        fs::write(&unrelated, b"leave this file alone").unwrap();
        assert_eq!(
            run(args(&dir, "source", "720", false, false)).unwrap(),
            first
        );
        assert_eq!(
            proxy.metadata().unwrap().modified().unwrap(),
            metadata.modified().unwrap()
        );
        assert!(!unfinished.exists());
        assert_eq!(fs::read(unrelated).unwrap(), b"leave this file alone");
        drop(editing);
        fs::write(&proxy, b"stale proxy payload").unwrap();
        run(args(&dir, "source", "720", true, false)).unwrap();
        assert_eq!(pts_index(&proxy).unwrap().len(), source_index.len());
        assert_eq!(
            run(args(&dir, "source", "1080", true, false)).unwrap()["media"][0]["proxy_status"]["resolution"],
            1080
        );
        assert!(!proxy.exists());
        assert_eq!(fs::read(&original).unwrap(), before);
        let previous_time = original.metadata().unwrap().modified().unwrap();
        let mut replacement = before.clone();
        replacement[0] ^= 1;
        fs::write(&original, &replacement).unwrap();
        fs::File::open(&original)
            .unwrap()
            .set_times(fs::FileTimes::new().set_modified(previous_time))
            .unwrap();
        assert_eq!(
            original.metadata().unwrap().modified().unwrap(),
            previous_time
        );
        assert_eq!(
            proxy_status(&p, &dir, "source").unwrap(),
            ProxyStatus::Stale
        );
        assert!(preview_path(&p, &dir, "source").is_none());
        assert_eq!(
            run(args(&dir, "source", "720", false, true)).unwrap()["media"][0]["removed"],
            1
        );
        assert_eq!(proxy_status(&p, &dir, "source").unwrap(), ProxyStatus::None);
        assert_eq!(fs::read(&original).unwrap(), replacement);
    }

    #[test]
    fn prune_counts_abandoned_partial_without_removing_ready_proxy() {
        let temp = crate::TempDir::new().unwrap();
        let (dir, _) = fixture(&temp.0, false);
        let p = Project::load(&dir).unwrap();
        run(args(&dir, "source", "720", false, false)).unwrap();
        let proxy = preview_path(&p, &dir, "source").unwrap();
        let abandoned = proxy.with_file_name(".123-7.partial.mov");
        fs::write(&abandoned, b"interrupted encode").unwrap();
        let output = run(ProxyArgs {
            project: dir.clone(),
            media: Vec::new(),
            res: "720".into(),
            force: false,
            remove: false,
            prune: true,
        })
        .unwrap();
        assert!(!abandoned.exists());
        assert_eq!(preview_path(&p, &dir, "source"), Some(proxy));
        assert_eq!(output["removed"], 1);
    }

    #[test]
    fn export_bytes_are_identical_when_a_proxy_is_present() {
        let temp = crate::TempDir::new().unwrap();
        let (dir, original) = fixture(&temp.0, false);
        let render = |name: &str| render_prores(&dir, temp.0.join(name));
        // VideoToolbox H.264 can emit different timing bytes on identical inputs.
        // ProRes gives the test a deterministic container-and-picture byte comparison.
        let before = render("before.mov");
        run(args(&dir, "source", "720", false, false)).unwrap();
        let p = Project::load(&dir).unwrap();
        assert_eq!(p.media_path(&dir, "source").unwrap(), original);
        let proxy = preview_path(&p, &dir, "source").unwrap();
        assert_ne!(fs::read(&proxy).unwrap(), fs::read(&original).unwrap());
        let p = std::sync::Arc::new(p);
        let edit = |proxy: bool| {
            let mut frames = plastic_render::export::Frames::new(p.clone(), &dir, 160, 90).unwrap();
            if proxy {
                frames.use_editing_proxies();
            }
            frames.render(7).unwrap().to_vec()
        };
        assert_ne!(
            edit(false),
            edit(true),
            "editor did not decode the installed proxy"
        );
        assert_eq!(render("after.mov"), before);
    }

    #[test]
    fn package_and_save_as_copy_relinked_original_without_proxy_cache() {
        let temp = crate::TempDir::new().unwrap();
        let (dir, original) = fixture(&temp.0, false);
        run(args(&dir, "source", "720", false, false)).unwrap();
        let before = render_prores(&dir, temp.0.join("before-link.mov"));
        let replacement_dir = temp.0.join("replacement");
        fs::create_dir(&replacement_dir).unwrap();
        let (_, relinked) = fixture(&replacement_dir, true);
        let bytes = fs::read(&relinked).unwrap();
        assert_ne!(fs::read(&original).unwrap(), bytes);
        let mut project = Project::load(&dir).unwrap();
        plastic_core::ops::relink_media(&mut project, "source", relinked.clone()).unwrap();
        project.save(&dir).unwrap();
        assert_eq!(
            proxy_status(&project, &dir, "source").unwrap(),
            ProxyStatus::Stale
        );
        let after = render_prores(&dir, temp.0.join("after-link.mov"));
        assert_ne!(before, after);
        for (name, save_as) in [("packaged.plastic", false), ("saved.plastic", true)] {
            let out = temp.0.join(name);
            if save_as {
                crate::agent_cli::project(crate::agent_cli::ProjectCmd::SaveAs {
                    project: dir.clone(),
                    out: out.clone(),
                })
                .unwrap();
            } else {
                crate::package_cmd(&dir, &out).unwrap();
            }
            let copy = Project::load(&out).unwrap();
            let file = copy.media_path(&out, "source").unwrap();
            assert!(file.starts_with(&out));
            assert_eq!(fs::read(file).unwrap(), bytes);
            assert!(!out.join("proxies").exists(), "copied an editing cache");
            assert_eq!(
                proxy_status(&copy, &out, "source").unwrap(),
                ProxyStatus::None
            );
            assert_eq!(
                render_prores(&out, temp.0.join(format!("{name}.mov"))),
                after
            );
        }
    }

    fn render_prores(project: &Path, out: PathBuf) -> Vec<u8> {
        crate::run(crate::Cmd::Render {
            project: project.to_owned(),
            out: out.clone(),
            from: None,
            to: None,
            bitrate: 5,
            code_workers: 1,
            codec: "pro_res".into(),
            size: None,
            fps: None,
            no_mattes: true,
            target_lufs: None,
            limiter_ceiling_dbtp: None,
            srt: false,
            srt_out: None,
            delivery: Default::default(),
            clean: false,
        })
        .unwrap();
        fs::read(out).unwrap()
    }

    #[test]
    fn prune_removes_orphaned_proxies_but_keeps_current_ones() {
        use clap::Parser;
        let temp = crate::TempDir::new().unwrap();
        let (dir, _) = fixture(&temp.0, false);
        let mut project = Project::load(&dir).unwrap();
        project
            .media
            .insert("orphan".into(), project.media["source"].clone());
        project.save(&dir).unwrap();
        run(args(&dir, "source", "720", false, false)).unwrap();
        run(args(&dir, "orphan", "720", false, false)).unwrap();
        let current = preview_path(&project, &dir, "source").unwrap();
        let orphan = preview_path(&project, &dir, "orphan").unwrap();
        project.media.remove("orphan");
        project.save(&dir).unwrap();
        let cmd = crate::Cli::try_parse_from([
            "plastic",
            "media",
            "proxy",
            dir.to_str().unwrap(),
            "--prune",
        ])
        .unwrap()
        .cmd;
        assert_eq!(crate::run(cmd).unwrap()["removed"], 1);
        assert!(current.is_file());
        assert!(!orphan.exists());
        assert_eq!(preview_path(&project, &dir, "source").unwrap(), current);
    }

    fn args(dir: &Path, id: &str, res: &str, force: bool, remove: bool) -> ProxyArgs {
        ProxyArgs {
            project: dir.into(),
            media: vec![id.into()],
            res: res.into(),
            force,
            remove,
            prune: false,
        }
    }

    fn unverified_editor_lock(dir: &Path) -> fs::File {
        let state = dir.join(".plastic");
        fs::create_dir_all(&state).unwrap();
        let lock = fs::OpenOptions::new().read(true).write(true)
            .create(true).truncate(false).open(state.join("editor.lock")).unwrap();
        lock.lock().unwrap();
        lock
    }

    #[test]
    fn proxy_build_refuses_unverified_editor_before_creating_cache() {
        let temp = crate::TempDir::new().unwrap();
        let (project, _) = fixture(&temp.0, false);
        let editor = unverified_editor_lock(&project);

        let error = run(args(&project, "source", "1080", false, false)).unwrap_err();

        assert!(format!("{error:#}").contains("older, different, or unverified"), "{error:#}");
        assert!(!project.with_file_name("video.plastic-proxies").exists());
        drop(editor);
    }

    #[test]
    fn proxy_prune_refuses_unverified_editor_without_removing_orphans() {
        let temp = crate::TempDir::new().unwrap();
        let (project, _) = fixture(&temp.0, false);
        let orphan = project.with_file_name("video.plastic-proxies")
            .join("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
            .join(".123-7.partial.mov");
        fs::create_dir_all(orphan.parent().unwrap()).unwrap();
        fs::write(&orphan, b"partial proxy").unwrap();
        let editor = unverified_editor_lock(&project);
        let mut args = args(&project, "source", "1080", false, false);
        args.media.clear();
        args.prune = true;

        let error = run(args).unwrap_err();

        assert!(format!("{error:#}").contains("older, different, or unverified"), "{error:#}");
        assert_eq!(fs::read(&orphan).unwrap(), b"partial proxy");
        drop(editor);
    }

    fn fixture(root: &Path, numbered_frames: bool) -> (PathBuf, PathBuf) {
        let file = root.join("source.mov");
        let select = "select='not(eq(n,2)+eq(n,5))'";
        let filter = if numbered_frames {
            format!("geq=lum='20+17*N':cb=128:cr=128,{select}")
        } else {
            select.into()
        };
        let status = Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=160x90:r=12:d=1",
                "-vf",
                &filter,
                "-fps_mode",
                "vfr",
                "-c:v",
                "libx264",
                "-threads",
                "2",
                "-g",
                "30",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&file)
            .status()
            .unwrap();
        assert!(status.success());
        let project = root.join("video.plastic");
        crate::agent_cli::project(crate::agent_cli::ProjectCmd::Create {
            name: "Proxy test".into(),
            out: Some(project.clone()),
            open: false,
            focus: false,
            width: None, height: None, fps: None,
        })
        .unwrap();
        let mut p = Project::load(&project).unwrap();
        p.canvas.width = 160;
        p.canvas.height = 90;
        p.media.insert(
            "source".into(),
            plastic_core::model::Media {
                name: "Source".into(),
                path: file.clone(),
                kind: MediaKind::Video {
                    width: 160,
                    height: 90,
                    duration: Time::from_millis(1000),
                    has_audio: false,
                },
            },
        );
        let track = p
            .tracks
            .iter_mut()
            .find(|t| t.kind == plastic_core::model::TrackKind::Video)
            .unwrap();
        track.items.push(plastic_core::model::Item {
            id: "picture".into(),
            name: "Picture".into(),
            start: Time::ZERO,
            end: Time::from_millis(750),
            content: Content::Video {
                media: "source".into(),
                src_in: Time::ZERO,
                audio: None,
                audio_source: None,
                look: Look::default(),
                speed: Default::default(),
            },
            hidden: false,
            z_index: 0.0,
            unsupported: Default::default(),
        });
        p.save(&project).unwrap();
        (project, file)
    }
}

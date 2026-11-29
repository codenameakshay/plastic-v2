#[path = "../../../parity/contracts/support.rs"]
mod support;

#[cfg(target_os = "macos")]
use plastic_core::model::Project;
use plastic_core::model::{BlendMode, Content, Easing, KeyProp};
#[cfg(target_os = "macos")]
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
#[cfg(target_os = "macos")]
use std::os::unix::fs::MetadataExt;
#[cfg(target_os = "macos")]
use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use std::process::Command;
use support::Scratch;
#[cfg(target_os = "macos")]
use support::{Fixture, passed, run};

#[cfg(target_os = "macos")]
#[test]
fn r7_project_trash_restores_every_file_on_an_isolated_macos_volume() {
    let f = Fixture::new();
    f.transcript();
    fs::create_dir(f.project.join("assets")).unwrap();
    fs::copy(f.path("clip.mp4"), f.project.join("assets/clip.mp4")).unwrap();
    f.json(&["project", "rename", "$project", "Disposable Trash fixture"]);
    let before = bundle_files(&f.project);
    for required in ["project.json", "transcript.json", "assets/clip.mp4"] {
        assert!(
            before.contains_key(Path::new(required)),
            "missing {required}"
        );
    }
    assert!(
        before
            .keys()
            .any(|p| p.starts_with(".revs") && p.extension().is_some())
    );

    let volume = TrashVolume::attach(&f);
    let library = volume.mount.join("library");
    fs::create_dir(&library).unwrap();
    let copy = library.join(format!("r7-trash-{}.plastic", std::process::id()));
    passed(run(
        Command::new("/usr/bin/ditto").arg(&f.project).arg(&copy),
        None,
    ));
    assert_eq!(bundle_files(&copy), before);
    assert_eq!(fs::metadata(&copy).unwrap().dev(), volume.device);

    let rm = |confirm: bool| {
        let mut command = f.command();
        command
            .env("PLASTIC_LIBRARY", &library)
            .args(["--json", "project", "rm"])
            .arg(&copy);
        if confirm {
            command.arg("--yes");
        }
        run(&mut command, None)
    };
    let refused = rm(false);
    assert!(
        !refused.status.success() && String::from_utf8_lossy(&refused.stderr).contains("--yes")
    );
    assert_eq!(bundle_files(&copy), before);
    passed(rm(true));
    assert!(!copy.try_exists().unwrap(), "project still in library");

    let uid = passed(run(Command::new("/usr/bin/id").arg("-u"), None));
    let trashed = volume
        .mount
        .join(".Trashes")
        .join(uid.trim())
        .join(copy.file_name().unwrap());
    assert_eq!(bundle_files(&trashed), before);
    fs::rename(&trashed, &copy).unwrap();
    assert!(!trashed.try_exists().unwrap());
    assert_eq!(bundle_files(&copy), before);
    assert_eq!(
        Project::load(&copy).unwrap(),
        Project::load(&f.project).unwrap()
    );
    assert_eq!(bundle_files(&f.project), before);
    volume.detach();
}

#[cfg(target_os = "macos")]
fn bundle_files(root: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    fn walk(root: &Path, dir: &Path, entries: &mut BTreeMap<PathBuf, Option<Vec<u8>>>) {
        for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display())) {
            let entry = entry.unwrap();
            let path = entry.path();
            let key = path.strip_prefix(root).unwrap().to_owned();
            let ty = entry.file_type().unwrap();
            if ty.is_dir() {
                entries.insert(key, None);
                walk(root, &path, entries);
            } else {
                assert!(ty.is_file(), "unexpected fixture entry: {}", path.display());
                entries.insert(key, Some(fs::read(path).unwrap()));
            }
        }
    }
    let mut entries = BTreeMap::new();
    walk(root, root, &mut entries);
    entries
}

#[cfg(target_os = "macos")]
struct TrashVolume {
    mount: PathBuf,
    device: u64,
    attached: bool,
}

#[cfg(target_os = "macos")]
fn isolated_device(mount: &Path) -> std::io::Result<u64> {
    let parent_device = fs::metadata(mount.parent().unwrap())?.dev();
    let metadata = fs::symlink_metadata(mount)?;
    let mounted_device = metadata.dev();
    if !metadata.is_dir() || mounted_device == parent_device {
        return Err(std::io::Error::other(
            "Trash fixture is not a mounted volume",
        ));
    }
    Ok(mounted_device)
}

#[cfg(target_os = "macos")]
#[test]
fn r7_trash_refuses_an_unmounted_fixture_directory() {
    let scratch = Scratch::new();
    assert!(isolated_device(&scratch.0).is_err());
}

#[cfg(target_os = "macos")]
impl TrashVolume {
    fn attach(f: &Fixture) -> Self {
        let image = f.path("trash.sparseimage");
        let mount = f.path("trash-mount");
        fs::create_dir(&mount).unwrap();
        let hdiutil = || {
            let mut cmd = Command::new("/usr/bin/hdiutil");
            cmd.env("HOME", f.path("home"))
                .env("PLASTIC_LIBRARY", f.path("library"));
            cmd
        };
        passed(run(
            hdiutil()
                .args([
                    "create",
                    "-type",
                    "SPARSE",
                    "-size",
                    "128m",
                    "-fs",
                    "APFS",
                    "-volname",
                    "Plastic R7 Fixture",
                ])
                .arg(&image),
            None,
        ));
        passed(run(
            hdiutil()
                .args(["attach", "-nobrowse", "-noautoopen", "-mountpoint"])
                .arg(&mount)
                .arg(&image),
            None,
        ));
        let mut volume = Self {
            mount,
            device: 0,
            attached: true,
        };
        volume.device = isolated_device(&volume.mount).unwrap();
        volume
    }

    fn detach(mut self) {
        passed(run(
            Command::new("/usr/bin/hdiutil")
                .arg("detach")
                .arg(&self.mount),
            None,
        ));
        self.attached = false;
    }
}

#[cfg(target_os = "macos")]
impl Drop for TrashVolume {
    fn drop(&mut self) {
        if self.attached {
            let _ = Command::new("/usr/bin/hdiutil")
                .arg("detach")
                .arg(&self.mount)
                .output();
        }
    }
}

type Params<'a> = &'a [(&'a str, &'a str, &'a str)];

// Extend the native Premiere reference graph with one chain per track.
fn add_effects(
    xml: &mut String,
    clip: &str,
    track: &str,
    chain: usize,
    effects: &[(&str, Params<'_>)],
) {
    assert_eq!(xml.matches(clip).count(), 1);
    *xml = xml.replace(
        clip,
        &format!("{clip}<ComponentOwner><Components ObjectRef=\"{chain}\"/></ComponentOwner>"),
    );
    let (mut refs, mut nodes) = (String::new(), String::new());
    let mut id = chain + 1;
    for (name, params) in effects {
        write!(refs, "<Component ObjectRef=\"{id}\"/>").unwrap();
        let effect = id;
        id += 1;
        let mut param_refs = String::new();
        for (name, start, keys) in *params {
            write!(param_refs, "<Param ObjectRef=\"{id}\"/>").unwrap();
            write!(nodes, "<Param ObjectID=\"{id}\"><Name>{name}</Name><StartKeyframe>0,{start}</StartKeyframe>{keys}</Param>").unwrap();
            id += 1;
        }
        let component = format!("<Component><Params>{param_refs}</Params></Component>");
        let (key, component) = if track == "Audio" {
            (
                "FilterMatchName",
                format!("<AudioComponent>{component}</AudioComponent>"),
            )
        } else {
            ("MatchName", component)
        };
        write!(nodes, "<{track}FilterComponent ObjectID=\"{effect}\"><{key}>{name}</{key}>{component}</{track}FilterComponent>").unwrap();
    }
    let extra = format!(
        "<{track}ComponentChain ObjectID=\"{chain}\"><ComponentChain><Components>{refs}</Components></ComponentChain></{track}ComponentChain>{nodes}</PremiereData>"
    );
    *xml = xml.replace("</PremiereData>", &extra);
}

#[test]
fn r7_premiere_import_covers_bundles_effect_and_transition_list() {
    const BASE: &str = include_str!("fixtures/premiere-linked-edit.xml");
    const LEVEL: &str = "0.177827939391";
    let root = Scratch::new();
    let path = root.0.join("r7.prproj");
    fs::create_dir(root.0.join("media")).unwrap();
    fs::write(
        root.0.join("media/linked.mov"),
        b"resolved by native stream metadata",
    )
    .unwrap();
    let blends = [
        ("18", BlendMode::Normal),
        ("17", BlendMode::Multiply),
        ("22", BlendMode::Screen),
        ("19", BlendMode::Overlay),
        ("3", BlendMode::Darken),
        ("11", BlendMode::Lighten),
        ("2", BlendMode::ColorDodge),
        ("1", BlendMode::ColorBurn),
        ("999", BlendMode::Normal),
    ];
    for (index, (blend_id, blend)) in blends.into_iter().enumerate() {
        let stereo = index % 2 == 0;
        let changed_channel = index % 3 == 1;
        let muted = index == 3;
        let animated_blend = index == 2;
        let (blur, amount) = if stereo {
            ("AE.ADBE Gaussian Blur 2", ("Blurriness", "32", ""))
        } else {
            ("AE.Impact_Blur_FX", ("Amount", "4", ""))
        };
        let sequence = if stereo {
            "AE.ADBE Cross Dissolve New"
        } else {
            "AE.AE_Impact_Dissolve"
        };
        let fade = ["Constant Gain", "Constant Power", "Exponential Fade"][index % 3];
        let mut xml = BASE
            .replace(
                "<ComponentOwner><Components ObjectRef=\"10\"/></ComponentOwner>",
                "",
            )
            .replace("AE.ADBE Cross Dissolve New", sequence)
            .replace("Constant Power", fade)
            .replace("Constant Gain", fade);
        let opacity = [
            ("Opacity", "75", ""),
            (
                "Blend Mode",
                blend_id,
                match index {
                    1 => "<Keyframes>bad,1,0;508032000000,17,0</Keyframes>",
                    2 => "<Keyframes>bad,1,0;508032000000,22,0;762048000000,19,0</Keyframes>",
                    _ => "",
                },
            ),
        ];
        add_effects(
            &mut xml,
            "<SubClip ObjectRef=\"5\"/>",
            "Video",
            100,
            &[
                (
                    "AE.ADBE Motion",
                    &[
                        (
                            "Position",
                            "0.625:0.25",
                            "<Keyframes>508032000000,0.625:0.25,0;762048000000,0.75:0.5,0</Keyframes>",
                        ),
                        ("Scale", "50", ""),
                        ("Rotation", "15", ""),
                        ("Crop Left", "2", ""),
                    ],
                ),
                (
                    "AE.ADBE AECrop",
                    &[
                        ("Left", "7", ""),
                        ("Top", "3", ""),
                        ("Right", "4", ""),
                        ("Bottom", "5", ""),
                    ],
                ),
                ("AE.ADBE Opacity", &opacity),
                (blur, &[amount]),
                ("AE.ADBE Unported", &[]),
            ],
        );
        let (volume, channel) = if stereo {
            ("Internal Volume Stereo", "Internal Channel Volume Stereo")
        } else {
            ("Internal Volume Mono", "Internal Channel Volume Mono")
        };
        add_effects(
            &mut xml,
            "<SubClip ObjectRef=\"6\"/>",
            "Audio",
            200,
            &[
                (
                    volume,
                    &[
                        ("Level", "0.0889139696955", ""),
                        ("Mute", if muted { "true" } else { "false" }, ""),
                    ],
                ),
                (
                    channel,
                    &[
                        (
                            "Left",
                            if index == 7 { "0.12" } else { LEVEL },
                            match index {
                                1 | 4 => {
                                    "<Keyframes>381024000000,0.177827939391,0;635040000000,0.12,0</Keyframes>"
                                }
                                0 => {
                                    "<Keyframes>381024000000,0.177827939391,0;bad,0.12,0</Keyframes>"
                                }
                                _ => "",
                            },
                        ),
                        ("Bypass", "false", ""),
                    ],
                ),
                (
                    "Internal Channel Volume Mono",
                    if index == 0 {
                        &[("Left", "0.12", "")]
                    } else {
                        &[]
                    },
                ),
            ],
        );
        fs::write(&path, xml).unwrap();
        let imported = plastic_core::premiere::read(&path, None).unwrap();
        let issues = &imported.issues;
        let picture = &imported.project.tracks[0].items[0];
        let dialogue = &imported.project.tracks[2].items[0];
        let Content::Video { ref look, .. } = picture.content else {
            panic!("missing picture")
        };
        let Content::Audio { ref gain, .. } = dialogue.content else {
            panic!("missing dialogue")
        };
        assert_eq!(
            (
                look.transform.x,
                look.transform.y,
                look.transform.scale,
                look.transform.rotation
            ),
            (240.0, -270.0, 0.5, 15.0)
        );
        assert_eq!(
            (
                look.crop.left,
                look.crop.top,
                look.crop.right,
                look.crop.bottom
            ),
            (9.0, 3.0, 4.0, 5.0)
        );
        assert_eq!(
            (look.opacity, look.blend),
            (0.75, blend),
            "blend {blend_id}"
        );
        assert!((look.blur - if stereo { 5.0 } else { 3.5625 }).abs() < 0.0001);
        let motion = look
            .keyframes
            .iter()
            .find(|track| track.property == KeyProp::X)
            .unwrap();
        assert_eq!(
            motion
                .keyframes
                .iter()
                .map(|k| (k.time.secs(), k.value))
                .collect::<Vec<_>>(),
            [(0.0, 240.0), (1.0, 480.0)]
        );
        let dissolve = look.transition_in.as_ref().unwrap();
        assert_eq!(
            (dissolve.preset.as_str(), dissolve.duration.unwrap().secs()),
            ("dissolve", 0.25)
        );
        assert_eq!(gain.volume, if muted { 0 } else { 40 });
        assert_eq!(
            (gain.fade_in.unwrap().secs(), gain.fade_out.unwrap().secs()),
            (0.25, 0.5)
        );
        let easing = if fade == "Constant Gain" {
            Easing::Linear
        } else {
            Easing::EaseInOut
        };
        assert_eq!(
            (gain.fade_in_easing, gain.fade_out_easing),
            (easing, easing)
        );
        let approximated = |clip: &str, detail: &str| {
            issues
                .iter()
                .any(|i| !i.skipped && i.item == clip && i.detail == detail)
        };
        assert_eq!(
            approximated("Audio shot", "per-channel volume was not imported"),
            changed_channel,
            "{channel}: {issues:?}"
        );
        assert_eq!(
            approximated("Picture shot", "animated blend mode uses its first value"),
            animated_blend,
            "{issues:?}"
        );
        assert_eq!(
            approximated("Picture shot", "unsupported blend mode 999"),
            blend_id == "999",
            "{issues:?}"
        );
        let unsupported: Vec<_> = issues
            .iter()
            .filter(|i| i.detail.starts_with("unsupported effect "))
            .map(|i| i.detail.as_str())
            .collect();
        assert_eq!(
            unsupported,
            ["unsupported effect AE.ADBE Unported"],
            "{issues:?}"
        );
    }
}

use super::{Recipe, kit};
use anyhow::{Context as _, Result, bail, ensure};
use plastic_core::{
    color::{Curves, Lut},
    model::{Canvas, ColorWork, Content, Gain, Grade, Item, Look, Media, MediaKind, Project,
        Rgb, ShaderItem, Track, TrackKind},
    ops,
    time::Time,
};
use serde::Deserialize;
use serde_json::Value;
use std::{collections::BTreeMap, fs, ops::Range, path::Path, process::{Command, Stdio}};

const WIDTH: u32 = 640;
const HEIGHT: u32 = 360;
const FPS: u32 = 24;
const SCENE_FPS: u32 = 12;
const SECONDS: u64 = 5;

#[derive(Default, Deserialize)]
#[serde(default)]
struct GradeStarter {
    lift: [f32; 3],
    gamma: [f32; 3],
    gain: [f32; 3],
    saturation: Option<f32>,
    curves: Option<Curves>,
    lut: Option<Lut>,
}

impl GradeStarter {
    fn look(self) -> Look {
        let rgb = |[r, g, b]: [f32; 3]| Rgb::new(r, g, b);
        Look {
            grade: Some(Grade {
                offset: Rgb::default(), lift: rgb(self.lift), gamma: rgb(self.gamma),
                gain: rgb(self.gain), saturation: self.saturation.unwrap_or(1.),
            }),
            color: ColorWork { curves: self.curves, lut: self.lut, ..Default::default() },
            ..Look::default()
        }
    }
}

fn sample_video(root: &Path, project: &mut Project, id: &str, source: &str, filter: &str) -> Result<()> {
    let rel = format!("media/{id}.mp4");
    let source = format!("{source}=size={WIDTH}x{HEIGHT}:rate={FPS}");
    generate(root, &rel, &source, &[
        "-t", "5", "-vf", filter, "-c:v", "libx264", "-preset", "ultrafast",
        "-threads", "1", "-pix_fmt", "yuv420p",
    ])?;
    ops::add_media(project, id, Media {
        name: id.to_owned(), path: rel.into(),
        kind: MediaKind::Video {
            width: WIDTH, height: HEIGHT, duration: Time::of_frame(SECONDS * u64::from(FPS), FPS),
            has_audio: false,
        },
    })
}

fn sample_audio(root: &Path, project: &mut Project, id: &str, seconds: f64, source: &str) -> Result<()> {
    let rel = format!("media/{id}.wav");
    generate(root, &rel, source, &["-t", &seconds.to_string(), "-c:a", "pcm_s16le"])?;
    ops::add_media(project, id, Media {
        name: id.to_owned(), path: rel.into(),
        kind: MediaKind::Audio { duration: Time::from_secs_ms(seconds) },
    })
}

fn generate(root: &Path, rel: &str, source: &str, args: &[&str]) -> Result<()> {
    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", source])
        .args(args).arg(root.join(rel)).stdin(Stdio::null()).output()
        .context("Start ffmpeg to generate sample media")?;
    ensure!(output.status.success(), "Generate sample media: {}", String::from_utf8_lossy(&output.stderr).trim());
    Ok(())
}

fn track(id: &str, kind: TrackKind, items: Vec<Item>) -> Track {
    Track {
        id: id.into(), name: id.into(), kind, visible: true, muted: false, locked: false,
        solo: false, unsupported: Default::default(), items,
    }
}

fn item(id: &str, start: f64, end: f64, content: Content) -> Item {
    Item {
        id: id.into(), name: id.into(), start: Time::from_secs_ms(start), end: Time::from_secs_ms(end),
        content, hidden: false, z_index: 0., unsupported: Default::default(),
    }
}

fn shot(media: &str, look: Look) -> Content {
    Content::Video {
        media: media.into(), src_in: Time::ZERO, audio: None, audio_source: None,
        look, speed: Default::default(),
    }
}

fn asset(id: &str, name: &str) -> Result<&'static str> {
    kit(id).iter().find_map(|(key, value)| (*key == name).then_some(*value))
        .with_context(|| format!("Missing {name} in the {id} recipe"))
}

/// Kit templates a reel recipe's preview draws, top layer first.
fn reel_preview(id: &str) -> Option<&'static [&'static str]> {
    match id {
        "reel.lyric-collage" => Some(&["templates/lyrics.tsx", "templates/background.tsx"]),
        "reel.founder-story" => Some(&["templates/captions.tsx"]),
        "reel.retro-explainer" => Some(&["templates/halftone-overlay.tsx", "templates/kinetic-title.tsx"]),
        "reel.recreate-reference" => Some(&["templates/onion-skin.tsx"]),
        "reel.creator-tutorial" => Some(&["templates/captions.tsx", "templates/kinetic.tsx"]),
        "reel.app-journey" => Some(&["templates/social-post.tsx"]),
        "reel.motion-design" => Some(&["templates/type-slam.tsx"]),
        "reel.visual-essay" => Some(&["templates/opening-question.tsx"]),
        "launch.story-film" => Some(&["templates/act2-rain-pile.tsx"]),
        "launch.centered-mark" => Some(&["templates/radial-orbit.tsx"]),
        "launch.dark-orbit" => Some(&["templates/xray-chat.tsx"]),
        "launch.shape-cuts" => Some(&["templates/horizon-wordmark.tsx"]),
        "reel.story-trailer" => Some(&["templates/title-stamp.tsx"]),
        "reel.field-notes" => Some(&["templates/scatter-build.tsx"]),
        "launch.product-orbit" => Some(&["templates/colour-flower.tsx"]),
        "launch.archive-film" => Some(&["templates/neon-diagram.tsx"]),
        "reel.big-type" => Some(&["templates/mark-stop.tsx"]),
        "reel.lyric-stage" => Some(&["templates/ransom-title.tsx"]),
        "launch.name-parade" => Some(&["templates/mark-parade.tsx"]),
        "launch.chat-story" => Some(&["templates/chat-thread.tsx"]),
        "launch.living-catalogue" => Some(&["templates/swatch-fan.tsx"]),
        "launch.status-morph" => Some(&["templates/status-morph.tsx"]),
        "reel.typed-story" => Some(&["templates/typed-story.tsx"]),
        "launch.lock-screen" => Some(&["templates/lock-screen.tsx"]),
        "launch.floating-screens" => Some(&["templates/air-screens.tsx"]),
        "reel.nature-documentary" => Some(&["templates/title-card.tsx"]),
        "reel.fair-share" => Some(&["templates/fair-share.tsx"]),
        "reel.two-lives" => Some(&["templates/opening-names.tsx"]),
        "reel.endless-zoom" => Some(&["templates/endless-zoom.tsx"]),
        "launch.noise-to-calm" => Some(&["templates/reel-column.tsx"]),
        "reel.paper-hands" => Some(&["templates/opening-fold.tsx"]),
        _ => None,
    }
}

pub(super) fn build(recipe: &Recipe, grade: Option<&Value>, root: &Path) -> Result<Range<u64>> {
    fs::create_dir_all(root.join("media"))?;
    let scene = recipe.id.starts_with("scene.");
    let mut project = Project {
        id: recipe.id.clone(), name: recipe.name.clone(),
        canvas: Canvas { width: WIDTH, height: HEIGHT, fps: if scene { SCENE_FPS } else { FPS }, sample_rate: 48_000 },
        media: Default::default(), tracks: vec![], markers: vec![], provenance: None,
    };
    sample_video(root, &mut project, "sample", "testsrc2", "null")?;
    let first_frame = if recipe.id == "match-cut-sfx-edit" {
        match_cut(root, &mut project)?
    } else {
        let look = if let Some(grade) = grade {
            serde_json::from_value::<GradeStarter>(grade.clone())?.look()
        } else if scene {
            ops::add_media(&mut project, "scene-graphic", Media {
                name: recipe.name.clone(), path: Default::default(),
                kind: MediaKind::Code {
                    source: asset(&recipe.id, "scene.tsx")?.into(), width: WIDTH, height: HEIGHT,
                    assets: Default::default(),
                },
            })?;
            project.tracks.push(track("Scene", TrackKind::Video, vec![item("scene", 0., SECONDS as f64,
                Content::Code { media: "scene-graphic".into(), src_in: Time::ZERO, look: Look::default() })]));
            Look::default()
        } else if let Some(files) = reel_preview(&recipe.id) {
            // Top track first: the style's own templates, drawn with their demo settings over the sample.
            for (index, file) in files.iter().enumerate() {
                let media = format!("reel-{index}");
                ops::add_media(&mut project, &media, Media {
                    name: (*file).into(), path: Default::default(),
                    kind: MediaKind::Code {
                        source: asset(&recipe.id, file)?.into(), width: WIDTH, height: HEIGHT,
                        assets: Default::default(),
                    },
                })?;
                project.tracks.push(track(&media, TrackKind::Video, vec![item(&media, 0., SECONDS as f64,
                    Content::Code { media: media.clone(), src_in: Time::ZERO, look: Look::default() })]));
            }
            Look::default()
        } else {
            bail!("No preview starter for {}", recipe.id);
        };
        project.tracks.push(track("Sample", TrackKind::Video, vec![item("sample", 0., SECONDS as f64, shot("sample", look))]));
        0
    };
    project.save_new(root)?;
    Ok(first_frame..first_frame + SECONDS * u64::from(project.canvas.fps))
}

#[derive(Deserialize)]
struct Montage {
    #[serde(rename = "blackAt")]
    black_at: f64,
    slots: Vec<Slot>,
    music: Cue,
    #[serde(rename = "fixedSfx")]
    fixed_sfx: Vec<Cue>,
    grade: MontageGrade,
}

#[derive(Deserialize)]
struct Slot {
    id: String,
    start: f64,
    end: f64,
}

#[derive(Deserialize)]
struct Cue {
    start: f64,
    end: f64,
    volume: u16,
}

#[derive(Deserialize)]
struct MontageGrade {
    wheels: Wheels,
    curves: MontageCurves,
    saturation: f32,
}

#[derive(Deserialize)]
struct Wheels {
    lift: Wheel,
    gamma: Wheel,
    gain: Wheel,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Wheel { r: f32, g: f32, b: f32, y: Option<f32> }

impl Wheel {
    fn channels(self) -> [f32; 3] {
        Rgb { r: self.r, g: self.g, b: self.b, y: self.y }.channels()
    }
}

#[derive(Deserialize)]
struct MontageCurves {
    master: Vec<[f32; 2]>,
    #[serde(rename = "hueVsSat")]
    hue_vs_sat: Vec<[f32; 2]>,
}

#[derive(Deserialize)]
struct Film {
    params: BTreeMap<String, f32>,
}

fn cue(id: &str, media: &str, start: f64, end: f64, volume: u16) -> Item {
    item(id, start, end, Content::Audio {
        media: media.into(), src_in: Time::ZERO,
        gain: Gain { volume, fade_in: Some(Time::from_millis(10)),
            fade_out: Some(Time::from_millis(80)), ..Gain::UNITY },
        speed: Default::default(),
    })
}

fn match_cut(root: &Path, project: &mut Project) -> Result<u64> {
    let montage: Montage = serde_json::from_str(asset(&project.id, "structure.json")?)?;
    let film: BTreeMap<String, Film> = serde_json::from_str(asset(&project.id, "shaders/shaders.json")?)?;
    let film = film.get("film").context("The match-cut starter is missing its film settings")?;
    let sources = ["sample", "sample-flip", "sample-bars", "sample-flopped"];
    for (id, source, filter) in [
        (sources[1], "testsrc2", "hflip"),
        (sources[2], "smptehdbars", "null"),
        (sources[3], "testsrc2", "vflip"),
    ] {
        sample_video(root, project, id, source, filter)?;
    }
    sample_audio(root, project, "demo-score", montage.music.end, "sine=frequency=110:sample_rate=48000")?;
    let max_cue = montage.fixed_sfx.iter().map(|cue| cue.end - cue.start).fold(0., f64::max);
    sample_audio(root, project, "demo-impact", max_cue, "sine=frequency=62:sample_rate=48000")?;
    let grade = montage.grade;
    let look = GradeStarter {
        lift: grade.wheels.lift.channels(), gamma: grade.wheels.gamma.channels(),
        gain: grade.wheels.gain.channels(), saturation: Some(grade.saturation),
        curves: Some(Curves { master: grade.curves.master, hue_vs_sat: grade.curves.hue_vs_sat, ..Curves::default() }),
        lut: None,
    }.look();
    project.tracks.push(track("35 mm film", TrackKind::Video, vec![item("film", 0., montage.black_at,
        Content::Shader(Box::new(ShaderItem {
            source: asset(&project.id, "shaders/film.glsl")?.into(),
            params: film.params.iter().map(|(key, &value)| (key.clone(), vec![value])).collect(),
            amount: 1., fade_in: 0., fade_out: 0., region: Default::default(),
            param_keys: Default::default(), layer: None,
        })))]));
    project.tracks.push(track("Match cuts", TrackKind::Video, montage.slots.iter().enumerate()
        .map(|(index, slot)| item(&slot.id, slot.start, slot.end, shot(sources[index % sources.len()], look.clone())))
        .collect()));
    project.tracks.push(track("Sample accents", TrackKind::Audio, montage.fixed_sfx.iter().enumerate()
        .map(|(index, c)| cue(&format!("accent-{index}"), "demo-impact", c.start, c.end, c.volume)).collect()));
    let drop = montage.slots.iter().find(|slot| slot.id == "a1").context("No match-cut drop")?;
    let breath = montage.slots.iter().find(|slot| slot.id == "breath").context("No match-cut breather")?;
    project.tracks.push(track("Sample score", TrackKind::Audio, vec![
        cue("score-open", "demo-score", montage.music.start, breath.start, montage.music.volume / 2),
        cue("score-finish", "demo-score", breath.end, montage.music.end, montage.music.volume),
    ]));
    Ok(Time::from_secs_ms(drop.start - 0.5).frame_ceil(FPS))
}

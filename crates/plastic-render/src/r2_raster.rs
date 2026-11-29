use anyhow::{Context, Result, ensure};
use plastic_core::time::Time;
use plastic_media::cancel::Cancel;
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::Duration;

pub const GIF_RATES: [u32; 5] = [5, 10, 15, 20, 30];
pub const GIF_PALETTES: [u32; 3] = [64, 128, 256];

#[derive(Clone, Copy, Debug, Default)]
pub enum GifDither {
    None,
    #[default]
    FloydSteinberg,
    Atkinson,
}

impl GifDither {
    fn filter(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::FloydSteinberg => "floyd_steinberg",
            Self::Atkinson => "atkinson",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct GifOptions {
    pub colors: u32,
    pub dither: GifDither,
    /// Sub-frame offset of the selected range, relative to the regular export grid.
    pub phase: Time,
}

#[derive(Clone, Copy, Debug)]
pub enum ExtraVideo {
    HevcMov,
    HevcMkv,
    Vp9Mkv,
    Av1Mp4,
    Av1Webm,
    Av1Mkv,
}

impl ExtraVideo {
    pub fn encoder(self) -> &'static str {
        match self {
            Self::HevcMov | Self::HevcMkv => "hevc_videotoolbox",
            Self::Vp9Mkv => "libvpx-vp9",
            Self::Av1Mp4 | Self::Av1Webm | Self::Av1Mkv => "libsvtav1",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::HevcMov => "mov",
            Self::Av1Mp4 => "mp4",
            Self::Av1Webm => "webm",
            Self::HevcMkv | Self::Vp9Mkv | Self::Av1Mkv => "mkv",
        }
    }

    fn args(self, cmd: &mut Command, bitrate: u32, fps: u32) {
        let extension = self.extension();
        let pixel_format = if self.encoder() == "hevc_videotoolbox" {
            "nv12"
        } else {
            "yuv420p"
        };
        cmd.args(["-map", "0:v:0", "-map", "1:a:0", "-vf"])
            .arg(format!(
                "scale=out_color_matrix=bt709:out_range=tv,format={pixel_format}"
            ))
            .args(["-c:v", self.encoder()]);
        match self {
            Self::HevcMov => {
                cmd.args(["-tag:v", "hvc1"]);
            }
            Self::HevcMkv => {}
            Self::Vp9Mkv => {
                cmd.args(["-deadline", "good", "-cpu-used", "4", "-row-mt", "1"]);
            }
            _ => {
                cmd.args(["-preset", "8", "-svtav1-params", "lp=4"]);
            }
        }
        cmd.args(["-b:v", &format!("{bitrate}M")]);
        // SVT accepts a max rate only in CRF mode, not in bitrate mode.
        if !matches!(self, Self::Av1Mp4 | Self::Av1Webm | Self::Av1Mkv) {
            cmd.args([
                "-maxrate",
                &format!("{}M", (bitrate * 3).div_ceil(2)),
                "-bufsize",
                &format!("{}M", bitrate * 2),
            ]);
        }
        cmd.args([
            "-g",
            &(2 * fps).to_string(),
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-colorspace",
            "bt709",
            "-color_range",
            "tv",
        ]);
        if matches!(self, Self::Av1Webm | Self::Vp9Mkv | Self::Av1Mkv) {
            cmd.args(["-c:a", "libopus", "-b:a", "160k"]);
        } else {
            cmd.args(["-c:a", "aac", "-b:a", "192k"]);
        }
        if extension == "mp4" {
            cmd.args(["-movflags", "+faststart"]);
        }
        cmd.args([
            "-f",
            if extension == "mkv" {
                "matroska"
            } else {
                extension
            },
        ]);
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub enum RasterFormat {
    /// The existing Encoder and its existing codec selection.
    #[default]
    Video,
    Gif(GifOptions),
    ExtraVideo(ExtraVideo),
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RasterOptions {
    pub format: RasterFormat,
    pub watermark: bool,
}

pub(super) struct RasterEncoder {
    child: Child,
    input: Option<BufWriter<ChildStdin>>,
    log: PathBuf,
    staged: PathBuf,
}

impl RasterEncoder {
    pub(super) fn spawn(
        format: RasterFormat,
        size: (u32, u32),
        fps: u32,
        frames: u64,
        bitrate: u32,
        audio: &Path,
        tmp: &Path,
    ) -> Result<Self> {
        let (w, h) = size;
        let mut cmd = Command::new("ffmpeg");
        cmd.args([
            "-nostdin",
            "-v",
            "error",
            "-y",
            "-f",
            "rawvideo",
            "-pixel_format",
            "rgba",
            "-video_size",
            &format!("{w}x{h}"),
            "-framerate",
            &fps.to_string(),
            "-i",
            "pipe:0",
        ]);
        match format {
            RasterFormat::Gif(opts) => {
                let graph = format!(
                    "[0:v]split[picture][stats];[stats]palettegen=max_colors={}:stats_mode=single:reserve_transparent=0[palette];[picture][palette]paletteuse=new=1:dither={}",
                    opts.colors,
                    opts.dither.filter()
                );
                let centis = |n: u64| (n * 100 + u64::from(fps / 2)) / u64::from(fps);
                let last_delay = centis(frames) - centis(frames - 1);
                cmd.args([
                    "-filter_complex_threads",
                    "1",
                    "-filter_complex",
                    &graph,
                    "-an",
                    "-gifflags",
                    "-offsetting-transdiff",
                    "-loop",
                    "0",
                    "-final_delay",
                    &last_delay.to_string(),
                    "-f",
                    "gif",
                ]);
            }
            RasterFormat::ExtraVideo(codec) => {
                cmd.arg("-i").arg(audio);
                codec.args(&mut cmd, bitrate, fps);
            }
            RasterFormat::Video => {
                unreachable!("the existing encoder handles the original video formats")
            }
        }
        let log = tmp.join("ffmpeg.log");
        let staged = tmp.join("output");
        let mut child = cmd
            .arg(&staged)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(File::create(&log)?)
            .spawn()
            .context("start ffmpeg export")?;
        let input = child.stdin.take().map(BufWriter::new);
        Ok(Self {
            child,
            input,
            log,
            staged,
        })
    }

    pub(super) fn write_frame(&mut self, rgba: &[u8]) -> Result<()> {
        let result = self
            .input
            .as_mut()
            .context("encoder input is closed")?
            .write_all(rgba);
        result.with_context(|| format!("write export frame: {}", self.error_log()))
    }

    pub(super) fn finish(mut self, out: &Path, cancel: &Cancel) -> Result<()> {
        let flushed = self
            .input
            .take()
            .context("encoder input is closed")?
            .flush();
        let status = loop {
            cancel.check()?;
            if let Some(status) = self.child.try_wait()? {
                break status;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        ensure!(
            status.success(),
            "ffmpeg export failed ({status}): {}",
            self.error_log()
        );
        flushed.context("flush export frames")?;
        ensure!(
            self.staged.metadata()?.len() > 0,
            "ffmpeg produced no export data"
        );
        cancel.check()?;
        fs::rename(&self.staged, out).with_context(|| format!("publish {}", out.display()))
    }

    fn error_log(&self) -> String {
        fs::read_to_string(&self.log).unwrap_or_default()
    }
}

impl Drop for RasterEncoder {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

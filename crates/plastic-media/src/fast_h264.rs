//! Direct `libx264` + H.264 non-reference `P_SKIP` + single-pass `libavformat` MP4 muxer.
//!
//! Compiled when the x264 and FFmpeg headers are found at build time (`cfg(plastic_fast_h264)`).
//! The libraries themselves are loaded at runtime with `dlopen`, by the exact ABI versions of
//! those headers; `is_available()` is false when they are missing, mismatched, or when
//! `PLASTIC_DISABLE_FAST_H264` is set.

#[cfg(plastic_fast_h264)]
use anyhow::{Context, ensure};
use anyhow::{Result, bail};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct FastH264Config {
    pub width: u32,
    pub height: u32,
    pub fps_num: u32,
    pub fps_den: u32,
    pub bitrate_mbps: u32,
    pub threads: u32,
    /// When true, picks CRF 18..21 from `bitrate_mbps` (CRF 18 at 18 Mb/s and above); when false,
    /// CRF 21. Both use x264's `ultrafast` preset with CAVLC, no B-frames, no deblocking, and a VBV
    /// cap of 1.5x `bitrate_mbps` with a 2x buffer.
    pub high_quality: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct FastSegmentInfo {
    pub path: PathBuf,
    pub frames: u64,
    pub extradata: Vec<u8>,
}

pub fn is_available() -> bool {
    #[cfg(plastic_fast_h264)]
    {
        std::env::var_os("PLASTIC_DISABLE_FAST_H264").is_none()
            && unsafe { ffi::plastic_fast_h264_available() } == 1
    }
    #[cfg(not(plastic_fast_h264))]
    {
        false
    }
}

#[cfg(plastic_fast_h264)]
mod ffi {
    use std::ffi::c_char;

    #[repr(C)]
    pub struct PlasticFastEncoder {
        _private: [u8; 0],
    }

    unsafe extern "C" {
        pub fn plastic_fast_h264_available() -> i32;

        pub fn plastic_fast_h264_open(
            seg_bin_path: *const c_char,
            width: u32,
            height: u32,
            fps_num: u32,
            fps_den: u32,
            bitrate_mbps: u32,
            threads: u32,
            high_quality: i32,
        ) -> *mut PlasticFastEncoder;

        pub fn plastic_fast_h264_encode_nv12(
            enc: *mut PlasticFastEncoder,
            pts_frame: u64,
            y: *const u8,
            uv: *const u8,
        ) -> i32;

        pub fn plastic_fast_h264_encode_dup(
            enc: *mut PlasticFastEncoder,
            pts_frame: u64,
        ) -> i32;

        pub fn plastic_fast_h264_finish(
            enc: *mut PlasticFastEncoder,
            out_frames: *mut u64,
            out_extradata: *mut u8,
            out_extradata_len: *mut usize,
        ) -> i32;

        pub fn plastic_fast_h264_abort(enc: *mut PlasticFastEncoder);

        pub fn plastic_fast_h264_mux_mp4(
            seg_paths: *const *const c_char,
            n_segs: usize,
            extradata: *const u8,
            extradata_len: usize,
            audio_m4a_path: *const c_char,
            out_mp4_path: *const c_char,
            width: u32,
            height: u32,
            fps_num: u32,
            fps_den: u32,
            total_frames: u64,
        ) -> i32;
    }
}

#[cfg(plastic_fast_h264)]
pub struct FastSegmentEncoder {
    raw: *mut ffi::PlasticFastEncoder,
    path: PathBuf,
    y_len: usize,
    uv_len: usize,
}

#[cfg(plastic_fast_h264)]
unsafe impl Send for FastSegmentEncoder {}

#[cfg(plastic_fast_h264)]
impl FastSegmentEncoder {
    pub fn open(seg_bin_path: &Path, cfg: &FastH264Config) -> Result<Self> {
        ensure!(
            cfg.width > 0 && cfg.height > 0 && cfg.width.is_multiple_of(2) && cfg.height.is_multiple_of(2),
            "NV12 dimensions must be positive and even, got {}x{}",
            cfg.width,
            cfg.height
        );
        ensure!(cfg.fps_num > 0 && cfg.fps_den > 0, "invalid fps {}/{}", cfg.fps_num, cfg.fps_den);
        if let Some(parent) = seg_bin_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
        }
        let c_path = std::ffi::CString::new(seg_bin_path.as_os_str().as_encoded_bytes())
            .context("segment path contains interior NUL")?;
        let raw = unsafe {
            ffi::plastic_fast_h264_open(
                c_path.as_ptr(),
                cfg.width,
                cfg.height,
                cfg.fps_num,
                cfg.fps_den,
                cfg.bitrate_mbps,
                cfg.threads,
                i32::from(cfg.high_quality),
            )
        };
        if raw.is_null() {
            ensure!(is_available(), "fast H.264 libraries are unavailable");
            bail!("failed to open fast H.264 segment encoder for {}", seg_bin_path.display());
        }
        let y_len = cfg.width as usize * cfg.height as usize;
        Ok(Self {
            raw,
            path: seg_bin_path.to_path_buf(),
            y_len,
            uv_len: y_len / 2,
        })
    }

    pub fn encode_nv12(&mut self, pts_frame: u64, y: &[u8], uv: &[u8]) -> Result<()> {
        ensure!(y.len() == self.y_len, "Y plane length {} != {}", y.len(), self.y_len);
        ensure!(uv.len() == self.uv_len, "UV plane length {} != {}", uv.len(), self.uv_len);
        let rc = unsafe { ffi::plastic_fast_h264_encode_nv12(self.raw, pts_frame, y.as_ptr(), uv.as_ptr()) };
        ensure!(rc == 0, "fast H.264 encode_nv12 failed at frame {pts_frame} (code {rc})");
        Ok(())
    }

    pub fn encode_dup(&mut self, pts_frame: u64) -> Result<()> {
        let rc = unsafe { ffi::plastic_fast_h264_encode_dup(self.raw, pts_frame) };
        ensure!(rc == 0, "fast H.264 encode_dup failed at frame {pts_frame} (code {rc})");
        Ok(())
    }

    pub fn finish(mut self) -> Result<FastSegmentInfo> {
        let mut frames = 0u64;
        let mut extradata = vec![0u8; 1024];
        let mut extradata_len = extradata.len();
        let raw = std::mem::replace(&mut self.raw, std::ptr::null_mut());
        let rc = unsafe {
            ffi::plastic_fast_h264_finish(
                raw,
                &mut frames,
                extradata.as_mut_ptr(),
                &mut extradata_len,
            )
        };
        ensure!(rc == 0, "fast H.264 finish failed for {} (code {rc})", self.path.display());
        extradata.truncate(extradata_len);
        Ok(FastSegmentInfo {
            path: self.path.clone(),
            frames,
            extradata,
        })
    }
}

#[cfg(plastic_fast_h264)]
impl Drop for FastSegmentEncoder {
    fn drop(&mut self) {
        if !self.raw.is_null() {
            unsafe { ffi::plastic_fast_h264_abort(self.raw) };
            self.raw = std::ptr::null_mut();
        }
    }
}

#[cfg(plastic_fast_h264)]
pub fn mux_segments_to_mp4(
    segments: &[FastSegmentInfo],
    audio_m4a: Option<&Path>,
    out_mp4: &Path,
    width: u32,
    height: u32,
    fps_num: u32,
    fps_den: u32,
) -> Result<()> {
    ensure!(!segments.is_empty(), "cannot mux empty segment list");
    ensure!(is_available(), "fast H.264 libraries are unavailable");
    let extradata = &segments[0].extradata;
    ensure!(!extradata.is_empty(), "first segment has empty avcC extradata");
    if let Some(parent) = out_mp4.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }

    let c_segs: Vec<std::ffi::CString> = segments
        .iter()
        .map(|s| {
            std::ffi::CString::new(s.path.as_os_str().as_encoded_bytes())
                .context("segment path contains NUL")
        })
        .collect::<Result<_>>()?;
    let ptrs: Vec<*const std::ffi::c_char> = c_segs.iter().map(|s| s.as_ptr()).collect();

    let c_audio = audio_m4a
        .map(|p| {
            std::ffi::CString::new(p.as_os_str().as_encoded_bytes())
                .context("audio path contains NUL")
        })
        .transpose()?;
    let c_out = std::ffi::CString::new(out_mp4.as_os_str().as_encoded_bytes())
        .context("output MP4 path contains NUL")?;

    let rc = unsafe {
        ffi::plastic_fast_h264_mux_mp4(
            ptrs.as_ptr(),
            ptrs.len(),
            extradata.as_ptr(),
            extradata.len(),
            c_audio.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            c_out.as_ptr(),
            width,
            height,
            fps_num,
            fps_den,
            segments.iter().map(|s| s.frames).sum(),
        )
    };
    ensure!(rc == 0, "fast H.264 MP4 mux failed for {} (code {rc})", out_mp4.display());
    Ok(())
}

#[cfg(not(plastic_fast_h264))]
pub struct FastSegmentEncoder;

#[cfg(not(plastic_fast_h264))]
impl FastSegmentEncoder {
    pub fn open(_seg_bin_path: &Path, _cfg: &FastH264Config) -> Result<Self> {
        bail!("fast_h264 is unavailable on this build (libx264/libavformat dev libraries not found)")
    }
    pub fn encode_nv12(&mut self, _pts_frame: u64, _y: &[u8], _uv: &[u8]) -> Result<()> {
        bail!("fast_h264 unavailable")
    }
    pub fn encode_dup(&mut self, _pts_frame: u64) -> Result<()> {
        bail!("fast_h264 unavailable")
    }
    pub fn finish(self) -> Result<FastSegmentInfo> {
        bail!("fast_h264 unavailable")
    }
}

#[cfg(not(plastic_fast_h264))]
pub fn mux_segments_to_mp4(
    _segments: &[FastSegmentInfo],
    _audio_m4a: Option<&Path>,
    _out_mp4: &Path,
    _width: u32,
    _height: u32,
    _fps_num: u32,
    _fps_den: u32,
) -> Result<()> {
    bail!("fast_h264 is unavailable on this build (libx264/libavformat dev libraries not found)")
}

#[cfg(all(test, plastic_fast_h264))]
mod tests {
    use super::*;
    use std::process::Command;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "plastic-fast-h264-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn pskip_multi_segment_mp4_is_bit_exact_on_sw_and_videotoolbox() -> Result<()> {
        assert!(is_available());
        let dir = scratch("pskip-multi");
        let w = 640u32;
        let h = 360u32;
        let y_len = (w * h) as usize;
        let uv_len = y_len / 2;

        // Generate 30 distinct synthetic NV12 frames with spatial patterns
        let frames: Vec<(Vec<u8>, Vec<u8>)> = (0..30u32)
            .map(|f| {
                let mut y = vec![0u8; y_len];
                for row in 0..h {
                    for col in 0..w {
                        y[(row * w + col) as usize] =
                            (16 + ((col + row + f * 7) % 219)) as u8;
                    }
                }
                let uv = vec![128u8; uv_len];
                (y, uv)
            })
            .collect();

        let cfg = FastH264Config {
            width: w,
            height: h,
            fps_num: 60,
            fps_den: 1,
            bitrate_mbps: 12,
            threads: 2,
            high_quality: true,
        };

        // Encode 2 segments of 120 frames each = 240 total frames:
        // Seg 0: 30fps->60fps (each frame duplicated once -> 60 unique + 60 P_SKIP)
        // Seg 1: 60-frame static hold + 60 frames with arbitrary hold lengths
        let seg0_path = dir.join("seg0.bin");
        let mut e0 = FastSegmentEncoder::open(&seg0_path, &cfg)?;
        for k in 0..120u64 {
            if k % 2 == 0 {
                let (y, uv) = &frames[((k / 2) % 30) as usize];
                e0.encode_nv12(k, y, uv)?;
            } else {
                e0.encode_dup(k)?;
            }
        }
        let info0 = e0.finish()?;
        assert_eq!(info0.frames, 120);

        let seg1_path = dir.join("seg1.bin");
        let mut e1 = FastSegmentEncoder::open(&seg1_path, &cfg)?;
        for k in 0..120u64 {
            if k == 0 {
                let (y, uv) = &frames[5];
                e1.encode_nv12(120 + k, y, uv)?;
            } else if k < 60 {
                // 59 consecutive P_SKIP frames!
                e1.encode_dup(120 + k)?;
            } else if k == 60 || k == 75 || k == 90 {
                let (y, uv) = &frames[((k / 5) % 30) as usize];
                e1.encode_nv12(120 + k, y, uv)?;
            } else {
                e1.encode_dup(120 + k)?;
            }
        }
        let info1 = e1.finish()?;
        assert_eq!(info1.frames, 120);

        // Also create a 4s AAC M4A audio file to test audio stream copy muxing
        let audio = dir.join("tone.m4a");
        let st = Command::new("ffmpeg")
            .args([
                "-nostdin", "-v", "error", "-y",
                "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=4",
                "-c:a", "aac", "-b:a", "192k",
            ])
            .arg(&audio)
            .status()?;
        assert!(st.success());

        let out_mp4 = dir.join("out.mp4");
        mux_segments_to_mp4(&[info0, info1], Some(&audio), &out_mp4, w, h, 60, 1)?;

        // Verify ffprobe metadata with zero warnings
        let probe = Command::new("ffprobe")
            .args([
                "-v", "warning", "-count_frames", "-select_streams", "v:0",
                "-show_entries", "stream=codec_name,width,height,has_b_frames,r_frame_rate,avg_frame_rate,nb_frames,nb_read_frames,color_space,color_range",
                "-of", "json",
            ])
            .arg(&out_mp4)
            .output()?;
        assert!(probe.status.success());
        assert!(
            probe.stderr.is_empty(),
            "ffprobe warnings: {}",
            String::from_utf8_lossy(&probe.stderr)
        );
        let j: serde_json::Value = serde_json::from_slice(&probe.stdout)?;
        let s = &j["streams"][0];
        assert_eq!(s["codec_name"], "h264");
        assert_eq!(s["width"], w);
        assert_eq!(s["height"], h);
        assert_eq!(s["has_b_frames"], 0);
        assert_eq!(s["r_frame_rate"], "60/1");
        assert_eq!(s["avg_frame_rate"], "60/1");
        assert_eq!(s["nb_frames"], "240");
        assert_eq!(s["nb_read_frames"], "240");
        assert_eq!(s["color_space"], "bt709");
        assert_eq!(s["color_range"], "tv");

        // Verify SW decode has 0 warnings and exact duplicate frame hashes
        let sw = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "warning", "-i"])
            .arg(&out_mp4)
            .args(["-map", "0:v:0", "-pix_fmt", "yuv420p", "-f", "framemd5", "-"])
            .output()?;
        assert!(sw.status.success());
        assert!(sw.stderr.is_empty(), "SW decode warnings: {}", String::from_utf8_lossy(&sw.stderr));
        let sw_md5 = String::from_utf8(sw.stdout)?;
        let hashes: Vec<&str> = sw_md5
            .lines()
            .filter(|l| l.starts_with("0,"))
            .map(|l| l.rsplit(',').next().unwrap().trim())
            .collect();
        assert_eq!(hashes.len(), 240);
        for i in 0..60 {
            assert_eq!(hashes[2 * i], hashes[2 * i + 1], "30fps pair {i} mismatch");
        }
        for k in 121..180 {
            assert_eq!(hashes[120], hashes[k], "60-frame hold mismatch at {k}");
        }

        // On macOS, verify VideoToolbox HW decode is 100% bit-exact to SW decode with 0 warnings!
        #[cfg(target_os = "macos")]
        {
            let hw = Command::new("ffmpeg")
                .args(["-nostdin", "-v", "warning", "-hwaccel", "videotoolbox", "-i"])
                .arg(&out_mp4)
                .args(["-map", "0:v:0", "-pix_fmt", "yuv420p", "-f", "framemd5", "-"])
                .output()?;
            assert!(hw.status.success());
            assert!(hw.stderr.is_empty(), "HW decode warnings: {}", String::from_utf8_lossy(&hw.stderr));
            let hw_md5 = String::from_utf8(hw.stdout)?;
            assert_eq!(sw_md5, hw_md5, "VideoToolbox HW decode differed from SW decode!");
        }

        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    /// `(nal_ref_idc != 0, pic_order_cnt_lsb)` of every slice in a segment file, using the SPS in
    /// `extradata` (avcC) for `log2_max_frame_num`.
    fn slice_pocs(seg: &[u8], extradata: &[u8]) -> Vec<(bool, u32)> {
        struct Bits<'a>(&'a [u8], usize);
        impl Bits<'_> {
            fn bit(&mut self) -> u32 {
                let b = (self.0[self.1 / 8] >> (7 - self.1 % 8)) & 1;
                self.1 += 1;
                u32::from(b)
            }
            fn bits(&mut self, n: u32) -> u32 {
                (0..n).fold(0, |v, _| (v << 1) | self.bit())
            }
            fn ue(&mut self) -> u32 {
                let mut zeros = 0;
                while self.bit() == 0 {
                    zeros += 1;
                }
                (1 << zeros) - 1 + self.bits(zeros)
            }
        }
        let unescape = |ebsp: &[u8]| {
            let (mut out, mut z) = (Vec::new(), 0);
            for &b in ebsp {
                if z == 2 && b == 3 {
                    z = 0;
                    continue;
                }
                out.push(b);
                z = if b == 0 { z + 1 } else { 0 };
            }
            out
        };
        let sps_len = usize::from(u16::from_be_bytes([extradata[6], extradata[7]]));
        let sps = unescape(&extradata[9..8 + sps_len]);
        let mut r = Bits(&sps, 0);
        let profile = r.bits(8);
        r.bits(16);
        r.ue();
        if matches!(profile, 100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128) {
            if r.ue() == 3 {
                r.bit();
            }
            r.ue();
            r.ue();
            r.bit();
            assert_eq!(r.bit(), 0, "scaling matrices are not expected");
        }
        let fnum_bits = r.ue() + 4;
        let mut out = Vec::new();
        let mut pos = 0;
        while pos + 5 <= seg.len() {
            let size = u32::from_le_bytes(seg[pos..pos + 4].try_into().unwrap()) as usize;
            let avcc = &seg[pos + 5..pos + 5 + size];
            pos += 5 + size;
            let nal = &avcc[4..];
            let body = unescape(&nal[1..]);
            let mut r = Bits(&body, 0);
            r.ue();
            r.ue();
            r.ue();
            r.bits(fnum_bits);
            if nal[0] & 0x1F == 5 {
                r.ue();
            }
            out.push(((nal[0] >> 5) & 3 != 0, r.bits(8)));
        }
        out
    }

    /// A hold longer than 64 frames must stay decodable: after 62 dups a reference P frame is
    /// forced so the POC LSB distance stays under MaxPicOrderCntLsb / 2.
    #[test]
    fn long_hold_over_64_frames_decodes_identically() -> Result<()> {
        let dir = scratch("long-hold");
        let (w, h) = (320u32, 180u32);
        let y_len = (w * h) as usize;
        let cfg = FastH264Config { width: w, height: h, fps_num: 60, fps_den: 1, bitrate_mbps: 8, threads: 2, high_quality: true };
        let seg = dir.join("seg.bin");
        let mut enc = FastSegmentEncoder::open(&seg, &cfg)?;
        let y: Vec<u8> = (0..y_len).map(|i| (16 + (i * 7 % 200)) as u8).collect();
        let uv = vec![128u8; y_len / 2];
        enc.encode_nv12(0, &y, &uv)?;
        for k in 1..100u64 {
            enc.encode_dup(k)?; // 99-frame hold
        }
        let y2: Vec<u8> = y.iter().map(|v| v.wrapping_add(13)).collect();
        enc.encode_nv12(100, &y2, &uv)?;
        for k in 101..120u64 {
            enc.encode_dup(k)?;
        }
        let info = enc.finish()?;
        assert_eq!(info.frames, 120);
        // H.264 §8.2.1.1: a picture whose POC LSB is MaxPicOrderCntLsb / 2 (128) or more past the
        // previous reference picture's is read as a wrap. Decoders that order by POC then misplace it.
        let pocs = slice_pocs(&std::fs::read(&seg)?, &info.extradata);
        assert_eq!(pocs.len(), 120);
        let mut prev_ref = 0u32;
        for (i, &(is_ref, lsb)) in pocs.iter().enumerate() {
            let dist = lsb.wrapping_sub(prev_ref) & 0xFF;
            assert!(dist < 128, "frame {i}: POC LSB {lsb} is {dist} past the last reference ({prev_ref})");
            if is_ref {
                prev_ref = lsb;
            }
        }
        let out = dir.join("out.mp4");
        mux_segments_to_mp4(&[info], None, &out, w, h, 60, 1)?;
        let sw = Command::new("ffmpeg")
            .args(["-nostdin", "-v", "warning", "-i"])
            .arg(&out)
            .args(["-map", "0:v:0", "-pix_fmt", "yuv420p", "-f", "framemd5", "-"])
            .output()?;
        assert!(sw.status.success());
        assert!(sw.stderr.is_empty(), "decode warnings: {}", String::from_utf8_lossy(&sw.stderr));
        let md5 = String::from_utf8(sw.stdout)?;
        let lines: Vec<&str> = md5.lines().filter(|l| l.starts_with("0,")).collect();
        assert_eq!(lines.len(), 120);
        let hash = |i: usize| lines[i].rsplit(',').next().unwrap().trim();
        // Output order equals input order only if every POC was derived correctly.
        let pts: Vec<i64> = lines.iter().map(|l| l.split(',').nth(2).unwrap().trim().parse().unwrap()).collect();
        assert!(pts.windows(2).all(|p| p[0] < p[1]), "frames out of order: {pts:?}");
        // The refresh at frame 63 re-encodes the same picture as a reference P frame, so it may
        // differ slightly from frame 0; every frame within each run must match.
        for i in 1..63 {
            assert_eq!(hash(0), hash(i), "hold frame {i} differs");
        }
        for i in 64..100 {
            assert_eq!(hash(63), hash(i), "hold frame {i} differs");
        }
        assert_ne!(hash(99), hash(100));
        for i in 101..120 {
            assert_eq!(hash(100), hash(i));
        }
        // VideoToolbox orders output by POC, so a wrapped POC shows up as reordered frames there.
        #[cfg(target_os = "macos")]
        {
            let hw = Command::new("ffmpeg")
                .args(["-nostdin", "-v", "warning", "-hwaccel", "videotoolbox", "-i"])
                .arg(&out)
                .args(["-map", "0:v:0", "-pix_fmt", "yuv420p", "-f", "framemd5", "-"])
                .output()?;
            assert!(hw.status.success());
            assert_eq!(String::from_utf8(hw.stdout)?, md5, "VideoToolbox decode differs from software decode");
        }
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    /// An IDR slice over half the 4 MiB splice buffer (high bitrate, noisy picture) still encodes.
    #[test]
    fn large_idr_slice_encodes() -> Result<()> {
        let dir = scratch("large-slice");
        let (w, h) = (2560u32, 1440u32);
        let y_len = (w * h) as usize;
        let cfg = FastH264Config { width: w, height: h, fps_num: 30, fps_den: 1, bitrate_mbps: 400, threads: 2, high_quality: true };
        let seg = dir.join("seg.bin");
        let mut enc = FastSegmentEncoder::open(&seg, &cfg)?;
        let mut x = 0x2545_f491_u32;
        let mut noise = |n: usize| -> Vec<u8> {
            (0..n).map(|_| { x ^= x << 13; x ^= x >> 17; x ^= x << 5; (16 + x % 220) as u8 }).collect()
        };
        let (y, uv) = (noise(y_len), noise(y_len / 2));
        enc.encode_nv12(0, &y, &uv)?;
        let info = enc.finish()?;
        assert_eq!(info.frames, 1);
        let bytes = std::fs::metadata(&seg)?.len();
        assert!(bytes > 2 * 1024 * 1024, "test slice too small to cover the case: {bytes} bytes");
        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }

    /// The libraries come from dlopen, not the link line: availability is a runtime answer and the
    /// disable switch still wins.
    #[test]
    fn libraries_load_at_runtime() {
        assert!(is_available(), "x264/FFmpeg with the build's ABI should load on this machine");
        assert_eq!(unsafe { ffi::plastic_fast_h264_available() }, 1);
    }

    #[test]
    #[ignore = "47,271-frame + 788s audio benchmark; needs PLASTIC_BENCH_FIXTURES (cam60.nv12, gfx28.nv12, audio.wav)"]
    fn bench_full_47k_segments_and_788s_audio_rust_api() -> Result<()> {
        use plastic_core::plan::AudioSeg;
        use std::time::Instant;

        let dir = scratch("bench-47k");
        let fixtures = PathBuf::from(std::env::var_os("PLASTIC_BENCH_FIXTURES").context("set PLASTIC_BENCH_FIXTURES")?);
        let cam_path = &fixtures.join("cam60.nv12");
        let gfx_path = &fixtures.join("gfx28.nv12");
        let wav_path = &fixtures.join("audio.wav");
        ensure!(cam_path.is_file() && gfx_path.is_file() && wav_path.is_file(), "benchmark fixtures missing");

        let w = 1920u32;
        let h = 1080u32;
        let y_len = (w * h) as usize;
        let fbytes = y_len * 3 / 2;
        let cam_pool = std::sync::Arc::new(std::fs::read(cam_path)?);
        let gfx_pool = std::sync::Arc::new(std::fs::read(gfx_path)?);
        let cam_n = cam_pool.len() / fbytes;
        let gfx_n = gfx_pool.len() / fbytes;

        // 1. Audio fast-path benchmark: 156 clips across 787.84s of real 24-bit WAV -> mastered M4A
        let sr = 48_000u32;
        let total_samples = (787.837_f64 * f64::from(sr)).round() as u64;
        let per_clip = total_samples / 156;
        let segs: Vec<AudioSeg> = (0..156u64)
            .map(|c| {
                let dst_start = c * per_clip;
                let dst_end = if c == 155 { total_samples } else { (c + 1) * per_clip };
                AudioSeg {
                    media: "cam".into(),
                    src_start: c * per_clip,
                    dst_start,
                    dst_end,
                    gain: 1.8,
                    fade_in: 0,
                    fade_out: 0,
                    fade_offset: 0,
                    fade_len: dst_end - dst_start,
                    fade_in_easing: Default::default(),
                    fade_out_easing: Default::default(),
                    rate: 1.0,
                    speed: Default::default(),
                    fx: Default::default(),
                    clip_start: plastic_core::time::Time::ZERO,
                }
            })
            .collect();
        let m4a = dir.join("master.m4a");
        let t_aud = Instant::now();
        let mastered = crate::audio::mix_and_master_to_aac(
            &segs,
            &|id| (id == "cam").then(|| wav_path.to_path_buf()),
            0..total_samples,
            sr,
            Some(-14.0),
            Some(-1.5),
            &m4a,
            &crate::cancel::Cancel::new(),
        )?;
        let aud_secs = t_aud.elapsed().as_secs_f64();
        let verified_aud = crate::loudness::loudness(&m4a, None)?;
        println!(
            "RUST_AUDIO_788S: wall={aud_secs:.2}s | mem=({:.2} LUFS, {:.2} dBTP) | ffmpeg_verified=({:.1} LUFS, {:.1} dBTP)",
            mastered.lufs, mastered.true_peak_dbtp, verified_aud.integrated_lufs, verified_aud.true_peak_dbtp
        );

        // 2. 8-segment 47,271-frame FastSegmentEncoder + mux_segments_to_mp4 benchmark
        let total_frames = 47_271u64;
        let n_segs = 8usize;
        let total_gops = total_frames.div_ceil(120);
        let cfg = FastH264Config {
            width: w,
            height: h,
            fps_num: 60,
            fps_den: 1,
            bitrate_mbps: 20,
            threads: 2,
            high_quality: true,
        };
        let t_enc = Instant::now();
        let mut ranges = Vec::new();
        let mut cur = 0u64;
        for i in 0..n_segs {
            let gops = total_gops / n_segs as u64 + u64::from((i as u64) < (total_gops % n_segs as u64));
            let end = (cur + gops * 120).min(total_frames);
            ranges.push((i, cur..end));
            cur = end;
        }
        let seg_infos: Vec<FastSegmentInfo> = std::thread::scope(|s| -> Result<Vec<FastSegmentInfo>> {
            let handles: Vec<_> = ranges
                .into_iter()
                .map(|(i, range)| {
                    let seg_path = dir.join(format!("seg_{i}.bin"));
                    let cfg = cfg.clone();
                    let cam_pool = cam_pool.clone();
                    let gfx_pool = gfx_pool.clone();
                    s.spawn(move || -> Result<FastSegmentInfo> {
                        let mut enc = FastSegmentEncoder::open(&seg_path, &cfg)?;
                        for (local_k, abs_k) in range.enumerate() {
                            if local_k % 2 == 0 {
                                let base = if abs_k < 8662 {
                                    ((abs_k as usize / 2) % cam_n) * fbytes
                                } else {
                                    ((abs_k as usize / 2) % gfx_n) * fbytes
                                };
                                let buf = if abs_k < 8662 { &cam_pool[base..base + fbytes] } else { &gfx_pool[base..base + fbytes] };
                                enc.encode_nv12(abs_k, &buf[..y_len], &buf[y_len..])?;
                            } else {
                                enc.encode_dup(abs_k)?;
                            }
                        }
                        enc.finish()
                    })
                })
                .collect();
            let mut infos = Vec::with_capacity(handles.len());
            for h in handles {
                infos.push(h.join().unwrap()?);
            }
            Ok(infos)
        })?;
        let enc_secs = t_enc.elapsed().as_secs_f64();

        let out_mp4 = dir.join("out_47k.mp4");
        let t_mux = Instant::now();
        mux_segments_to_mp4(&seg_infos, Some(&m4a), &out_mp4, w, h, 60, 1)?;
        let mux_secs = t_mux.elapsed().as_secs_f64();
        let tot_secs = enc_secs + mux_secs;
        let sz_mb = std::fs::metadata(&out_mp4)?.len() as f64 / 1e6;
        println!(
            "RUST_H264_47K: enc={enc_secs:.2}s mux(+audio+faststart)={mux_secs:.2}s TOTAL={tot_secs:.2}s ({:.0} eff fps) | size={sz_mb:.1} MB",
            total_frames as f64 / tot_secs
        );

        let probe = Command::new("ffprobe")
            .args(["-v", "warning", "-select_streams", "v:0", "-show_entries", "stream=nb_frames,r_frame_rate,avg_frame_rate,has_b_frames,color_space,color_range", "-of", "default=nw=1"])
            .arg(&out_mp4)
            .output()?;
        assert!(probe.status.success() && probe.stderr.is_empty());
        println!("FFPROBE:\n{}", String::from_utf8_lossy(&probe.stdout));

        std::fs::remove_dir_all(&dir)?;
        Ok(())
    }
}

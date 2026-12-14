use super::support::{Fixture, png_pixels, run};
use serde::Deserialize;
use std::process::Command;

pub fn write_signal(f: &Fixture) {
    // Four one-second windows: silence, two sine amplitudes, and DC.
    let out = run(Command::new("ffmpeg").args([
        "-nostdin", "-v", "error", "-f", "lavfi", "-i",
        r"aevalsrc=if(lt(t\,1)\,0\,if(lt(t\,2)\,0.5*sin(2*PI*1000*t)\,if(lt(t\,3)\,0.25*sin(2*PI*1000*t)\,0.125))):s=8000:d=4",
        "-c:a", "pcm_s16le",
    ]).arg(f.path("signal.wav")), None);
    assert!(out.status.success(), "{out:?}");
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tiles {
    pub width: usize,
    pub columns: usize,
    pub times: Vec<f64>,
}

pub fn assert_tiles(f: &Fixture, bytes: &[u8], want: &Tiles) {
    let (w, h, pixels) = png_pixels(bytes);
    let (w, h) = (w as usize, h as usize);
    let stride = pixels.len() / (w * h);
    assert_eq!(w, want.width * want.columns);
    let mut expected_frames = Vec::new();
    for (i, time) in want.times.iter().enumerate() {
        let out = run(
            Command::new("ffmpeg")
                .args(["-nostdin", "-v", "error", "-ss"])
                .arg(time.to_string())
                .arg("-i")
                .arg(f.path("clip.mp4"))
                .args(["-frames:v", "1", "-vf"])
                .arg(format!("scale={}:-2", want.width))
                .args(["-c:v", "png", "-f", "image2pipe", "-"]),
            None,
        );
        assert!(out.status.success(), "{out:?}");
        let (tw, th, expected) = png_pixels(&out.stdout);
        let (tw, th) = (tw as usize, th as usize);
        let channels = expected.len() / (tw * th);
        assert_eq!(tw, want.width);
        assert_eq!(h, th * want.times.len().div_ceil(want.columns));
        let (x, y) = ((i % want.columns) * tw, (i / want.columns) * th);
        // Each tile's time label is burned into a box in its top-left corner: 9 cells tall and
        // 6 cells per character plus a margin, with a cell of 1/98 of the tile height (at least 1 px).
        let cell = ((th as f64 / 14.0).max(7.0) / 7.0).round().max(1.0) as usize;
        let label = format!("{time:.2}s").len().min(tw.saturating_sub(cell) / (6 * cell));
        let (box_w, box_h) = (label * 6 * cell + cell, 9 * cell);
        for row in 0..th {
            for col in 0..tw {
                if label > 0 && row < box_h && col < box_w {
                    continue;
                }
                let got = ((y + row) * w + x + col) * stride;
                let reference = (row * tw + col) * channels;
                assert_eq!(
                    &pixels[got..got + 3],
                    &expected[reference..reference + 3],
                    "tile {i} at {time}s differs from source at {col},{row}"
                );
            }
        }
        expected_frames.push(expected);
    }
    assert!(
        expected_frames.windows(2).all(|pair| pair[0] != pair[1]),
        "fixture must distinguish adjacent tiles"
    );
}

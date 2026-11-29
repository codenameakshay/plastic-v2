//! `plastic transcript export`: the transcript as subtitle cues (SRT, WebVTT) or plain lines.

use anyhow::{Result, bail};
use plastic_media::whisper::{SpokenWord, group_captions};

pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// Cues of at most `max_words` words, broken at sentence ends and pauses like captions are.
pub fn cues(words: &[SpokenWord], max_words: usize) -> Result<Vec<Cue>> {
    if max_words == 0 {
        bail!("--words must be at least 1");
    }
    Ok(group_captions(words, max_words, 0.5)
        .into_iter()
        .map(|g| {
            let start = words[g.start].start;
            let end = words[g.clone()].iter().map(|w| w.end).fold(start, f64::max);
            Cue { start, end, text: words[g].iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ") }
        })
        .collect())
}

/// `HH:MM:SS<sep>mmm`, rounded to the millisecond.
pub fn timestamp(secs: f64, sep: char) -> String {
    let ms = (secs.max(0.0) * 1000.0).round() as u64;
    format!("{:02}:{:02}:{:02}{sep}{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

pub fn render(format: &str, cues: &[Cue]) -> Result<String> {
    Ok(match format {
        "srt" => cues.iter().enumerate().map(|(n, c)| format!("{}\n{} --> {}\n{}\n\n", n + 1, timestamp(c.start, ','), timestamp(c.end, ','), c.text)).collect(),
        "vtt" => format!("WEBVTT\n\n{}", cues.iter().map(|c| format!("{} --> {}\n{}\n\n", timestamp(c.start, '.'), timestamp(c.end, '.'), c.text)).collect::<String>()),
        "txt" => cues.iter().map(|c| format!("{}\n", c.text)).collect(),
        other => bail!("unknown format {other}: use srt, vtt or txt"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(text: &str, start: f64, end: f64) -> SpokenWord {
        SpokenWord { text: text.into(), start, end }
    }

    #[test]
    fn cues_run_from_first_word_start_to_last_word_end() {
        let words = [w("one", 1.0, 1.25), w("two", 1.25, 1.5), w("three", 1.5, 2.0), w("four", 2.0, 3725.5)];
        let c = cues(&words, 2).unwrap();
        assert_eq!(render("srt", &c).unwrap(), "1\n00:00:01,000 --> 00:00:01,500\none two\n\n2\n00:00:01,500 --> 01:02:05,500\nthree four\n\n");
        assert_eq!(render("vtt", &c).unwrap(), "WEBVTT\n\n00:00:01.000 --> 00:00:01.500\none two\n\n00:00:01.500 --> 01:02:05.500\nthree four\n\n");
        assert_eq!(render("txt", &c).unwrap(), "one two\nthree four\n");
        assert!(render("ass", &c).is_err() && cues(&words, 0).is_err());
    }
}

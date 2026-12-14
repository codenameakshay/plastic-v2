use serde::{Deserialize, Serialize};
use std::ops::{Add, Sub};

pub const FLICKS_PER_SEC: i64 = 705_600_000;

/// A point or span on a timeline, in flicks (1/705,600,000 s).
/// Exact for whole milliseconds, 24/25/30/50/60 fps and 48 kHz.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct Time(pub i64);

/// Reads flicks as an integer, or seconds as a string such as `"1.5s"` (rounded to the millisecond),
/// so people and agents can write times by hand.
impl<'de> Deserialize<'de> for Time {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Time, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Flicks(i64),
            Text(String),
        }
        match Raw::deserialize(d)? {
            Raw::Flicks(f) => Ok(Time(f)),
            Raw::Text(t) => {
                let secs: f64 = t.trim().strip_suffix('s').unwrap_or(t.trim()).trim().parse().map_err(serde::de::Error::custom)?;
                if !secs.is_finite() || secs.abs() > 1e9 {
                    return Err(serde::de::Error::custom(format!("time out of range: {t}")));
                }
                Ok(Time::from_secs_ms(secs))
            }
        }
    }
}

impl Time {
    pub const ZERO: Time = Time(0);

    pub fn from_millis(ms: i64) -> Time {
        Time(ms * (FLICKS_PER_SEC / 1000))
    }

    /// the reference editor stores seconds as f64 with millisecond intent; round to the nearest millisecond.
    pub fn from_secs_ms(secs: f64) -> Time {
        Time::from_millis((secs * 1000.0).round() as i64)
    }

    pub fn secs(self) -> f64 {
        self.0 as f64 / FLICKS_PER_SEC as f64
    }

    /// Converts to the nearest flick without rounding to milliseconds.
    pub fn try_from_secs(secs: f64) -> Option<Self> {
        let n = (secs * FLICKS_PER_SEC as f64).round();
        (n.is_finite() && n > i64::MIN as f64 && n < i64::MAX as f64).then_some(Self(n as i64))
    }

    /// Time of output frame `k` at `fps`. `fps` must divide FLICKS_PER_SEC.
    pub fn of_frame(k: u64, fps: u32) -> Time {
        debug_assert_eq!(FLICKS_PER_SEC % fps as i64, 0);
        Time(k as i64 * (FLICKS_PER_SEC / fps as i64))
    }

    /// The nearest frame time when it is within `tolerance` flicks, else self.
    pub fn snap_to_frame(self, fps: u32, tolerance: i64) -> Time {
        if fps == 0 || FLICKS_PER_SEC % fps as i64 != 0 {
            return self;
        }
        let (t, per) = (self.0 as i128, (FLICKS_PER_SEC / fps as i64) as i128);
        let nearest = (t + per / 2).div_euclid(per) * per;
        match i64::try_from(nearest) {
            Ok(n) if (nearest - t).abs() <= tolerance as i128 => Time(n),
            _ => self,
        }
    }

    /// Smallest frame index whose time is >= self.
    pub fn frame_ceil(self, fps: u32) -> u64 {
        let per = FLICKS_PER_SEC / fps as i64;
        (self.0.max(0) as u64).div_ceil(per as u64)
    }

    /// Frame on screen at this time: the largest frame index whose time is <= self (what an export shows).
    pub fn frame_floor(self, fps: u32) -> u64 {
        let per = FLICKS_PER_SEC / fps as i64;
        (self.0.max(0) as u64) / per as u64
    }

    /// Smallest sample index whose time is >= self.
    pub fn sample_ceil(self, rate: u32) -> u64 {
        let per = FLICKS_PER_SEC / rate as i64;
        (self.0.max(0) as u64).div_ceil(per as u64)
    }

    pub fn of_sample(n: u64, rate: u32) -> Time {
        Time(n as i64 * (FLICKS_PER_SEC / rate as i64))
    }

    /// Time of a stream timestamp `pts` in timebase `num/den`, rounded to the nearest flick.
    pub fn of_pts(pts: i64, num: u32, den: u32) -> Time {
        let n = pts as i128 * num as i128 * FLICKS_PER_SEC as i128;
        let d = den as i128;
        Time(((2 * n + d).div_euclid(2 * d)) as i64)
    }
}

impl Add for Time {
    type Output = Time;
    fn add(self, o: Time) -> Time {
        Time(self.0 + o.0)
    }
}

impl Sub for Time {
    type Output = Time;
    fn sub(self, o: Time) -> Time {
        Time(self.0 - o.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_duration_counts() {
        let end = Time::from_secs_ms(2550.818);
        assert_eq!(end.frame_ceil(60), 153_050);
        assert_eq!(Time::of_frame(153_050, 60).sample_ceil(48_000), 122_440_000);
    }

    #[test]
    fn millis_are_exact() {
        assert_eq!(Time::from_secs_ms(1.967), Time::from_millis(1967));
        assert_eq!(Time::from_secs_ms(0.1 + 0.2), Time::from_millis(300));
    }

    #[test]
    fn frames_of_a_span() {
        let (a, b) = (Time::from_secs_ms(3.067), Time::from_secs_ms(3.66));
        assert_eq!((a.frame_ceil(60), b.frame_ceil(60)), (185, 220));
        assert_eq!(Time::of_frame(60, 60), Time(FLICKS_PER_SEC));
    }

    #[test]
    fn reads_flicks_or_seconds() {
        let t: Vec<Time> = serde_json::from_str(r#"[705600000, "1.5s", " 2 ", "-0.25s"]"#).unwrap();
        assert_eq!(t, [Time(FLICKS_PER_SEC), Time::from_millis(1500), Time::from_millis(2000), Time::from_millis(-250)]);
        assert!(serde_json::from_str::<Time>(r#""soon""#).is_err());
        assert_eq!(serde_json::to_string(&Time::from_millis(1500)).unwrap(), "1058400000");
    }

    #[test]
    fn pts_conversion() {
        assert_eq!(Time::of_pts(600, 1, 600), Time(FLICKS_PER_SEC));
        assert_eq!(Time::of_pts(19, 1, 600).0, 22_344_000);
    }
}

use serde::de;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::str::FromStr;

/// A supported preview playback speed. This affects live preview playback only.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum PreviewRate {
    #[default]
    X1,
    X1_25,
    X1_5,
    X2,
}

impl PreviewRate {
    pub const ALL: [Self; 4] = [Self::X1, Self::X1_25, Self::X1_5, Self::X2];

    pub const fn quarters(self) -> u64 {
        match self {
            Self::X1 => 4,
            Self::X1_25 => 5,
            Self::X1_5 => 6,
            Self::X2 => 8,
        }
    }

    pub const fn multiplier(self) -> f64 {
        self.quarters() as f64 / 4.0
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::X1 => "1×",
            Self::X1_25 => "1.25×",
            Self::X1_5 => "1.5×",
            Self::X2 => "2×",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsePreviewRateError;

impl fmt::Display for ParsePreviewRateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("preview rate must be one of 1, 1.25, 1.5, or 2")
    }
}

impl std::error::Error for ParsePreviewRateError {}

impl FromStr for PreviewRate {
    type Err = ParsePreviewRateError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "1" => Ok(Self::X1),
            "1.25" => Ok(Self::X1_25),
            "1.5" => Ok(Self::X1_5),
            "2" => Ok(Self::X2),
            _ => Err(ParsePreviewRateError),
        }
    }
}

impl TryFrom<f64> for PreviewRate {
    type Error = ParsePreviewRateError;

    fn try_from(value: f64) -> Result<Self, Self::Error> {
        match value {
            1.0 => Ok(Self::X1),
            1.25 => Ok(Self::X1_25),
            1.5 => Ok(Self::X1_5),
            2.0 => Ok(Self::X2),
            _ => Err(ParsePreviewRateError),
        }
    }
}

impl Serialize for PreviewRate {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_f64(self.multiplier())
    }
}

impl<'de> Deserialize<'de> for PreviewRate {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Self::try_from(f64::deserialize(deserializer)?).map_err(de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::PreviewRate;
    use std::str::FromStr;

    #[test]
    fn rates_have_numeric_wire_values_and_strict_text_values() {
        let expected = [
            (PreviewRate::X1, 1.0, "1×", "1"),
            (PreviewRate::X1_25, 1.25, "1.25×", "1.25"),
            (PreviewRate::X1_5, 1.5, "1.5×", "1.5"),
            (PreviewRate::X2, 2.0, "2×", "2"),
        ];
        assert_eq!(PreviewRate::default(), PreviewRate::X1);
        assert_eq!(PreviewRate::ALL, expected.map(|(rate, _, _, _)| rate));
        for (rate, multiplier, label, text) in expected {
            assert_eq!(rate.multiplier(), multiplier);
            assert_eq!(rate.label(), label);
            assert_eq!(PreviewRate::from_str(text), Ok(rate));
            assert_eq!(serde_json::to_value(rate).unwrap(), serde_json::json!(multiplier));
            assert_eq!(serde_json::from_value::<PreviewRate>(serde_json::json!(multiplier)).unwrap(), rate);
        }
        for text in ["", " 1", "1 ", "1.0", "1.50", "0.5", "3"] {
            assert!(PreviewRate::from_str(text).is_err(), "accepted {text:?}");
        }
        for value in [serde_json::json!("1.5"), serde_json::json!(1.1), serde_json::json!(0)] {
            assert!(serde_json::from_value::<PreviewRate>(value).is_err());
        }
    }
}

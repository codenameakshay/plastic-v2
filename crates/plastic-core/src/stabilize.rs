use serde::{Deserialize, Serialize};

/// The temporal behavior used to stabilize a video clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StabilizeMode {
    Lock,
    Smooth,
}

/// How stabilization chooses its framing zoom.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StabilizeZoom {
    /// The smallest zoom that hides the edges, capped at `maxZoom`.
    Auto,
    /// Always `maxZoom`, whatever the correction needs.
    Manual,
}

/// The camera motion stabilization removes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StabilizeModel {
    #[default]
    Similarity,
    Perspective,
}

/// Stabilization settings authored for a video clip.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Stabilize {
    #[serde(default = "default_mode")]
    pub mode: StabilizeMode,
    #[serde(default = "default_strength", serialize_with = "short")]
    pub strength: f32,
    #[serde(default = "default_zoom")]
    pub zoom: StabilizeZoom,
    #[serde(default = "default_max_zoom", skip_serializing_if = "is_default_max_zoom", serialize_with = "short")]
    pub max_zoom: f32,
    #[serde(default, skip_serializing_if = "is_similarity")]
    pub model: StabilizeModel,
    /// Sensor readout time as a fraction of a frame; None leaves rolling shutter alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rolling_shutter: Option<f64>,
}

impl Default for Stabilize {
    fn default() -> Self {
        Self {
            mode: StabilizeMode::Lock,
            strength: 1.0,
            zoom: StabilizeZoom::Auto,
            max_zoom: 1.25,
            model: StabilizeModel::Similarity,
            rolling_shutter: None,
        }
    }
}

impl Stabilize {
    /// Returns an error when a setting is outside the supported range.
    pub fn validate(&self) -> Result<(), &'static str> {
        if !self.strength.is_finite() || !(0.0..=1.0).contains(&self.strength) {
            return Err("stabilize strength must be finite and between 0 and 1");
        }
        if !self.max_zoom.is_finite() || !(1.0..=4.0).contains(&self.max_zoom) {
            return Err("stabilize maxZoom must be finite and between 1 and 4");
        }
        if self.rolling_shutter.is_some_and(|r| !(0.0..=1.0).contains(&r)) {
            return Err("stabilize rollingShutter must be between 0 and 1");
        }
        Ok(())
    }
}

/// Writes the shortest decimal that reads back as the same `f32`, so JSON values and the
/// TSX projection (which goes through `serde_json::Value`) show `0.9`, not `0.8999999761581421`.
/// Falls back to the exact `f32` widening when the decimal would round to another `f32` through `f64`.
fn short<S: serde::Serializer>(value: &f32, serializer: S) -> Result<S::Ok, S::Error> {
    let short: f64 = value.to_string().parse().unwrap_or(f64::NAN);
    serializer.serialize_f64(if short as f32 == *value { short } else { f64::from(*value) })
}

fn default_mode() -> StabilizeMode { StabilizeMode::Lock }
fn default_strength() -> f32 { 1.0 }
fn default_zoom() -> StabilizeZoom { StabilizeZoom::Auto }
fn default_max_zoom() -> f32 { 1.25 }
fn is_default_max_zoom(value: &f32) -> bool { *value == 1.25 }
fn is_similarity(value: &StabilizeModel) -> bool { *value == StabilizeModel::Similarity }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_camel_case_json_are_stable() {
        let defaults = Stabilize::default();
        assert_eq!(defaults, Stabilize {
            mode: StabilizeMode::Lock,
            strength: 1.0,
            zoom: StabilizeZoom::Auto,
            max_zoom: 1.25,
            model: StabilizeModel::Similarity,
            rolling_shutter: None,
        });
        assert_eq!(serde_json::to_value(defaults).unwrap(), serde_json::json!({
            "mode": "lock", "strength": 1.0, "zoom": "auto"
        }));
        let decoded: Stabilize = serde_json::from_value(serde_json::json!({
            "mode": "smooth", "strength": 0.75, "zoom": "auto", "maxZoom": 2.0
        })).unwrap();
        assert_eq!(decoded.mode, StabilizeMode::Smooth);
        assert_eq!(decoded.max_zoom, 2.0);
        let manual: Stabilize = serde_json::from_value(serde_json::json!({"zoom": "manual", "maxZoom": 1.5})).unwrap();
        assert_eq!(manual.zoom, StabilizeZoom::Manual);
        assert_eq!(serde_json::to_value(manual).unwrap()["zoom"], "manual");
        let edited = Stabilize { strength: 0.9, max_zoom: 1.3, ..Default::default() };
        let value = serde_json::to_value(edited).unwrap();
        assert_eq!(value, serde_json::json!({"mode": "lock", "strength": 0.9, "zoom": "auto", "maxZoom": 1.3}));
        assert_eq!(serde_json::from_value::<Stabilize>(value).unwrap(), edited);
    }

    #[test]
    fn short_decimals_read_back_as_the_same_f32() {
        // 7.038531e-26 is the one f32 in 0..=4 whose shortest decimal rounds to another f32 through f64.
        for strength in [0.9, 0.05, 1.0, 0.0, 7.038_531e-26, f32::from_bits(1)] {
            let edited = Stabilize { strength, ..Default::default() };
            let text = serde_json::to_string(&edited).unwrap();
            assert_eq!(serde_json::from_str::<Stabilize>(&text).unwrap().strength.to_bits(), strength.to_bits(), "{text}");
            let value = serde_json::to_value(edited).unwrap();
            assert_eq!(serde_json::from_value::<Stabilize>(value).unwrap().strength.to_bits(), strength.to_bits());
        }
    }

    #[test]
    fn rejects_non_finite_or_out_of_range_values() {
        for strength in [f32::NAN, f32::INFINITY, -0.01, 1.01] {
            assert!(Stabilize { strength, ..Default::default() }.validate().is_err());
        }
        for max_zoom in [f32::NAN, f32::INFINITY, 0.99, 4.01] {
            assert!(Stabilize { max_zoom, ..Default::default() }.validate().is_err());
        }
        assert!(Stabilize::default().validate().is_ok());
    }
}

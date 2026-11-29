//! Pro-effect render hooks. Each step module owns a fixed slice of the `Fx` uniform
//! (binding 6), one WGSL fragment appended to shader.wgsl, and a `pack` function.
use plastic_core::model::{Item, Look, Project};
use plastic_core::time::Time;
use std::sync::Arc;

pub mod faces;
pub mod filters;
pub mod geometry;
pub mod input;
pub mod key;
pub mod mask;
pub mod pin;
pub mod retime;
pub mod secondary;
pub mod style;

/// vec4 count of the `Fx` uniform.
pub const SLOTS: usize = 48;

/// What a pack function sees of one layer.
pub struct Layer<'a> {
    pub project: &'a Project,
    pub item: &'a Item,
    /// The authored look, before keyframes and transitions.
    pub look: &'a Look,
    pub local: Time,
    pub canvas: (u32, u32),
}

/// One layer's pro-effect state for the compositor.
#[derive(Debug, Clone, PartialEq)]
pub struct Prepared {
    pub uniform: [[f32; 4]; SLOTS],
    /// The secondary grade's LUT (binding 7), keyed by content like the primary LUT.
    pub lut2: Option<(u64, Arc<Vec<f32>>)>,
    /// g and h of the source homography's third row; zero keeps the affine sample.
    pub perspective: [f32; 2],
    /// Replaces `look.transform` x and y, in design pixels.
    pub position: Option<[f32; 2]>,
    /// Sample filters read mip levels of the source texture.
    pub mips: bool,
}

impl Default for Prepared {
    fn default() -> Self {
        Prepared { uniform: [[0.0; 4]; SLOTS], lut2: None, perspective: [0.0; 2], position: None, mips: false }
    }
}

impl Prepared {
    pub fn needs_mips(&self) -> bool {
        self.mips
    }
}

type Pack = fn(&Layer<'_>, &mut Prepared);

/// Pack order follows the fragment order in shader.wgsl.
const PACKS: [Pack; 10] = [
    geometry::pack, filters::pack, faces::pack, input::pack, key::pack,
    secondary::pack, mask::pack, style::pack, pin::pack, retime::pack,
];

/// Every step module's WGSL, appended to shader.wgsl.
pub fn wgsl() -> String {
    [geometry::WGSL, filters::WGSL, faces::WGSL, input::WGSL, key::WGSL,
        secondary::WGSL, mask::WGSL, style::WGSL, pin::WGSL, retime::WGSL].concat()
}

/// A layer's packed effects, or None when it uses none and keeps the plain render path.
pub fn prepare(layer: &Layer<'_>) -> Option<Prepared> {
    let mut out = Prepared::default();
    for pack in PACKS {
        pack(layer, &mut out);
    }
    (out != Prepared::default()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_slices_tile_the_uniform_without_overlap() {
        let mut slices = [input::SLOTS, key::SLOTS, mask::SLOTS, secondary::SLOTS, filters::SLOTS,
            geometry::SLOTS, style::SLOTS, faces::SLOTS, pin::SLOTS, retime::SLOTS];
        slices.sort_by_key(|s| s.start);
        assert_eq!(slices[0].start, 0);
        assert!(slices.windows(2).all(|w| w[0].end == w[1].start), "{slices:?}");
        assert_eq!(slices[9].end, 44);
        assert!(slices[9].end <= SLOTS);
    }

    #[test]
    fn plain_layers_prepare_nothing_and_every_called_hook_is_defined() {
        let project: Project = serde_json::from_value(serde_json::json!({
            "id": "p", "name": "P", "canvas": {"width": 64, "height": 36, "fps": 30, "sample_rate": 48000},
            "media": {}, "tracks": []
        })).unwrap();
        let item: Item = serde_json::from_value(serde_json::json!({
            "id": "t", "name": "t", "start": 0, "end": 1000, "type": "text", "text": "x", "style": {}, "look": Look::default()
        })).unwrap();
        let look = Look::default();
        assert_eq!(prepare(&Layer { project: &project, item: &item, look: &look, local: Time::ZERO, canvas: (64, 36) }), None);
        let source = format!("{}{}", include_str!("../shader.wgsl"), wgsl());
        for hook in ["fx_vertex", "fx_lens", "fx_filters", "fx_faces", "fx_input", "fx_key", "fx_deflicker", "fx_secondary", "fx_mask", "fx_style"] {
            assert!(source.contains(&format!("fn {hook}(")), "{hook} not defined");
            assert!(include_str!("../shader.wgsl").contains(&format!("{hook}(")), "{hook} not called");
        }
    }
}

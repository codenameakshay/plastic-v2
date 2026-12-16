//! Direct re-exports bridging `plastic-render` to Track A (`plastic_media::code`)
//! and Track B (`plastic_media::{audio, fast_h264}`).

use std::path::Path;

pub use plastic_media::audio::{MasteredAudio, mix_and_master_to_aac};
pub use plastic_media::code::{
    AtlasLayerDraw, FastAssetSpec, FastClipSpec, FastCodeExportPlan, FastCodeExportRequest,
    FastCodeFrame, FastFrameJob, VideoHole, png_dimensions, run_fast_code_export,
    run_fast_code_export_streaming,
};
pub use plastic_media::fast_h264::{
    FastH264Config, FastSegmentEncoder, FastSegmentInfo, is_available as fast_h264_is_available,
    mux_segments_to_mp4,
};

/// Checks whether `tools/code-render/fast-export.mjs` is available in `repo_root`.
pub fn fast_code_export_available(repo_root: &Path) -> bool {
    repo_root.join("tools/code-render/fast-export.mjs").is_file()
}

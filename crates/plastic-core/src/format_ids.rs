//! Identifiers fixed by the third-party bundle format that `plastic import` reads.
//! They must match that editor's files byte for byte, so this is the one place they appear.
//! The Node tools keep the same values in tools/format-ids.mjs.

/// `format` field of a bundle's project.json.
pub const BUNDLE_FORMAT: &str = "cardboard-project";
/// Extension used by the reference editor's project packages.
pub const BUNDLE_EXT: &str = ".cardboard";
/// Historical GUI reference capture name retained for parity fixture fallback.
pub const LEGACY_GUI_REFERENCE: &str = "cardboard-now.png";
/// Media URI scheme used inside bundles.
pub const MEDIA_SCHEME: &str = "cardboard-media://";
/// Revision header that editor writes at the top of timeline.tsx.
pub const REV_HEADER: &str = "// cardboard:rev";
/// That editor's project library, relative to $HOME. Plastic never writes inside it.
pub const LIBRARY_DIR: [&str; 2] = ["Movies", "Cardboard"];
/// That editor's command-line docs, read for reference shader presets.
pub const APP_CLI: &str = "/Applications/Cardboard.app/Contents/Resources/cli/bin/cardboard";

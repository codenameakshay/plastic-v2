// Identifiers fixed by the third-party bundle format that `plastic import` reads.
// They must match that editor's files byte for byte, so this is the one place they appear.
// The Rust side keeps the same values in crates/plastic-core/src/format_ids.rs.
// The source app's name, used only to compare parity evidence quotes with its files.
export const APP_NAME = "Cardboard";
export const BUNDLE_FORMAT = "cardboard-project";
export const BUNDLE_EXT = ".cardboard";
export const LEGACY_GUI_REFERENCE = "cardboard-now.png";
export const LIBRARY_DIR = "Movies/Cardboard/accounts";
export const APP_RESOURCES = "/Applications/Cardboard.app/Contents/Resources";
// That editor's command name, as it appears in its help text and old crawl file names.
export const APP_CLI_NAME = "cb";
export const APP_CLI = "cli/bin/cardboard";
export const APP_CLI_BUNDLE = "cli/cardboard.mjs";
// Graphics written for that editor import its runtime packages from this scope; plastic's own scope is @plastic.
export const LEGACY_SCOPE = "@cardboard";

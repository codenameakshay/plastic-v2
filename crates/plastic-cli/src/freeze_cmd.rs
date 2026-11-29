//! Freeze frames: `plastic freeze`.
use crate::library;
use anyhow::Result;
use serde_json::Value;
use std::path::PathBuf;

#[derive(clap::Args)]
pub(crate) struct Args {
    #[arg(value_parser = library::resolve_project)] project: PathBuf,
    item: String,
    /// Timeline second of the frame to hold.
    #[arg(long)]
    at: f64,
    /// Seconds to hold it; the clip keeps its length.
    #[arg(long)]
    hold: f64,
}

pub(crate) fn run(args: Args) -> Result<Value> {
    crate::retime_cmd::edit(&args.project, &args.item, crate::retime_cmd::Change {
        ramp: None, freeze: Some((args.at, args.hold)), interpolation: None,
    })
}

use anyhow::Result;
use clap::Parser;
use std::path::PathBuf;

#[path = "../../../../crates/plastic-cli/src/parity.rs"]
mod parity;

#[derive(Parser)]
#[command(name = "plastic")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(clap::Subcommand)]
enum Cmd {
    Parity {
        #[arg(long)]
        area: Option<String>,
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        report: Option<PathBuf>,
        #[command(flatten)]
        mode: parity::RunModeArgs,
        #[arg(long, value_name = "N", conflicts_with = "from_report")]
        jobs: Option<std::num::NonZeroUsize>,
        #[arg(long = "skip-kind", value_enum, conflicts_with = "from_report")]
        skip_kinds: Vec<parity::VerifierKind>,
        /// Write the full parity heatmap as SVG.
        #[arg(long, conflicts_with_all = ["area", "id"])]
        svg: Option<PathBuf>,
        /// Refresh the parity block in a README.
        #[arg(long, conflicts_with_all = ["area", "id"])]
        readme: Option<PathBuf>,
        /// Use a complete JSON report without rerunning any verifiers.
        #[arg(long, conflicts_with_all = ["area", "id", "report"])]
        from_report: Option<PathBuf>,
        #[command(flatten)]
        ledger: parity::LedgerPublishArgs,
    },
}

fn main() -> Result<()> {
    let Cmd::Parity {
        area,
        id,
        json,
        report,
        mode,
        jobs,
        skip_kinds,
        svg,
        readme,
        from_report,
        ledger,
    } = Cli::parse().cmd;
    let result = parity::run(
        area.as_deref(),
        id.as_deref(),
        report.as_deref(),
        parity::VerifierOptions {
            jobs,
            skip_kinds: &skip_kinds,
            mode: mode.into(),
        },
        parity::HeatmapOptions {
            svg: svg.as_deref(),
            readme: readme.as_deref(),
            from_report: from_report.as_deref(),
            from_ledger: ledger.from_ledger,
            last_full_run: ledger.last_full_run.as_deref(),
        },
    )?;
    if json {
        println!("{}", serde_json::to_string(&result)?);
    } else {
        println!("{}", serde_json::to_string_pretty(&result)?);
    }
    Ok(())
}

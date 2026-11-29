# CLI integration handoff

The implementation worker does not own
`crates/plastic-cli/src/main.rs`. Make these changes there:

```rust
mod parity;
```

Add this variant to `enum Cmd`:

```rust
    /// Run the Parity verifiers and write a ledger report.
    Parity {
        #[arg(long)]
        area: Option<String>,
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        report: Option<PathBuf>,
        /// Write the full parity heatmap as SVG.
        #[arg(long, conflicts_with_all = ["area", "id"])]
        svg: Option<PathBuf>,
        /// Refresh the parity block in a status file (default home: parity/STATUS.md).
        #[arg(long, conflicts_with_all = ["area", "id"])]
        readme: Option<PathBuf>,
        /// Use a complete JSON report without rerunning any verifiers.
        #[arg(long, conflicts_with_all = ["area", "id", "report"])]
        from_report: Option<PathBuf>,
    },
```

Add this arm to the `run` match:

```rust
        Cmd::Parity { area, id, report, svg, readme, from_report } => parity::run(
            area.as_deref(),
            id.as_deref(),
            report.as_deref(),
            parity::HeatmapOptions {
                svg: svg.as_deref(),
                readme: readme.as_deref(),
                from_report: from_report.as_deref(),
            },
        ),
```

Use the existing global `--json` flag. Until the owner integrates those
lines, the standalone harness compiles and dispatches the same module.
From the parity checkout:

```sh
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
taskpolicy -b nice -n 10 cargo test --release -j 6 --locked --offline \
  --manifest-path parity/tools/harness/Cargo.toml --target-dir target
taskpolicy -b nice -n 10 cargo clippy --release -j 6 --locked --offline \
  --manifest-path parity/tools/harness/Cargo.toml --target-dir target --all-targets -- -D warnings
taskpolicy -b nice -n 10 cargo run --release -j 6 --locked --offline \
  --manifest-path parity/tools/harness/Cargo.toml --target-dir target \
  -- parity --json
```

The harness and the product use the same module and tests. The product
binary still needs its own post-integration `plastic parity --json`
smoke test. Also run `plastic parity --from-report parity/REPORT.json
--svg docs/parity.svg --readme parity/STATUS.md` and compare the SVG and status file
with the harness output from the same report.
To check the published artifacts against a fresh full report without
writing to the checkout, run:

```sh
sh parity/tools/check-published-heatmap.sh parity/REPORT.json
```

The runner uses installed tools and cached Cargo dependencies. Verifiers
must not need a hosted service. Local network fixtures are allowed.

Cargo verifiers use `target/parity`. A full run copies the release CLI and
editor to a private temporary directory. GUI verifiers use these copies.
Later runs check the current release binaries before they reuse GUI proof.
If parity reports changed proof inputs, rerun with
`PLASTIC_PARITY_DEBUG_INPUTS=1` to print each changed path to stderr.

## GUI-proof handoff

A verifier ID of `gui-proof:STEP` runs
`python3 tools/gui-proof/run.py --only STEP`. Declare `--only` with
`parser.add_argument("--only", ...)` on one line in `run.py`. Run
only the named step. Print `PASS STEP: details` to stdout and exit zero
only after that step passes. Without the option declaration, the runner
records the verifier as not runnable and does not launch the script.

## Repeat the static inventory

Install the existing `tools/code-render` dependencies. Run these
commands from the checkout, replacing `CRAWL_DIR` with the directory
containing the supplied `app-commands.txt` and `app-mcp.txt`. Use a fresh
scratch output directory when comparing a new extraction with the
committed ledger. Review the differences before replacing ledger files.

```sh
resources="The reference app's resources"
asar=".local/ref/bundle-asar"
accounts="$HOME/<LIBRARY_DIR from tools/format-ids.mjs>"
audit_output=".local/ref/parity-repro"
(cd tools/code-render && npm ci --no-audit --no-fund)
npx --yes @electron/asar extract "$resources/app.asar" "$asar"
node parity/tools/inventory-cli-docs.mjs "$resources" "$CRAWL_DIR" "$audit_output"
node parity/tools/inventory-tsx.mjs "$resources" "$asar" "$accounts" "$audit_output"
node parity/tools/extract-editor.mjs "$asar" "$audit_output"
node parity/tools/inventory-recipes.mjs "$resources" "$accounts" "$audit_output"
node parity/tools/audit-evidence.mjs "$resources" "$asar" "$accounts" "$CRAWL_DIR" "$audit_output" b9f0ce8
```

The audit checks every evidence reference and prints a reproducible
30-obligation sample. Change the last argument to choose a different
sample seed.

Remove the extracted ASAR when the audit is complete. Do not copy
Reference editor code, project files, or the raw crawl into the repository.

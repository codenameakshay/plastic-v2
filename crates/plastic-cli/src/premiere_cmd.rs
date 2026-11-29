use anyhow::{Context, Result, ensure};
use clap::Args;
use serde_json::{Value, json};
use std::path::PathBuf;

#[derive(Args)]
pub struct PremiereArgs {
    pub input: PathBuf,
    #[arg(long)]
    pub sequence: Option<String>,
    #[arg(short, long)]
    pub out: Option<PathBuf>,
}

pub fn run(args: PremiereArgs) -> Result<Value> {
    let imported = plastic_core::premiere::read(&args.input, args.sequence.as_deref())?;
    let path = match args.out {
        Some(out) => out,
        None => {
            let stem = args
                .input
                .file_stem()
                .context("missing Premiere project filename")?;
            crate::library::library_root(None)
                .join(stem)
                .with_extension("plastic")
        }
    };
    ensure!(
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("plastic")),
        "output must be a .plastic bundle"
    );
    imported.project.save_new(&path)?;
    Ok(json!({
        "project": path, "name": imported.project.name, "sequence": imported.sequence_id,
        "items": imported.project.item_count(), "issues": imported.issues,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_writes_new_bundle_for_requested_sequence() {
        let temp = crate::TempDir::new().unwrap();
        let input = temp.0.join("clip.prproj");
        std::fs::write(&input, include_bytes!("../tests/fixtures/premiere-two-sequences.xml")).unwrap();
        let output = temp.0.join("new.plastic");
        let args = || PremiereArgs {
            input: input.clone(),
            sequence: Some("Two".into()),
            out: Some(output.clone()),
        };
        let report = crate::run(crate::Cmd::Project {
            cmd: crate::agent_cli::ProjectCmd::ImportPremiere(args()),
        })
        .unwrap();
        assert_eq!(report["sequence"], "b");
        assert_eq!(
            plastic_core::model::Project::load(&output).unwrap().name,
            "Two"
        );
        assert!(run(args()).is_err());
    }

    #[test]
    fn mcp_imports_the_selected_sequence() {
        let temp = crate::TempDir::new().unwrap();
        let input = temp.0.join("clip.prproj");
        let original = include_bytes!("../tests/fixtures/premiere-two-sequences.xml");
        std::fs::write(&input, original).unwrap();
        let output = temp.0.join("mcp.plastic");
        let request = json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "import_premiere", "arguments": {
                "file": input, "sequence": "a", "out": output
            } }
        }).to_string();
        let mut reply = Vec::new();
        crate::mcp::serve_io(request.as_bytes(), &mut reply).unwrap();
        let response = serde_json::from_slice::<Value>(&reply).unwrap();
        let result = &response["result"];
        assert_eq!(result["isError"], false, "{result}");
        let report = serde_json::from_str::<Value>(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(report["sequence"], "a");
        assert_eq!(plastic_core::model::Project::load(&output).unwrap().name, "One");
        assert_eq!(std::fs::read(input).unwrap(), original.as_slice());
    }
}

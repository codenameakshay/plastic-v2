use serde_json::{Value, json};
use std::{fs, os::unix::fs::symlink, path::PathBuf, process::Command};

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("remove private benchmark fixture");
    }
}

#[test]
fn r1_render_benchmark_dry_run_never_launches_an_editor_or_creates_output() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    // Tests run in parallel threads; the counter keeps same-nanosecond fixtures apart.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = format!("r1-render-bench-{}-{n}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos());
    let path = std::env::temp_dir().join(&name);
    fs::create_dir(&path).unwrap();
    let scratch = Scratch(path);
    let fixture = scratch.0.join("fixture.plastic");
    fs::create_dir(&fixture).unwrap();
    let home = scratch.0.join("home");
    let library = scratch.0.join("library");
    fs::create_dir(&home).unwrap();
    fs::create_dir(&library).unwrap();
    fs::write(fixture.join("project.json"), b"fixture marker").unwrap();
    let store = scratch.0.join("private-store");
    fs::create_dir(&store).unwrap();
    let resolved_store = store.canonicalize().unwrap();
    symlink(&store, scratch.0.join(".local")).unwrap();
    let helper = scratch.0.join("tools/gui-proof/r1_render_idle_benchmark.py");
    fs::create_dir_all(helper.parent().unwrap()).unwrap();
    fs::copy(repo_root.join("tools/gui-proof/r1_render_idle_benchmark.py"), &helper).unwrap();
    let output_parent = scratch.0.join(".local/proofs/ui-8").join(format!("{name}-missing-parent"));
    let out = output_parent.join(&name);
    let resolved_out = resolved_store.join("proofs/ui-8").join(format!("{name}-missing-parent")).join(&name);
    let call = |output: &PathBuf| {
        Command::new("python3").arg(&helper)
            .args(["--dry-run", "--fixture"]).arg(&fixture).arg("--out").arg(output)
            .env("HOME", &home).env("PLASTIC_LIBRARY", &library)
            .env("PLASTIC_PROOF_BIN_DIR", scratch.0.join("does-not-exist"))
            .output().unwrap()
    };
    let result = call(&out);
    assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
    let plan: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(plan["dry_run"], true);
    assert_eq!(plan["minimum_hid_idle_seconds"], 600);
    assert_eq!(plan["minimum_cpu_idle_percent"], 90.0);
    assert_eq!(plan["command"].as_array().unwrap()[2..], [json!(resolved_out), json!("--bench")]);
    assert_eq!(plan["receipt"], json!(resolved_out.join("bench.json")));
    assert!(!out.exists(), "dry run created its output directory");
    assert!(!output_parent.exists(), "dry run created missing proof parents");
    assert!(!store.join("proofs").exists(), "dry run created the proof tree");
    assert_eq!(fs::read(fixture.join("project.json")).unwrap(), b"fixture marker");
    let refused = call(&scratch.0.join("outside-proof-root"));
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("inside .local/proofs/ui-8"));
}

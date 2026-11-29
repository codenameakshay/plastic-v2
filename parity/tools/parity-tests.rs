use super::*;

fn evaluate(root: &Path, area: Option<&str>, id: Option<&str>) -> Result<Report> {
    super::evaluate(root, area, id, VerifierOptions::default(), VERIFIER_TIMEOUT)
        .map(|(report, _)| report)
}

fn run_in(
    root: &Path,
    area: Option<&str>,
    id: Option<&str>,
    report: Option<&Path>,
    heatmap: HeatmapOptions<'_>,
) -> Result<Value> {
    super::run_in(root, area, id, report, VerifierOptions::default(), heatmap)
}

fn jobs(n: usize) -> VerifierOptions<'static> {
    VerifierOptions {
        jobs: NonZeroUsize::new(n),
        ..VerifierOptions::default()
    }
}

fn run_verifier(root: &Path, id: &str, cmd: Option<&str>, timeout: Duration) -> Receipt {
    let binaries = gui_step(id).map(|_| freeze_gui_binaries(root).unwrap());
    let frozen = binaries.as_ref().map(|dir| dir.path.as_path());
    super::run_verifier(root, frozen, id, cmd, timeout, false)
}

fn run_verifiers(
    root: &Path,
    specs: &Specs<'_>,
    options: VerifierOptions<'_>,
    timeout: Duration,
) -> BTreeMap<String, Receipt> {
    let binaries = specs
        .keys()
        .any(|id| gui_step(id).is_some())
        .then(|| freeze_gui_binaries(root).unwrap());
    let frozen = binaries.as_ref().map(|dir| dir.path.as_path());
    super::run_verifiers(root, frozen, specs, options, timeout)
}

fn entry(status: Status, verifiers: &[&str]) -> Obligation {
    Obligation {
        id: "cli.media.grab".into(),
        area: "cli".into(),
        title: "Grab frames".into(),
        reference_evidence: vec![
            serde_json::json!({"kind":"flag","ref":"app media grab --help","quote":"--fps <n>"}),
        ],
        plastic_owner: "plastic media grab".into(),
        verifiers: verifiers
            .iter()
            .map(|id| Verifier {
                kind: "contract".into(),
                id: (*id).into(),
                cmd: None,
            })
            .collect(),
        status,
        notes: String::new(),
    }
}

#[test]
fn schema_rejects_unknown_fields_and_malformed_nested_evidence() {
    let schema = read_json(&checkout().join("parity/schema.json")).unwrap();
    let data = serde_json::json!([entry(Status::Open, &[])]);
    check_schema(&schema, &data, "fixture").unwrap();
    for (field, value, expected) in [
        (
            "plasticOwmer",
            Value::Bool(true),
            "unexpected property plasticOwmer",
        ),
        ("status", Value::String("finished".into()), "invalid value"),
        ("reference_evidence", serde_json::json!([]), "minItems 1"),
        (
            "verifiers",
            serde_json::json!([{"kind":"unit","id":7}]),
            "verifiers[0].id: expected string",
        ),
    ] {
        let mut invalid = data.clone();
        invalid[0][field] = value;
        let error = check_schema(&schema, &invalid, "fixture")
            .unwrap_err()
            .to_string();
        assert!(error.replace('"', "").contains(expected), "{error}");
    }
}

#[test]
fn verified_claim_requires_every_test_to_pass() {
    let item = entry(Status::Verified, &["first", "second"]);
    let mut results = BTreeMap::new();
    assert_eq!(effective(&item, &results), Status::Open);
    for outcome in [
        Outcome::Passed,
        Outcome::Failed,
        Outcome::NotRunnable,
        Outcome::Skipped,
        Outcome::StaleGui,
    ] {
        results.insert("first".into(), Receipt::new(outcome, ""));
        assert_eq!(effective(&item, &results), Status::Open);
        results.insert("second".into(), Receipt::new(Outcome::Passed, ""));
        assert_eq!(
            effective(&item, &results),
            if outcome == Outcome::Passed {
                Status::Verified
            } else {
                Status::Open
            }
        );
        results.remove("second");
    }
    assert_eq!(
        effective(&entry(Status::Verified, &[]), &results),
        Status::Open
    );
    assert_eq!(
        effective(&entry(Status::Excluded, &[]), &results),
        Status::Excluded
    );
}

// The harness and the eventual CLI module compile with different manifests.
fn checkout() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find(|path| path.join("parity/schema.json").is_file())
        .unwrap()
        .to_owned()
}

fn cargo_fixture() -> Scratch {
    let root = scratch();
    fs::write(root.0.join(".parity-test-cargo-fixture"), "").unwrap();
    fs::create_dir(root.0.join("src")).unwrap();
    fs::create_dir(root.0.join("tests")).unwrap();
    fs::write(root.0.join("src/lib.rs"), "").unwrap();
    fs::write(
        root.0.join("Cargo.toml"),
        "[workspace]\n\n[package]\nname = \"parity-fixture\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    fs::write(
        root.0.join("Cargo.lock"),
        "version = 4\n\n[[package]]\nname = \"parity-fixture\"\nversion = \"0.0.0\"\n",
    )
    .unwrap();
    root
}

// Pin renderer inputs for synthetic receipt tests without changing process
// environment variables while other tests run.
fn isolated_receipt_test(name: &str) -> bool {
    const MARKER: &str = "PLASTIC_ISOLATED_RECEIPT_TEST";
    if std::env::var(MARKER).as_deref() == Ok(name) {
        return true;
    }
    let scratch = scratch();
    let browser = scratch.0.join("fixture-chromium");
    fs::write(
        &browser,
        b"isolated browser identity, not launched by the fixture",
    )
    .unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("parity::tests::{name}"), "--nocapture"])
        .env(MARKER, name)
        .env("PLASTIC_CHROME", browser)
        .env_remove("PLASTIC_HOME")
        .env_remove("ESBUILD_BINARY_PATH")
        .env_remove("PLASTIC_TEST_SIDECAR")
        .env_remove("NODE_OPTIONS")
        .env_remove("NODE_PATH")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{name}: {stdout}\n{stderr}"
    );
    false
}

const FIXTURE_TIMEOUT: Duration = Duration::from_secs(10);

#[test]
fn grouped_cargo_keeps_exact_results_for_each_test() {
    let root = cargo_fixture();
    fs::write(
        root.0.join("tests/group.rs"),
        r#"
#[test] fn first_pass() {
    std::fs::write("first-pid", std::process::id().to_string()).unwrap();
}
#[test] fn second_pass() {
    std::fs::write("second-pid", std::process::id().to_string()).unwrap();
}
#[test] fn fails() { panic!("fixture failure"); }
#[test] #[ignore = "fixture"] fn ignored_test() {}
#[test] fn first_pass_suffix() {
    std::fs::write("non-exact", "").unwrap();
}
"#,
    )
    .unwrap();
    let cases = [
        ("first_pass", "passed", "Test ran and passed", "verified"),
        ("second_pass", "passed", "Test ran and passed", "verified"),
        (
            "first_pas",
            "failed",
            "No matching test reported a pass",
            "partial",
        ),
        (
            "ignored_test",
            "failed",
            "Matching Cargo test was ignored",
            "partial",
        ),
        (
            "fails",
            "failed",
            "Verifier exited with exit status: 101",
            "partial",
        ),
    ];
    let verifier = |name: &str| format!("cargo:parity-fixture::group::{name}");
    write_test_ledger(&root.0, cases.iter().map(|(name, ..)| vec![verifier(name)]));
    let report = run_in(&root.0, None, None, None, HeatmapOptions::default()).unwrap();
    for (index, (name, outcome, detail, status)) in cases.into_iter().enumerate() {
        assert_eq!(
            report["verifiers"][verifier(name)],
            serde_json::json!({
                "outcome": outcome, "detail": detail, "execution": "ran", "receipt_age_seconds": 0
            })
        );
        assert_eq!(report["items"][index]["effective_status"], status);
        assert_eq!(
            report["items"][index]["needs_reproof"].as_bool(),
            (outcome == "failed").then_some(true),
        );
    }
    let first = fs::read_to_string(root.0.join("first-pid")).unwrap();
    assert!(first.parse::<u32>().unwrap() > 0);
    assert_eq!(
        first,
        fs::read_to_string(root.0.join("second-pid")).unwrap()
    );
    assert!(!root.0.join("non-exact").exists());
}

#[test]
fn cargo_keeps_completed_batches_when_a_later_batch_exits_early() {
    let root = cargo_fixture();
    let mut source = String::new();
    let mut ids = Vec::new();
    for i in 0..CARGO_BATCH_SIZE {
        writeln!(source, "#[test] fn passes_{i}() {{}}").unwrap();
        ids.push(format!("cargo:parity-fixture::batch::passes_{i}"));
    }
    source.push_str("#[test] fn z_exits_early() { std::process::exit(2); }\n");
    let broken = "cargo:parity-fixture::batch::z_exits_early";
    fs::write(root.0.join("tests/batch.rs"), source).unwrap();
    write_test_ledger(
        &root.0,
        ids.iter()
            .map(|id| vec![id.clone()])
            .chain([vec![broken.into()]]),
    );

    let report = super::run_in(
        &root.0,
        None,
        None,
        None,
        jobs(1),
        HeatmapOptions::default(),
    )
    .unwrap();
    for id in ids {
        let receipt = &report["verifiers"][&id];
        assert_eq!(receipt["outcome"], "passed", "{id}: {receipt}");
    }
    assert_eq!(report["verifiers"][broken]["outcome"], "failed");
    assert_eq!(report["counts"]["verified"], CARGO_BATCH_SIZE);
    assert_eq!(report["counts"]["partial"], 1);
}

#[test]
fn cargo_splits_large_targets_into_batches_of_at_most_25() {
    let root = cargo_fixture();
    let tests = (0..26).map(|n| format!("case_{n:02}")).collect::<Vec<_>>();
    let program = tests.iter().map(|name| format!(
        "#[test] fn {name}() {{ std::fs::write(\"{name}\", std::process::id().to_string()).unwrap(); }}\n"
    )).collect::<String>();
    fs::write(root.0.join("tests/group.rs"), program).unwrap();
    let ids = tests
        .iter()
        .map(|name| format!("cargo:parity-fixture::group::{name}"))
        .collect::<Vec<_>>();
    let receipts = run_verifiers(
        &root.0,
        &ids.iter()
            .map(|id| (id.as_str(), BTreeSet::new()))
            .collect(),
        jobs(1),
        VERIFIER_TIMEOUT,
    );
    let mut process_counts = BTreeMap::new();
    for (id, name) in ids.iter().zip(tests) {
        assert_eq!(
            receipts[id].outcome,
            Outcome::Passed,
            "{}",
            receipts[id].detail
        );
        let pid = fs::read_to_string(root.0.join(name)).unwrap();
        *process_counts.entry(pid).or_insert(0) += 1;
    }
    let mut sizes = process_counts.into_values().collect::<Vec<_>>();
    sizes.sort_unstable();
    assert_eq!(sizes, [1, 25]);
}

#[test]
fn cargo_retries_only_unfinished_tests_singly_after_timeout() {
    let root = cargo_fixture();
    fs::write(
        root.0.join("tests/group.rs"),
        r#"
fn record(name: &str) {
    use std::io::Write;
    let mut calls = std::fs::OpenOptions::new().create(true).append(true).open(name).unwrap();
    writeln!(calls, "{}", std::process::id()).unwrap();
}
#[test] fn a_passed() { record("passed"); }
#[test] fn b_failed() { record("failed"); panic!("fixture failure"); }
#[test] fn c_unfinished() {
    let first_run = !std::path::Path::new("unfinished").exists();
    record("unfinished");
    if first_run { std::thread::sleep(std::time::Duration::from_secs(30)); }
}
#[test] fn d_not_started() { record("not-started"); }
"#,
    )
    .unwrap();
    // Warm only the build, so the short deadline measures the test process.
    let target = CargoTarget {
        package: "parity-fixture",
        target: "group",
    };
    let warm = run_cargo_once(
        &root.0,
        target,
        &BTreeMap::from([("absent", "warm")]),
        1,
        VERIFIER_TIMEOUT,
    );
    assert!(warm.is_ok());
    let names = [
        "a_passed",
        "b_failed",
        "c_unfinished",
        "d_not_started",
        "missing",
    ];
    let ids = names.map(|name| format!("cargo:parity-fixture::group::{name}"));
    let receipts = run_verifiers(
        &root.0,
        &ids.iter()
            .map(|id| (id.as_str(), BTreeSet::new()))
            .collect(),
        jobs(1),
        FIXTURE_TIMEOUT,
    );
    assert_eq!(
        ids.each_ref().map(|id| receipts[id].outcome),
        [
            Outcome::Passed,
            Outcome::Failed,
            Outcome::Passed,
            Outcome::Passed,
            Outcome::Failed,
        ]
    );
    assert_eq!(
        receipts[&ids[1]].detail,
        "Cargo test failed before the batch deadline"
    );
    assert_eq!(receipts[&ids[4]].detail, "No matching test reported a pass");
    let calls = |name| {
        fs::read_to_string(root.0.join(name))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let passed = calls("passed");
    let unfinished = calls("unfinished");
    let not_started = calls("not-started");
    assert_eq!(passed.len(), 1);
    assert_eq!(calls("failed"), passed);
    assert_eq!(unfinished.len(), 2);
    assert_eq!(unfinished[0], passed[0]);
    assert_ne!(unfinished[1], passed[0]);
    assert_eq!(not_started.len(), 1);
    assert_ne!(
        not_started[0], unfinished[1],
        "each retry gets its own process"
    );
}

#[test]
fn cargo_timeout_does_not_retry_a_batch_that_already_exited_with_failure() {
    let root = cargo_fixture();
    fs::write(
        root.0.join("tests/group.rs"),
        r#"
#[test] fn a_exits_once() {
    use std::process::{Command, Stdio};
    if !std::path::Path::new("attempted").exists() {
        std::fs::write("attempted", "initial").unwrap();
        let mut helper = Command::new("/bin/sleep").arg("30")
            .stdout(Stdio::inherit()).spawn().unwrap();
        // Keep the witness pipe open after Cargo has reported this exit.
        assert!(helper.try_wait().unwrap().is_none());
        std::process::exit(7);
    }
    std::fs::write("attempted", "retried").unwrap();
}
#[test] fn b_passes() {}
"#,
    )
    .unwrap();
    let target = CargoTarget {
        package: "parity-fixture",
        target: "group",
    };
    run_cargo_once(
        &root.0,
        target,
        &BTreeMap::from([("absent", "warm")]),
        1,
        VERIFIER_TIMEOUT,
    )
    .ok()
    .expect("warm fixture");
    let names = BTreeMap::from([("a_exits_once", "aborted"), ("b_passes", "sibling")]);
    let receipts = run_cargo(&root.0, target, &names, 1, FIXTURE_TIMEOUT);
    assert_eq!(
        receipts["aborted"].outcome,
        Outcome::Failed,
        "{}",
        receipts["aborted"].detail
    );
    assert_eq!(
        receipts["sibling"].outcome,
        Outcome::Failed,
        "{}",
        receipts["sibling"].detail
    );
    assert_eq!(
        fs::read_to_string(root.0.join("attempted")).unwrap(),
        "initial"
    );
}

#[test]
fn cargo_timeout_does_not_treat_a_partial_pass_as_a_complete_pass() {
    let root = cargo_fixture();
    fs::write(
        root.0.join("tests/group.rs"),
        r#"
#[test] fn a_passes() {}
#[test] fn z_waits_for_timeout() { std::thread::sleep(std::time::Duration::from_secs(30)); }
"#,
    )
    .unwrap();
    let target = CargoTarget {
        package: "parity-fixture",
        target: "group",
    };
    run_cargo_once(
        &root.0,
        target,
        &BTreeMap::from([("absent", "warm")]),
        1,
        VERIFIER_TIMEOUT,
    )
    .ok()
    .expect("warm fixture");
    let names = BTreeMap::from([
        ("a_passes", "partial"),
        ("z_waits_for_timeout", "timed-out"),
    ]);
    let receipts = run_cargo(&root.0, target, &names, 1, FIXTURE_TIMEOUT);
    assert_eq!(receipts["partial"].outcome, Outcome::Passed);
    assert!(matches!(receipts["partial"].execution, Execution::Ran));
    assert!(receipts["partial"].partial);
    assert!(!receipts["partial"].can_carry());
    assert_eq!(receipts["timed-out"].outcome, Outcome::Failed);
}

#[test]
fn cargo_abort_invalidates_every_result_in_only_that_binary() {
    let root = cargo_fixture();
    fs::write(
        root.0.join("tests/aborting.rs"),
        r#"
unsafe extern "C" {
    fn atexit(handler: extern "C" fn()) -> std::ffi::c_int;
}
extern "C" fn abort_on_exit() { std::process::abort(); }
#[test] fn a_passes() {}
#[test] fn z_fails() {
    assert_eq!(unsafe { atexit(abort_on_exit) }, 0);
    panic!("fixture failure before the binary aborts");
}
"#,
    )
    .unwrap();
    fs::write(root.0.join("tests/healthy.rs"), "#[test] fn a_passes() {}").unwrap();
    let ids = [
        "cargo:parity-fixture::aborting::a_passes",
        "cargo:parity-fixture::aborting::z_fails",
        "cargo:parity-fixture::healthy::a_passes",
    ];
    write_test_ledger(&root.0, ids.map(|id| vec![id.into()]));
    let report = super::run_in(
        &root.0,
        None,
        None,
        None,
        jobs(2),
        HeatmapOptions::default(),
    )
    .unwrap();
    for (index, (outcome, status)) in [
        ("failed", "partial"),
        ("failed", "partial"),
        ("passed", "verified"),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(report["verifiers"][ids[index]]["outcome"], outcome);
        assert_eq!(report["items"][index]["effective_status"], status);
    }
}

#[test]
fn published_preview_binary_verifiers_use_the_named_binary_target() {
    let ledger = load(&checkout()).unwrap();
    let mut found_background_proof = false;
    for item in ledger {
        for verifier in item.verifiers {
            let Some(spec) = verifier.id.strip_prefix("cargo:") else {
                continue;
            };
            if !spec.starts_with("plastic-preview::bin::")
                && !spec.starts_with("plastic-preview::bin/")
            {
                continue;
            }
            let (target, name) = CargoTarget::parse(spec, verifier.cmd.as_deref()).unwrap();
            assert!(
                target.args("1").ends_with(&["--bin", "plastic-preview"]),
                "{} selects the wrong test binary",
                verifier.id
            );
            found_background_proof |= item.id == "ui.proof.background-input"
                && name == "proof_input::tests::proof_only_accepts_an_unnamed_socket_pair";
        }
    }
    assert!(found_background_proof);
}

#[test]
fn node_requires_the_named_test_and_all_its_subtests() {
    let root = scratch();
    fs::write(
        root.0.join("mixed.test.mjs"),
        r#"
import test from 'node:test';
test('passing [exact]', () => {});
test('skipped', {skip: true}, () => {});
test('todo', {todo: true}, () => {});
test('partial', async t => {
  await t.test('passed child', () => {});
  await t.test('skipped child', {skip: true}, () => {});
});
"#,
    )
    .unwrap();
    for (name, expected) in [
        ("passing [exact]", Outcome::Passed),
        ("passing", Outcome::Failed),
        ("skipped", Outcome::Failed),
        ("todo", Outcome::Failed),
        ("partial", Outcome::Failed),
    ] {
        let receipt = run_verifier(
            &root.0,
            &format!("node:mixed.test.mjs::{name}"),
            None,
            VERIFIER_TIMEOUT,
        );
        assert_eq!(receipt.outcome, expected, "{name}: {}", receipt.detail);
    }
    assert_eq!(
        run_verifier(&root.0, "node:mixed.test.mjs", None, VERIFIER_TIMEOUT).outcome,
        Outcome::NotRunnable
    );
    let missing = run_verifier(
        &root.0,
        "node:absent.test.mjs::test",
        None,
        VERIFIER_TIMEOUT,
    );
    assert_eq!(missing.outcome, Outcome::NotRunnable);
    assert!(missing.detail.starts_with("test file is missing"));
}

#[test]
fn code_render_node_verifier_cleans_up_private_browser_scratch() {
    let root = scratch();
    let file = "tools/code-render/docs.test.mjs";
    fs::create_dir_all(root.0.join("tools/code-render")).unwrap();
    fs::write(
        root.0.join(file),
        r#"
import assert from 'node:assert/strict';
import { statSync, writeFileSync } from 'node:fs';
import { basename } from 'node:path';
import test from 'node:test';
test('private scratch', () => {
  const scratch = process.env.TMPDIR;
  assert.match(basename(scratch), /^plastic-chrome-/);
  assert.equal(statSync(scratch).mode & 0o777, 0o700);
  writeFileSync('browser-scratch', scratch);
});
"#,
    )
    .unwrap();
    let receipt = run_verifier(
        &root.0,
        &format!("node:{file}::private scratch"),
        None,
        VERIFIER_TIMEOUT,
    );
    assert_eq!(receipt.outcome, Outcome::Passed, "{}", receipt.detail);
    let path = fs::read_to_string(root.0.join("browser-scratch")).unwrap();
    assert!(!Path::new(&path).exists(), "browser scratch leaked: {path}");
}

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn scratch() -> Scratch {
    // A per-process counter, not only the clock: parallel tests can read the same nanosecond on macOS.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let root = std::env::temp_dir().join(format!(
        "plastic-parity-tests-{}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(root.join("parity/obligations")).unwrap();
    fs::create_dir(root.join("parity/tools")).unwrap();
    fs::copy(
        checkout().join("parity/schema.json"),
        root.join("parity/schema.json"),
    )
    .unwrap();
    fs::copy(
        checkout().join("parity/tools/node-verifier.mjs"),
        root.join("parity/tools/node-verifier.mjs"),
    )
    .unwrap();
    Scratch(root.canonicalize().unwrap())
}

fn preview_build_fixture(root: &Path) -> PathBuf {
    let binary = root.join("target/release/plastic-preview");
    fs::create_dir_all(binary.parent().unwrap()).unwrap();
    let fingerprint = editor_build_inputs::fingerprint(root).unwrap();
    fs::write(
        &binary,
        format!("#!/bin/sh\nprintf '%s\\n' '{fingerprint}'\n"),
    )
    .unwrap();
    fs::set_permissions(&binary, fs::Permissions::from_mode(0o700)).unwrap();
    binary
}

fn write_test_ledger(root: &Path, entries: impl IntoIterator<Item = Vec<String>>) {
    let mut rows = entries
        .into_iter()
        .enumerate()
        .map(|(index, ids)| {
            let mut row = entry(
                Status::Verified,
                &ids.iter().map(String::as_str).collect::<Vec<_>>(),
            );
            row.id = format!("cli.item-{index}");
            row
        })
        .collect::<Vec<_>>();
    rows.reverse();
    fs::write(
        root.join("parity/obligations/fixture.json"),
        serde_json::to_vec(&rows).unwrap(),
    )
    .unwrap();
}

#[test]
fn serial_and_parallel_fixture_reports_are_byte_identical() {
    let scratch = scratch();
    let root = &scratch.0;
    for (file, body) in [
        (
            "a-slow",
            "await new Promise(resolve => setTimeout(resolve, 250));",
        ),
        ("b-fast", "throw new Error('fixture failure');"),
        ("c-pass", ""),
    ] {
        fs::write(
            root.join(format!("{file}.test.mjs")),
            format!("import test from 'node:test'; test('proof', async () => {{ {body} }});"),
        )
        .unwrap();
    }
    write_test_ledger(
        root,
        ["a-slow", "b-fast", "c-pass"].map(|file| vec![format!("node:{file}.test.mjs::proof")]),
    );
    let run = |n, name: &str| {
        let path = root.join(name).with_extension("md");
        let result = super::run_in(
            root,
            None,
            None,
            Some(&path),
            jobs(n),
            HeatmapOptions::default(),
        )
        .unwrap();
        assert_eq!(result["counts"]["verified"], 2);
        assert_eq!(result["items"][1]["id"], "cli.item-1");
        assert_eq!(result["items"][1]["effective_status"], "partial");
        (
            fs::read(&path).unwrap(),
            fs::read(path.with_extension("json")).unwrap(),
        )
    };
    assert_eq!(run(1, "serial"), run(3, "parallel"));
}

#[test]
fn skipped_gui_aliases_leave_mixed_items_open_in_live_and_cached_heatmaps() {
    let scratch = scratch();
    let root = &scratch.0;
    init_heatmap_checkout(root);
    let node = "node:proof.test.mjs::proof";
    fs::write(
        root.join("proof.test.mjs"),
        "import test from 'node:test'; test('proof', () => {});",
    )
    .unwrap();
    write_test_ledger(
        root,
        [
            vec![node.into(), "gui-proof:edit".into()],
            vec!["gui:trim".into()],
            vec![node.into()],
        ],
    );
    let svg_path = root.join("out.svg");
    let readme_path = root.join("README.md");
    fs::write(&readme_path, "# Plastic\n").unwrap();
    let opts = VerifierOptions {
        skip_kinds: &[VerifierKind::Gui],
        ..jobs(2)
    };
    let report = super::run_in(
        root,
        None,
        None,
        None,
        opts,
        HeatmapOptions {
            svg: Some(&svg_path),
            readme: Some(&readme_path),
            ..HeatmapOptions::default()
        },
    )
    .unwrap();
    assert_eq!(report["verifiers"]["gui-proof:edit"]["outcome"], "skipped");
    assert_eq!(report["verifiers"]["gui:trim"]["outcome"], "skipped");
    assert_eq!(report["verifiers"][node]["outcome"], "passed");
    assert_eq!(report["items"][0]["effective_status"], "partial");
    assert_eq!(report["items"][1]["effective_status"], "partial");
    assert_eq!(report["items"][2]["effective_status"], "verified");
    assert_eq!(
        report["counts"],
        serde_json::json!({"open":0,"partial":2,"verified":1,"excluded":0})
    );
    let live_svg = fs::read_to_string(&svg_path).unwrap();
    assert_eq!(live_svg.matches(r##"fill="#F0884A""##).count(), 3);
    assert_eq!(live_svg.matches("opacity=\"0.45\"").count(), 2);
    let live_readme = fs::read_to_string(&readme_path).unwrap();
    assert!(live_readme.contains("1 verified · 2 partial · 0 open · 0 excluded · 33% of in-scope"));
    fs::write(&readme_path, "# Plastic\n").unwrap();
    run_in(
        root,
        None,
        None,
        None,
        HeatmapOptions {
            svg: Some(&svg_path),
            from_report: Some(&root.join("parity/REPORT.json")),
            readme: Some(&readme_path),
            ..HeatmapOptions::default()
        },
    )
    .unwrap();
    assert_eq!(fs::read_to_string(&svg_path).unwrap(), live_svg);
    assert_eq!(fs::read_to_string(&readme_path).unwrap(), live_readme);
}

const GUI_FIXTURE_ID: &str = "gui-proof:edit";

fn fast_fixture(root: &Path) {
    init_heatmap_checkout(root);
    let script = root.join("tools/gui-proof/run.py");
    fs::create_dir_all(script.parent().unwrap()).unwrap();
    fs::write(
        script,
        r#"import argparse
from pathlib import Path
parser = argparse.ArgumentParser()
parser.add_argument('--only', required=True)
parser.add_argument('out')
args = parser.parse_args()
with Path('gui-runs').open('a') as runs:
    runs.write(args.only + '\n')
print(f'PASS {args.only}: fixture proof')
"#,
    )
    .unwrap();
    preview_build_fixture(root);
    fs::write(root.join("target/release/plastic"), b"fixture CLI").unwrap();
    write_test_ledger(root, [vec![GUI_FIXTURE_ID.into()]]);
}

#[test]
fn critical_parity_runs_only_tagged_verifiers_and_preserves_full_artifacts() {
    let scratch = scratch();
    let root = &scratch.0;
    fast_fixture(root);
    let critical_node = "node:scope.test.mjs::critical";
    let other_node = "node:scope.test.mjs::other";
    let other_gui = "gui-proof:other";
    fs::write(
        root.join("scope.test.mjs"),
        r#"
import test from 'node:test';
import {appendFileSync, existsSync} from 'node:fs';
test('critical', () => {
    appendFileSync('node-runs', 'critical\n');
    if (existsSync('fail-critical')) throw new Error('fixture regression');
});
test('other', () => appendFileSync('node-runs', 'other\n'));
"#,
    )
    .unwrap();
    write_test_ledger(
        root,
        [
            vec![GUI_FIXTURE_ID.into()],
            vec![critical_node.into()],
            vec![other_node.into(), other_gui.into()],
        ],
    );
    fs::write(
        root.join(WORKFLOW_CRITICAL_PATH),
        r#"{"ids":{"cli.item-0":"used","cli.item-1":"used"}}"#,
    )
    .unwrap();
    let readme = root.join("README.md");
    let svg = root.join("parity.svg");
    let full_json = root.join("parity/REPORT.json");
    let receipt_store = root.join("parity/.receipts/gui.json");
    fs::write(
        &readme,
        "# Plastic\r\n\r\nExample outside the block:\r\nworkflow-critical: 2/2 verified\r\n",
    )
    .unwrap();
    let artifacts = |from_report| HeatmapOptions {
        readme: Some(&readme),
        svg: Some(&svg),
        from_report,
        ..HeatmapOptions::default()
    };
    let full = run_in(root, None, None, None, artifacts(None)).unwrap();
    assert_eq!(full["counts"]["verified"], 3);
    let previous = [&svg, &full_json, &receipt_store].map(|path| fs::read(path).unwrap());
    let original = fs::read_to_string(&readme).unwrap();
    let overall = "3 verified · 0 partial · 0 open · 0 excluded · 100% of in-scope";
    assert!(original.contains(overall));
    fs::write(root.join("gui-runs"), "").unwrap();
    fs::write(root.join("node-runs"), "").unwrap();
    fs::write(root.join("fail-critical"), "").unwrap();

    let result = super::run_in(
        root,
        None,
        None,
        None,
        VerifierOptions {
            mode: RunMode::Critical(GuiMode::Carry),
            ..jobs(2)
        },
        HeatmapOptions {
            readme: Some(&readme),
            ..HeatmapOptions::default()
        },
    )
    .unwrap();
    assert_eq!(result["mode"], "critical");
    assert_eq!(
        result["counts"],
        serde_json::json!({"open":1,"partial":0,"verified":1,"excluded":0})
    );
    assert_eq!(
        result["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["cli.item-0", "cli.item-1"]
    );
    let receipts = result["verifiers"].as_object().unwrap();
    assert_eq!(receipts.len(), 2);
    assert_eq!(receipts[GUI_FIXTURE_ID]["execution"], "carried");
    assert_eq!(receipts[GUI_FIXTURE_ID]["outcome"], "passed");
    assert_eq!(receipts[critical_node]["execution"], "ran");
    assert_eq!(receipts[critical_node]["outcome"], "failed");
    assert_eq!(
        result["witnessed_failures"],
        serde_json::json!([critical_node])
    );
    assert_eq!(
        fs::read_to_string(root.join("node-runs")).unwrap(),
        "critical\n"
    );
    assert_eq!(fs::read_to_string(root.join("gui-runs")).unwrap(), "");
    let expected = original.replace(
        &format!("{overall}\r\nworkflow-critical: 2/2 verified"),
        &format!("{overall}\r\nworkflow-critical: 1/2 verified"),
    );
    assert_ne!(expected, original);
    assert_eq!(fs::read(&readme).unwrap(), expected.as_bytes());
    assert_eq!(
        [&svg, &full_json, &receipt_store].map(|path| fs::read(path).unwrap()),
        previous
    );

    let critical_json = root.join("parity/REPORT.filtered.json");
    assert_eq!(read_json(&critical_json).unwrap(), result);
    let error = run_in(root, None, None, None, artifacts(Some(&critical_json))).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("critical-only reports cannot refresh")
    );
    assert_eq!(fs::read(&readme).unwrap(), expected.as_bytes());
    assert_eq!(
        [&svg, &full_json, &receipt_store].map(|path| fs::read(path).unwrap()),
        previous
    );
}

#[test]
fn critical_parity_fails_on_unknown_ids_before_running_any_verifier() {
    let scratch = scratch();
    let root = &scratch.0;
    fast_fixture(root);
    fs::write(
        root.join(WORKFLOW_CRITICAL_PATH),
        r#"{"ids":{"cli.item-0":"used","cli.typo":"used"}}"#,
    )
    .unwrap();
    let error = super::run_in(
        root,
        None,
        None,
        None,
        VerifierOptions {
            mode: RunMode::Critical(GuiMode::Auto),
            ..jobs(1)
        },
        HeatmapOptions::default(),
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("cli.typo, which is not a ledger obligation"),
        "{error:#}"
    );
    assert!(!root.join("gui-runs").exists());
    assert!(!root.join("parity/REPORT.filtered.json").exists());
}

#[test]
fn critical_parity_requires_witnessed_non_gui_results() {
    let scratch = cargo_fixture();
    let root = &scratch.0;
    fast_fixture(root);
    let node = "node:scope.test.mjs::required";
    let cargo = "cargo:parity-fixture::proof::required";
    write_test_ledger(
        root,
        [vec![GUI_FIXTURE_ID.into(), node.into(), cargo.into()]],
    );
    fs::write(
        root.join(WORKFLOW_CRITICAL_PATH),
        r#"{"ids":{"cli.item-0":"used"}}"#,
    )
    .unwrap();
    let readme = root.join("README.md");
    let original = "<!-- parity:start -->\n9 verified · full summary\nworkflow-critical: 1/1 verified\n<!-- parity:end -->\n";
    fs::write(&readme, original).unwrap();
    let report = root.join("parity/REPORT.filtered.json");
    fs::write(&report, "previous proof").unwrap();
    let gui_script = root.join("tools/gui-proof/run.py");
    let write_gui = |body: &str| {
        let body = body
            .lines()
            .map(|line| format!("    {line}\n"))
            .collect::<String>();
        fs::write(&gui_script, format!(
            "def require_hid_idle(env):\n    assert env['PLASTIC_GUI_MIN_IDLE_SECONDS'] == '600'\nif __name__ == '__main__':\n{body}"
        )).unwrap();
    };
    let gui = fs::read_to_string(&gui_script).unwrap().replace(
        "parser = argparse.ArgumentParser()",
        "import os\nrequire_hid_idle(os.environ)\nparser = argparse.ArgumentParser()",
    );
    write_gui(&gui);
    let run = |skip_kinds| {
        super::run_in(
            root,
            None,
            None,
            None,
            VerifierOptions {
                mode: RunMode::Critical(GuiMode::Fresh),
                skip_kinds,
                ..jobs(2)
            },
            HeatmapOptions {
                readme: Some(&readme),
                ..HeatmapOptions::default()
            },
        )
    };
    let check = |result: Result<Value>, expected: &str| {
        let error = result.unwrap_err();
        assert!(format!("{error:#}").contains(expected), "{error:#}");
        assert_eq!(fs::read_to_string(&readme).unwrap(), original);
        assert_eq!(fs::read_to_string(&report).unwrap(), "previous proof");
        assert!(!root.join("parity/REPORT.filtered.md").exists());
    };
    check(run(&[VerifierKind::Gui]), "--skip-kind");
    check(run(&[VerifierKind::Cargo]), "--skip-kind");
    check(run(&[VerifierKind::Node]), "--skip-kind");
    assert!(!root.join("gui-runs").exists());

    let node_test = root.join("scope.test.mjs");
    fs::write(
        &node_test,
        "import test from 'node:test'; test.skip('required', () => {});",
    )
    .unwrap();
    let cargo_test = root.join("tests/proof.rs");
    fs::write(&cargo_test, "#[test] fn required() {}\n").unwrap();
    check(run(&[]), node);
    assert_eq!(fs::read_to_string(root.join("gui-runs")).unwrap(), "edit\n");

    fs::write(
        &node_test,
        "import test from 'node:test'; test('required', () => {});",
    )
    .unwrap();
    for source in [
        "#[test] fn other() {}",
        "#[test] #[ignore] fn required() {}",
    ] {
        fs::write(&cargo_test, source).unwrap();
        check(run(&[]), cargo);
    }

    fs::write(&cargo_test, "#[test] fn required() {}\n").unwrap();
    write_gui("raise Exception('no --only support')");
    let unavailable = run(&[]).unwrap();
    assert_eq!(
        unavailable["verifiers"][GUI_FIXTURE_ID]["outcome"],
        "stale-gui"
    );
    assert_eq!(unavailable["items"][0]["pending_gui"], true);
    assert_eq!(unavailable["counts"]["verified"], 0);
    let tracked_failure = "Path('gui-scratch').write_text(str(Path(args.out).parent))\n";
    write_gui(&gui.replace(
        "print(f'PASS {args.only}: fixture proof')",
        &format!("{tracked_failure}raise SystemExit(1)"),
    ));
    let kept_gui_proof = || {
        Scratch(PathBuf::from(
            fs::read_to_string(root.join("gui-scratch")).unwrap(),
        ))
    };
    let incomplete = run(&[]);
    let _incomplete_gui_proof = kept_gui_proof();
    assert_eq!(incomplete.unwrap()["items"][0]["pending_gui"], true);

    write_gui(&gui.replace(
        "print(f'PASS {args.only}: fixture proof')",
        &format!(
            "{tracked_failure}print(f'FAIL {{args.only}}: fixture failure')\nraise SystemExit(1)"
        ),
    ));
    fs::write(
        &cargo_test,
        "#[test] fn required() { panic!(\"fixture failure\"); }\n",
    )
    .unwrap();
    let completed = run(&[]);
    let _completed_gui_proof = kept_gui_proof();
    let completed = completed.unwrap();
    assert_eq!(completed["counts"]["open"], 1);
    for id in [GUI_FIXTURE_ID, cargo] {
        assert_eq!(completed["verifiers"][id]["execution"], "ran");
        assert_eq!(completed["verifiers"][id]["outcome"], "failed");
    }
    assert_eq!(
        fs::read_to_string(&readme).unwrap(),
        original.replace("1/1 verified", "0/1 verified")
    );

    fs::write(&cargo_test, "#[test] fn required() {}\n").unwrap();
    write_gui(&gui);
    assert_eq!(run(&[]).unwrap()["counts"]["verified"], 1);
    assert_eq!(fs::read_to_string(&readme).unwrap(), original);
}

#[test]
fn critical_parity_carries_matching_gui_proof_and_keeps_stale_rows_pending() {
    let scratch = scratch();
    let root = &scratch.0;
    fast_fixture(root);
    let script = root.join("tools/gui-proof/run.py");
    let original = fs::read_to_string(&script).unwrap();
    let body = original
        .lines()
        .map(|line| format!("    {line}\n"))
        .collect::<String>();
    fs::write(
        &script,
        format!(
            "from pathlib import Path\ndef require_hid_idle(env):\n    assert env['PLASTIC_GUI_MIN_IDLE_SECONDS'] == '600'\n    Path('idle-sampled').touch()\n    assert Path('idle-window').exists()\nif __name__ == '__main__':\n{body}"
        ),
    )
    .unwrap();
    let node = "node:scope.test.mjs::required";
    fs::write(root.join("scope.test.mjs"), "import test from 'node:test'; import {appendFileSync} from 'node:fs'; test('required', () => appendFileSync('node-runs', 'ran\\n'));").unwrap();
    write_test_ledger(
        root,
        [vec![GUI_FIXTURE_ID.into(), node.into()], vec![node.into()]],
    );
    fs::write(
        root.join(WORKFLOW_CRITICAL_PATH),
        r#"{"ids":{"cli.item-0":"used","cli.item-1":"used"}}"#,
    )
    .unwrap();
    let readme = root.join("README.md");
    let block = "<!-- parity:start -->\nworkflow-critical: 2/2 verified\n<!-- parity:end -->\n";
    fs::write(&readme, block).unwrap();
    let run = |gui| {
        super::run_in(
            root,
            None,
            None,
            None,
            VerifierOptions {
                mode: RunMode::Critical(gui),
                ..jobs(2)
            },
            HeatmapOptions {
                readme: Some(&readme),
                ..HeatmapOptions::default()
            },
        )
        .unwrap()
    };

    let missing = run(GuiMode::Carry);
    assert_eq!(missing["items"][0]["pending_gui"], true);
    assert_eq!(missing["items"][0]["effective_status"], "open");
    assert!(!root.join("gui-runs").exists());
    assert!(!root.join("idle-sampled").exists());
    assert_eq!(
        fs::read_to_string(&readme).unwrap(),
        block.replace("2/2 verified", "1/2 verified (1 pending GUI proof)")
    );

    run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    let carried = run(GuiMode::Carry);
    assert_eq!(carried["verifiers"][GUI_FIXTURE_ID]["execution"], "carried");
    assert_eq!(carried["verifiers"][node]["execution"], "ran");
    assert_eq!(carried["counts"]["verified"], 2);
    assert_eq!(fs::read_to_string(&readme).unwrap(), block);
    let active = run(GuiMode::Auto);
    assert_eq!(active["verifiers"][GUI_FIXTURE_ID]["execution"], "carried");
    assert!(root.join("idle-sampled").exists());
    assert_eq!(fs::read_to_string(root.join("gui-runs")).unwrap(), "edit\n");

    fs::write(root.join("idle-window"), "").unwrap();
    let idle = run(GuiMode::Auto);
    assert_eq!(idle["verifiers"][GUI_FIXTURE_ID]["execution"], "ran");
    assert_eq!(idle["counts"]["verified"], 2);

    fs::write(root.join(PREVIEW_BINARY), "different editor binary").unwrap();
    let stale = run(GuiMode::Carry);
    assert_stale(&stale, GUI_FIXTURE_ID, "GUI editor binary hash changed");
    assert_eq!(stale["items"][0]["pending_gui"], true);
    assert_eq!(stale["items"][0]["effective_status"], "open");
    assert_eq!(stale["counts"]["verified"], 1);
    assert_eq!(stale["counts"]["open"], 1);
    assert_eq!(
        fs::read_to_string(root.join("gui-runs")).unwrap(),
        "edit\nedit\n"
    );
    assert_eq!(
        fs::read_to_string(root.join("node-runs")).unwrap(),
        "ran\n".repeat(6)
    );
    assert!(
        fs::read_to_string(root.join("parity/REPORT.filtered.md"))
            .unwrap()
            .contains("open (pending GUI proof)")
    );
}

#[test]
fn critical_carry_checks_each_binding_and_rejects_a_failed_receipt() {
    let scratch = scratch();
    let root = &scratch.0;
    let source = root.join("crates/plastic-media/src/lib.rs");
    fs::create_dir_all(source.parent().unwrap()).unwrap();
    fs::write(&source, "editor source").unwrap();
    fast_fixture(root);
    let script = root.join("tools/gui-proof/run.py");
    let pass = "print(f'PASS {args.only}: fixture proof')";
    let body = fs::read_to_string(&script).unwrap().replace(
        pass,
        &format!(
            "if Path('fail-edit').exists():\n    Path('gui-scratch').write_text(str(Path(args.out).parent))\n    print(f'FAIL {{args.only}}: fixture failure')\n    raise SystemExit(1)\n{pass}"
        ),
    );
    fs::write(&script, body).unwrap();
    fs::write(
        root.join(WORKFLOW_CRITICAL_PATH),
        r#"{"ids":{"cli.item-0":"used"}}"#,
    )
    .unwrap();
    let run = |mode| {
        super::run_in(
            root,
            None,
            None,
            None,
            VerifierOptions { mode, ..jobs(1) },
            HeatmapOptions::default(),
        )
        .unwrap()
    };
    let carry = || run(RunMode::Critical(GuiMode::Carry));
    let reject = |reason| {
        let report = carry();
        assert_stale(&report, GUI_FIXTURE_ID, reason);
        assert_eq!(report["items"][0]["pending_gui"], true);
        assert_eq!(report["items"][0]["effective_status"], "open");
        assert_eq!(report["counts"]["verified"], 0);
    };
    assert_eq!(run(RunMode::Full)["counts"]["verified"], 1);
    assert_eq!(carry()["counts"]["verified"], 1);
    for (path, reason) in [
        (root.join(PREVIEW_BINARY), "GUI editor binary hash changed"),
        (source, "GUI editor source hash changed"),
        (script, "GUI-proof harness hash changed"),
        (
            root.join(CLI_BINARY),
            "GUI verifier input fingerprint changed",
        ),
    ] {
        let original = fs::read(&path).unwrap();
        let changed = if path.ends_with(PREVIEW_BINARY) {
            // Keep the stamp executable and correct. Only its binary hash changes.
            [original.as_slice(), b"# changed editor binary\n"].concat()
        } else {
            b"changed bytes".to_vec()
        };
        fs::write(&path, changed).unwrap();
        reject(reason);
        fs::write(&path, original).unwrap();
        assert_eq!(carry()["counts"]["verified"], 1);
    }
    let store = root.join("parity/.receipts/gui.json");
    let original_store = fs::read(&store).unwrap();
    // Keep the store checksum valid so only the recorded command disagrees.
    let wrong_command = Command::new("python3")
        .args([
            "-IB",
            "-c",
            "import json, sys; run = json.load(open(sys.argv[1]))['full_run']; run['verifiers'][sys.argv[2]]['command'] = 'wrong command'; sys.stdout.write(json.dumps(run, ensure_ascii=False, separators=(',', ':')))",
        ])
        .arg(&store)
        .arg(GUI_FIXTURE_ID)
        .output()
        .unwrap();
    assert!(wrong_command.status.success(), "{:?}", wrong_command.stderr);
    let checksum = fingerprint(root, [], |sink| {
        sink.write_all(&wrong_command.stdout)?;
        Ok(())
    })
    .unwrap();
    let changed_store = serde_json::json!({
        "full_run": serde_json::from_slice::<Value>(&wrong_command.stdout).unwrap(),
        "checksum": checksum,
    });
    fs::write(&store, serde_json::to_vec(&changed_store).unwrap()).unwrap();
    reject("GUI verifier command changed");
    fs::write(&store, original_store).unwrap();
    assert_eq!(carry()["counts"]["verified"], 1);

    let ledger = root.join("parity/obligations/fixture.json");
    let original = read_json(&ledger).unwrap();
    for (field, reason) in [
        ("command", "GUI verifier command changed"),
        ("obligation", "GUI verifier obligation bindings changed"),
    ] {
        let mut changed = original.clone();
        if field == "command" {
            changed[0]["verifiers"][0]["cmd"] = "python3 tools/gui-proof/run.py --only edit".into();
        } else {
            changed[0]["title"] = "Independent change to the obligation".into();
        }
        fs::write(&ledger, serde_json::to_vec(&changed).unwrap()).unwrap();
        reject(reason);
        fs::write(&ledger, serde_json::to_vec(&original).unwrap()).unwrap();
        assert_eq!(carry()["counts"]["verified"], 1);
    }
    fs::write(root.join("fail-edit"), "").unwrap();
    assert_eq!(
        run(RunMode::Full)["verifiers"][GUI_FIXTURE_ID]["outcome"],
        "failed"
    );
    let _retained = Scratch(PathBuf::from(
        fs::read_to_string(root.join("gui-scratch")).unwrap(),
    ));
    fs::remove_file(root.join("fail-edit")).unwrap();
    reject("Previous verifier receipt did not pass");
    assert_eq!(
        fs::read_to_string(root.join("gui-runs")).unwrap(),
        "edit\nedit\n"
    );
}

#[test]
fn critical_auto_switches_to_carry_and_does_not_resume_gui() {
    let scratch = scratch();
    let root = &scratch.0;
    fast_fixture(root);
    let ids = [
        "gui-proof:a-first",
        "gui-proof:b-carried",
        "gui-proof:c-pending",
    ];
    let script = root.join("tools/gui-proof/run.py");
    let body = fs::read_to_string(&script).unwrap().replace(
        "print(f'PASS {args.only}: fixture proof')",
        "if Path('auto-run').exists() and args.only == 'a-first':\n    Path('recent-input').touch()\nprint(f'PASS {args.only}: fixture proof')",
    );
    let body = body
        .lines()
        .map(|line| format!("    {line}\n"))
        .collect::<String>();
    fs::write(
        &script,
        format!(
            r#"
from pathlib import Path
def require_hid_idle(env):
    assert env["PLASTIC_GUI_MIN_IDLE_SECONDS"] == "600"
    with Path("idle-samples").open("a") as samples:
        samples.write("sample\n")
    if Path("recent-input").exists():
        Path("recent-input").unlink()
        raise RuntimeError("user returned")
if __name__ == "__main__":
{body}
"#
        ),
    )
    .unwrap();
    write_test_ledger(root, ids[..2].iter().map(|id| vec![(*id).into()]));
    assert_eq!(
        run_in(root, None, None, None, HeatmapOptions::default()).unwrap()["counts"]["verified"],
        2
    );
    write_test_ledger(root, ids.map(|id| vec![id.into()]));
    fs::write(
        root.join(WORKFLOW_CRITICAL_PATH),
        r#"{"ids":{"cli.item-0":"used","cli.item-1":"used","cli.item-2":"used"}}"#,
    )
    .unwrap();
    fs::write(root.join("auto-run"), "").unwrap();
    fs::write(root.join("gui-runs"), "").unwrap();
    let report = super::run_in(
        root,
        None,
        None,
        None,
        VerifierOptions {
            mode: RunMode::Critical(GuiMode::Auto),
            ..jobs(4)
        },
        HeatmapOptions::default(),
    )
    .unwrap();
    assert_eq!(executions(&report, &ids), ["ran", "carried", "not-run"]);
    assert_eq!(report["counts"]["verified"], 2);
    assert_eq!(report["items"][2]["pending_gui"], true);
    assert_stale(&report, ids[2], "No receipt for verifier");
    assert_eq!(
        fs::read_to_string(root.join("gui-runs")).unwrap(),
        "a-first\n"
    );
    assert_eq!(
        fs::read_to_string(root.join("idle-samples")).unwrap(),
        "sample\n".repeat(3)
    );

    let headless = super::run_in(
        root,
        None,
        None,
        None,
        VerifierOptions {
            mode: RunMode::Critical(GuiMode::Auto),
            skip_kinds: &[VerifierKind::Gui],
            ..jobs(4)
        },
        HeatmapOptions::default(),
    )
    .unwrap();
    assert_eq!(
        executions(&headless, &ids),
        ["carried", "carried", "not-run"]
    );
    assert_eq!(
        fs::read_to_string(root.join("gui-runs")).unwrap(),
        "a-first\n"
    );
    assert_eq!(
        fs::read_to_string(root.join("idle-samples")).unwrap(),
        "sample\n".repeat(3)
    );
}

#[test]
fn critical_non_gui_timeout_leaves_readme_and_report_untouched() {
    let scratch = scratch();
    let root = &scratch.0;
    let node = "node:scope.test.mjs::required";
    write_test_ledger(root, [vec![node.into()]]);
    fs::write(
        root.join(WORKFLOW_CRITICAL_PATH),
        r#"{"ids":{"cli.item-0":"used"}}"#,
    )
    .unwrap();
    fs::write(root.join("scope.test.mjs"), "import test from 'node:test'; import {writeFileSync} from 'node:fs'; test('required', () => { writeFileSync('started', ''); return new Promise(resolve => setTimeout(resolve, 30000)); });").unwrap();
    let readme = root.join("README.md");
    let original = "<!-- parity:start -->\nworkflow-critical: 1/1 verified\n<!-- parity:end -->\n";
    fs::write(&readme, original).unwrap();
    let report = root.join("parity/REPORT.filtered.md");
    fs::write(&report, "previous proof").unwrap();
    let error = super::run_with_timeout(
        root,
        None,
        None,
        None,
        VerifierOptions {
            mode: RunMode::Critical(GuiMode::Carry),
            ..jobs(1)
        },
        HeatmapOptions {
            readme: Some(&readme),
            ..HeatmapOptions::default()
        },
        FIXTURE_TIMEOUT,
    )
    .unwrap_err();
    assert!(root.join("started").exists());
    assert!(
        format!("{error:#}").contains(&format!("{node}: Verifier timed out")),
        "{error:#}"
    );
    assert_eq!(fs::read_to_string(readme).unwrap(), original);
    assert_eq!(fs::read_to_string(report).unwrap(), "previous proof");
    assert!(!root.join("parity/REPORT.filtered.json").exists());
}

#[test]
fn critical_outputs_cannot_clobber_full_artifacts() {
    let scratch = scratch();
    let root = &scratch.0;
    fast_fixture(root);
    fs::write(
        root.join(WORKFLOW_CRITICAL_PATH),
        r#"{"ids":{"cli.item-0":"used"}}"#,
    )
    .unwrap();
    fs::create_dir(root.join("docs")).unwrap();
    let full_paths = [
        "parity/STATUS.md",
        "docs/parity.svg",
        "docs/custom.svg",
        "parity/REPORT.md",
        "parity/REPORT.json",
    ];
    for path in full_paths {
        fs::write(root.join(path), "previous full artifact").unwrap();
    }
    for (report, readme) in [
        (Some("parity/STATUS.md"), None),
        (Some("docs/parity.svg"), None),
        (Some("docs/custom.svg"), None),
        (Some("parity/REPORT.md"), None),
        (Some("parity/REPORT.txt"), None), // Same JSON sidecar as the full report.
        (None, Some("docs/parity.svg")),
    ] {
        let error = super::run_in(
            root,
            None,
            None,
            report.map(|p| root.join(p)).as_deref(),
            VerifierOptions {
                mode: RunMode::Critical(GuiMode::Auto),
                ..jobs(1)
            },
            HeatmapOptions {
                readme: readme.map(|p| root.join(p)).as_deref(),
                ..HeatmapOptions::default()
            },
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("full parity artifact"),
            "{error:#}"
        );
    }
    assert!(!root.join("gui-runs").exists());
    for path in full_paths {
        assert_eq!(
            fs::read_to_string(root.join(path)).unwrap(),
            "previous full artifact"
        );
    }
}

#[test]
fn critical_readme_ignores_examples_inside_the_parity_block() {
    let original = "<!-- parity:start -->\n~~~text\nworkflow-critical: 3/5 verified\n~~~\n9 verified overall\nworkflow-critical: 3/5 verified\n<!-- parity:end -->\n";
    let expected = original.replace(
        "9 verified overall\nworkflow-critical: 3/5",
        "9 verified overall\nworkflow-critical: 4/5",
    );
    assert_eq!(readme_critical_line(original, 4, 5, 0).unwrap(), expected);
    let only_example = original.replace(
        "9 verified overall\nworkflow-critical: 3/5 verified\n",
        "9 verified overall\n",
    );
    assert!(readme_critical_line(&only_example, 4, 5, 0).is_err());
}

#[test]
fn critical_readme_round_trips_with_and_without_pending_gui() {
    let original =
        "<!-- parity:start -->\r\nworkflow-critical: 3/5 verified\r\n<!-- parity:end -->\r\n";
    let pending = original.replace("3/5 verified", "3/5 verified (2 pending GUI proof)");
    assert_eq!(readme_critical_line(original, 3, 5, 2).unwrap(), pending);
    assert_eq!(readme_critical_line(&pending, 3, 5, 2).unwrap(), pending);
    assert_eq!(readme_critical_line(&pending, 3, 5, 0).unwrap(), original);
    for suffix in [
        " (0 pending GUI proof)",
        " (3 pending GUI proof)",
        " (two pending GUI proof)",
    ] {
        let malformed = original.replace("verified", &format!("verified{suffix}"));
        assert!(
            readme_critical_line(&malformed, 3, 5, 0).is_err(),
            "{malformed}"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn critical_refresh_script_only_publishes_supported_counts() {
    let tools = checkout().join("parity/tools");
    let result = Command::new("python3")
        .arg("-I")
        .arg(tools.join("refresh-parity.test.py"))
        .arg(tools.join("refresh-parity.sh"))
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn full_parity_keeps_frozen_gui_binaries_when_cargo_relinks_release() {
    let scratch = cargo_fixture();
    let root = &scratch.0;
    fast_fixture(root);
    let cli = root.join(CLI_BINARY);
    fs::write(&cli, "#!/bin/sh\necho frozen-cli\n").unwrap();
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o700)).unwrap();
    fs::write(
        root.join("src/bin.rs"),
        r#"fn main() { println!("cargo-cli"); }"#,
    )
    .unwrap();
    let mut manifest = fs::OpenOptions::new()
        .append(true)
        .open(root.join("Cargo.toml"))
        .unwrap();
    writeln!(
        manifest,
        "\n[[bin]]\nname = \"plastic\"\npath = \"src/bin.rs\""
    )
    .unwrap();
    preview_build_fixture(root);
    fs::write(
        root.join("tests/relink.rs"),
        r#"
#[test]
fn relink() {
    use std::{fs, path::Path, process::Command};
    let built = Path::new(env!("CARGO_BIN_EXE_plastic"));
    assert!(built.ends_with("target/parity/release/plastic"), "{built:?}");
    assert_eq!(Command::new(built).output().unwrap().stdout, b"cargo-cli\n");
    assert_eq!(Command::new("target/release/plastic").output().unwrap().stdout, b"frozen-cli\n");

    // Simulate an independent Cargo invocation replacing the live outputs.
    fs::copy(built, "target/relinked-cli").unwrap();
    fs::rename("target/relinked-cli", "target/release/plastic").unwrap();
    fs::write("target/rebuilt-preview", b"other preview").unwrap();
    fs::rename("target/rebuilt-preview", "target/release/plastic-preview").unwrap();
    fs::write("target/relinked", "").unwrap();
}
"#,
    )
    .unwrap();
    let harness = checkout().join("tools/gui-proof");
    fs::write(
        root.join("gui-harness-source"),
        harness.as_os_str().as_bytes(),
    )
    .unwrap();
    let script = root.join("tools/gui-proof/run.py");
    fs::write(
        &script,
        r#"
import argparse, pathlib, subprocess, sys, time
parser = argparse.ArgumentParser()
parser.add_argument('--only', required=True)
parser.add_argument('out')
args = parser.parse_args()
sys.path.insert(0, pathlib.Path('gui-harness-source').read_text())
import run as gui
deadline = time.monotonic() + 90
while not pathlib.Path('target/relinked').exists():
    if time.monotonic() >= deadline:
        raise RuntimeError('Cargo did not relink the live binaries')
    time.sleep(0.01)
assert subprocess.check_output([gui.BIN / 'plastic']) == b'frozen-cli\n'
assert subprocess.check_output([gui.BIN / 'plastic-preview', '--proof-build-fingerprint']).strip()
assert pathlib.Path('target/release/plastic-preview').read_bytes() == b'other preview'
pathlib.Path('used-bin-dir').write_text(str(gui.BIN))
print(f'PASS {args.only}: ran both frozen binaries')
"#,
    )
    .unwrap();
    let cargo = "cargo:parity-fixture::relink::relink";
    write_test_ledger(root, [vec![GUI_FIXTURE_ID.into(), cargo.into()]]);
    let report = super::run_in(root, None, None, None, jobs(2), HeatmapOptions::default()).unwrap();
    assert_eq!(report["verifiers"][cargo]["outcome"], "passed");
    assert_eq!(report["verifiers"][GUI_FIXTURE_ID]["outcome"], "passed");
    assert_eq!(report["counts"]["verified"], 1);
    assert_eq!(Command::new(&cli).output().unwrap().stdout, b"cargo-cli\n");
    let bin_dir = fs::read_to_string(root.join("used-bin-dir")).unwrap();
    assert!(
        !Path::new(&bin_dir).exists(),
        "frozen copies survived the run"
    );
    let receipt_store = read_json(&root.join("parity/.receipts/gui.json")).unwrap();
    assert_eq!(
        receipt_store["full_run"]["verifiers"][GUI_FIXTURE_ID]["receipt"]["outcome"],
        "passed"
    );
    let fast = fast_parity(root, HeatmapOptions::default());
    assert_stale(&fast, GUI_FIXTURE_ID, "GUI editor binary hash changed");
}

#[test]
fn full_parity_marks_mid_run_changes_in_only_the_affected_row() {
    for mutation in ["source", "binary", "ledger"] {
        let scratch = scratch();
        let root = &scratch.0;
        fast_fixture(root);
        let node = "node:peer.test.mjs::proof";
        fs::write(
            root.join("peer.test.mjs"),
            "import test from 'node:test'; test('proof', () => {});",
        )
        .unwrap();
        write_test_ledger(root, [vec![GUI_FIXTURE_ID.into()], vec![node.into()]]);
        fs::write(root.join("mutation"), mutation).unwrap();
        let script = root.join("tools/gui-proof/run.py");
        let mut body = fs::read_to_string(&script).unwrap();
        body.push_str(
            r#"
from os import environ
if Path('mutation').read_text() == 'source':
    with Path('tools/gui-proof/run.py').open('a') as script:
        script.write('# source changed during proof\n')
elif Path('mutation').read_text() == 'ledger':
    import json
    ledger = Path('parity/obligations/fixture.json')
    rows = json.loads(ledger.read_text())
    next(row for row in rows if row['id'] == 'cli.item-0')['title'] += ' Updated claim'
    ledger.write_text(json.dumps(rows))
else:
    Path(environ['PLASTIC_PROOF_BIN_DIR'], 'plastic').write_bytes(b'changed during proof')
"#,
        );
        fs::write(script, body).unwrap();

        let report = run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
        assert_eq!(
            report["verifiers"][GUI_FIXTURE_ID]["outcome"], "inputs-changed",
            "{mutation}"
        );
        assert_eq!(report["items"][0]["effective_status"], "partial");
        assert_eq!(report["items"][0]["needs_reproof"], true);
        assert_eq!(report["verifiers"][node]["outcome"], "passed");
        assert_eq!(report["counts"]["verified"], 1);
        assert_eq!(
            fs::read_to_string(root.join("gui-runs")).unwrap(),
            "edit\nedit\n"
        );
        assert!(root.join("parity/REPORT.json").is_file());
        let store = read_json(&root.join("parity/.receipts/gui.json")).unwrap();
        assert!(store["full_run"]["verifiers"].get(GUI_FIXTURE_ID).is_none());
    }
}

#[test]
fn full_parity_ignores_generated_gui_caches_without_losing_receipts() {
    let scratch = scratch();
    let root = &scratch.0;
    fast_fixture(root);
    fs::write(
        root.join(".git/info/exclude"),
        "__pycache__/\nnode_modules/\n",
    )
    .unwrap();
    let script = root.join("tools/gui-proof/run.py");
    let mut body = fs::read_to_string(&script).unwrap();
    body.push_str(
        r#"
for dirname in ('tools/gui-proof/__pycache__', 'tools/code-render/node_modules/.cache'):
    cache = Path(dirname)
    cache.mkdir(parents=True, exist_ok=True)
    (cache / 'generated').write_text('transient bytes')
"#,
    );
    fs::write(script, body).unwrap();
    let full = run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    assert_eq!(full["counts"]["verified"], 1);
    let fast = fast_parity(root, HeatmapOptions::default());
    assert_eq!(fast["verifiers"][GUI_FIXTURE_ID]["outcome"], "passed");
    assert_eq!(fast["counts"]["verified"], 1);
}

fn fast_parity(root: &Path, heatmap: HeatmapOptions<'_>) -> Value {
    super::run_in(
        root,
        None,
        None,
        None,
        VerifierOptions {
            mode: RunMode::Fast,
            ..jobs(2)
        },
        heatmap,
    )
    .unwrap()
}

#[test]
fn fast_parity_carries_a_matching_full_run_into_the_heatmap() {
    let scratch = scratch();
    let root = &scratch.0;
    fast_fixture(root);
    let full = run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    assert_eq!(full["counts"]["verified"], 1);
    let store = read_json(&root.join("parity/.receipts/gui.json")).unwrap();
    let source = &store["full_run"]["source_run"];
    let binding = &store["full_run"]["verifiers"][GUI_FIXTURE_ID];
    assert_eq!(full["verifiers"][GUI_FIXTURE_ID]["execution"], "ran");
    assert!(
        full["verifiers"][GUI_FIXTURE_ID]
            .get("carried_from")
            .is_none()
    );
    assert_eq!(binding["source_run"], *source);
    assert_eq!(binding["receipt"], full["verifiers"][GUI_FIXTURE_ID]);
    assert!(!source["id"].as_str().unwrap().is_empty());
    assert!(!source["date"].as_str().unwrap().is_empty());
    let svg = root.join("out.svg");
    let readme = root.join("README.md");
    fs::write(&readme, "# Fixture\n").unwrap();
    let heatmap = || HeatmapOptions {
        readme: Some(&readme),
        svg: Some(&svg),
        ..HeatmapOptions::default()
    };
    let fast = fast_parity(root, heatmap());
    assert_eq!(fast["mode"], "fast");
    let mut expected = binding["receipt"].clone();
    expected["execution"] = "carried".into();
    expected["carried_from"] = source.clone();
    let carried = |report: &Value| {
        assert_eq!(report["counts"]["verified"], 1);
        let mut actual = report["verifiers"][GUI_FIXTURE_ID].clone();
        assert!(actual["receipt_age_seconds"].is_u64());
        actual["receipt_age_seconds"] = 0.into();
        assert_eq!(actual, expected);
    };
    carried(&fast);
    let filtered = super::run_in(
        root,
        Some("cli"),
        Some("cli.item-0"),
        None,
        VerifierOptions {
            mode: RunMode::Fast,
            ..jobs(2)
        },
        HeatmapOptions::default(),
    )
    .unwrap();
    assert_eq!(filtered["area_filter"], "cli");
    assert_eq!(filtered["id_filter"], "cli.item-0");
    carried(&filtered);
    assert_eq!(read_json(&root.join("parity/REPORT.json")).unwrap(), fast);
    assert_eq!(
        read_json(&root.join("parity/.receipts/gui.json")).unwrap(),
        store
    );
    let markdown = fs::read_to_string(root.join("parity/REPORT.md")).unwrap();
    assert!(markdown.contains(&format!(
        "gui-proof:edit — passed (carried from full run {}, {})",
        source["id"].as_str().unwrap(),
        source["date"].as_str().unwrap()
    )));
    assert_eq!(fs::read_to_string(root.join("gui-runs")).unwrap(), "edit\n");
    assert!(
        fs::read_to_string(&readme)
            .unwrap()
            .contains("1 verified · 0 partial · 0 open")
    );
    assert!(
        fs::read_to_string(&svg)
            .unwrap()
            .contains(r##"fill="#F0884A""##)
    );
    let cache = root.join("parity/REPORT.json");
    let cached = || {
        run_in(
            root,
            None,
            None,
            None,
            HeatmapOptions {
                from_report: Some(&cache),
                ..heatmap()
            },
        )
    };
    assert_eq!(cached().unwrap()["counts"]["verified"], 1);
    let ignored_harness_input = root.join("tools/gui-proof/local_steps.py");
    fs::write(
        root.join(".git/info/exclude"),
        "tools/gui-proof/local_steps.py\n",
    )
    .unwrap();
    fs::write(&ignored_harness_input, "NAMES = {'edit'}\n").unwrap();
    assert!(
        cached()
            .unwrap_err()
            .to_string()
            .contains("carried GUI receipts")
    );
    fs::remove_file(ignored_harness_input).unwrap();
    assert_eq!(cached().unwrap()["counts"]["verified"], 1);
    fs::remove_file(root.join("parity/.receipts/gui.json")).unwrap();
    assert!(
        cached()
            .unwrap_err()
            .to_string()
            .contains("carried GUI receipts")
    );
}

fn assert_stale(report: &Value, id: &str, reason: &str) {
    let receipt = &report["verifiers"][id];
    assert_eq!(receipt["outcome"], "stale-gui", "{receipt}");
    assert!(
        receipt["detail"].as_str().unwrap().contains(reason),
        "{receipt}"
    );
    assert!(receipt.get("carried_from").is_none(), "{receipt}");
}

#[test]
fn fast_parity_checks_renderer_sources_and_the_obligations_verifier_list() {
    let scratch = scratch();
    let root = &scratch.0;
    fast_fixture(root);
    let renderer = root.join("tools/code-render/preview.mjs");
    fs::create_dir_all(renderer.parent().unwrap()).unwrap();
    fs::write(&renderer, "original renderer").unwrap();
    let node = "node:proof.test.mjs::proof";
    fs::write(
        root.join("proof.test.mjs"),
        "import test from 'node:test'; test('proof', () => {});",
    )
    .unwrap();
    let full = run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    assert_eq!(full["counts"]["verified"], 1);
    let fast = || fast_parity(root, HeatmapOptions::default());

    fs::write(&renderer, "changed renderer").unwrap();
    let report = fast();
    assert_eq!(report["counts"]["verified"], 0);
    assert_stale(&report, GUI_FIXTURE_ID, "GUI-proof harness hash changed");
    fs::write(&renderer, "original renderer").unwrap();
    assert_eq!(fast()["counts"]["verified"], 1);

    write_test_ledger(root, [vec![GUI_FIXTURE_ID.into(), node.into()]]);
    let report = fast();
    assert_eq!(report["verifiers"][node]["outcome"], "passed");
    assert_eq!(report["counts"]["verified"], 0);
    assert_stale(
        &report,
        GUI_FIXTURE_ID,
        "GUI verifier obligation bindings changed",
    );
}

#[test]
fn fast_parity_fingerprints_ignored_renderer_dependencies() {
    let scratch = scratch();
    let root = &scratch.0;
    fast_fixture(root);
    fs::write(root.join(".git/info/exclude"), "node_modules/\n").unwrap();
    let dependency = root.join("tools/code-render/node_modules/example/index.js");
    fs::create_dir_all(dependency.parent().unwrap()).unwrap();
    fs::write(&dependency, "original installed dependency").unwrap();
    let full = run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    assert_eq!(full["counts"]["verified"], 1);
    let fast = || fast_parity(root, HeatmapOptions::default());
    assert_eq!(fast()["counts"]["verified"], 1);
    fs::write(&dependency, "changed installed dependency").unwrap();
    let report = fast();
    assert_eq!(report["counts"]["verified"], 0);
    assert_stale(&report, GUI_FIXTURE_ID, "GUI-proof harness hash changed");
}

#[test]
fn fast_parity_invalidates_replaced_gui_tool() {
    const ROOT: &str = "PLASTIC_PARITY_GUI_TOOL_REPRO_ROOT";
    if let Some(root) = std::env::var_os(ROOT) {
        let root = Path::new(&root);
        fast_fixture(root);
        let full = run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
        assert_eq!(full["counts"]["verified"], 1);
        fs::write(root.join("tool-bin/swiftc"), "#!/bin/sh\nexit 1\n").unwrap();
        let report = fast_parity(root, HeatmapOptions::default());
        assert_eq!(report["counts"]["verified"], 0);
        assert_stale(&report, GUI_FIXTURE_ID, "GUI-proof harness hash changed");
        assert_eq!(fs::read_to_string(root.join("gui-runs")).unwrap(), "edit\n");
        return;
    }

    let scratch = scratch();
    let root = &scratch.0;
    let bin = root.join("tool-bin");
    fs::create_dir_all(&bin).unwrap();
    let swiftc = bin.join("swiftc");
    fs::write(&swiftc, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&swiftc, fs::Permissions::from_mode(0o700)).unwrap();
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "parity::tests::fast_parity_invalidates_replaced_gui_tool",
            "--nocapture",
        ])
        .env(ROOT, root)
        .env("PATH", {
            let mut paths = vec![bin];
            paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
            std::env::join_paths(paths).unwrap()
        })
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "child test failed\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn fast_parity_rejects_v2_receipt_store() {
    let scratch = scratch();
    let root = &scratch.0;
    fast_fixture(root);
    run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    let path = root.join("parity/.receipts/gui.json");
    let mut store = read_json(&path).unwrap();
    store["full_run"]["version"] = 2.into();
    fs::write(&path, serde_json::to_vec(&store).unwrap()).unwrap();
    let report = fast_parity(root, HeatmapOptions::default());
    assert_eq!(report["counts"]["verified"], 0);
    assert_stale(&report, GUI_FIXTURE_ID, "Unsupported receipt store version");
}

#[test]
fn filtered_gui_pass_does_not_seed_the_full_run_store() {
    let scratch = scratch();
    let root = &scratch.0;
    fast_fixture(root);
    let filtered = run_in(root, Some("cli"), None, None, HeatmapOptions::default()).unwrap();
    assert_eq!(filtered["counts"]["verified"], 1);
    let report = fast_parity(root, HeatmapOptions::default());
    assert_eq!(report["counts"]["verified"], 0);
    assert_stale(&report, GUI_FIXTURE_ID, "full-run GUI receipt store");
}

#[test]
fn cached_full_report_rechecks_gui_receipts_after_ignored_runtime_changes() {
    let scratch = scratch();
    let root = &scratch.0;
    fast_fixture(root);
    fs::write(root.join(".git/info/exclude"), "node_modules/\n").unwrap();
    let dependency = root.join("tools/code-render/node_modules/example/index.js");
    fs::create_dir_all(dependency.parent().unwrap()).unwrap();
    fs::write(&dependency, "original installed dependency").unwrap();
    let full = run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    assert_eq!(full["counts"]["verified"], 1);
    let report = root.join("parity/REPORT.json");
    let cached = || {
        run_in(
            root,
            None,
            None,
            None,
            HeatmapOptions {
                from_report: Some(&report),
                ..HeatmapOptions::default()
            },
        )
    };
    assert_eq!(cached().unwrap()["counts"]["verified"], 1);
    fs::write(&dependency, "changed installed dependency").unwrap();
    assert!(cached().unwrap_err().to_string().contains("GUI receipts"));
}

#[test]
fn fast_parity_distinguishes_identical_rebuilds_from_backdated_source_edits() {
    let scratch = scratch();
    let root = &scratch.0;
    let source = root.join("crates/plastic-media/src/lib.rs");
    fs::create_dir_all(source.parent().unwrap()).unwrap();
    fs::write(&source, "original source").unwrap();
    fast_fixture(root);
    let binary = root.join(PREVIEW_BINARY);
    let full = run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    assert_eq!(full["counts"]["verified"], 1);
    let fast = || fast_parity(root, HeatmapOptions::default());
    fs::write(&binary, fs::read(&binary).unwrap()).unwrap();
    assert_eq!(fast()["counts"]["verified"], 1);
    fs::write(&source, "changed source").unwrap();
    fs::File::open(&source)
        .unwrap()
        .set_times(fs::FileTimes::new().set_modified(std::time::UNIX_EPOCH))
        .unwrap();
    let report = fast();
    assert_eq!(report["counts"]["verified"], 0);
    assert_stale(&report, GUI_FIXTURE_ID, "GUI editor source hash changed");
    let full = run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    assert_eq!(full["verifiers"][GUI_FIXTURE_ID]["outcome"], "not-runnable");
    assert_eq!(full["counts"]["verified"], 0);
    assert_eq!(fs::read_to_string(root.join("gui-runs")).unwrap(), "edit\n");
    assert_eq!(fast()["counts"]["verified"], 0);
}

#[test]
fn full_run_that_fails_to_publish_never_supplies_gui_passes() {
    let scratch = scratch();
    let root = &scratch.0;
    fast_fixture(root);
    let full = run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    assert_eq!(full["counts"]["verified"], 1);
    let readme = root.join("README.md");
    fs::write(&readme, "<!-- parity:start -->\n").unwrap();
    let error = run_in(
        root,
        None,
        None,
        None,
        HeatmapOptions {
            readme: Some(&readme),
            ..HeatmapOptions::default()
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("README needs"), "{error}");
    let report = fast_parity(root, HeatmapOptions::default());
    assert_eq!(report["counts"]["verified"], 0);
    assert_stale(&report, GUI_FIXTURE_ID, "No receipt for verifier");
}

#[test]
fn fast_parity_rejects_a_gui_store_replaced_during_validation() {
    let scratch = scratch();
    let root = &scratch.0;
    fast_fixture(root);
    let preview = root.join(PREVIEW_BINARY);
    let mut script = fs::read_to_string(&preview).unwrap();
    script.push_str(
        "set -e\nif [ -f target/new-gui.json ]; then\n    mv target/new-gui.json parity/.receipts/gui.json\nfi\n",
    );
    fs::write(preview, script).unwrap();

    let store = root.join("parity/.receipts/gui.json");
    let full = || run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    assert_eq!(full()["counts"]["verified"], 1);
    let old = fs::read(&store).unwrap();
    assert_eq!(full()["counts"]["verified"], 1);
    let new = read_json(&store).unwrap();
    let old_json: Value = serde_json::from_slice(&old).unwrap();
    let latest_source = &new["full_run"]["source_run"];
    assert_ne!(*latest_source, old_json["full_run"]["source_run"]);
    fs::rename(&store, root.join("target/new-gui.json")).unwrap();
    fs::write(&store, old).unwrap();

    let report = fast_parity(root, HeatmapOptions::default());
    assert_eq!(read_json(&store).unwrap(), new);
    assert_eq!(report["counts"]["partial"], 1);
    assert_stale(
        &report,
        GUI_FIXTURE_ID,
        "GUI receipt store changed during validation",
    );

    let report = fast_parity(root, HeatmapOptions::default());
    assert_eq!(report["counts"]["verified"], 1);
    assert_eq!(
        report["verifiers"][GUI_FIXTURE_ID]["carried_from"],
        *latest_source
    );
    assert_eq!(
        fs::read_to_string(root.join("gui-runs")).unwrap(),
        "edit\nedit\n"
    );
}

#[test]
fn overlapping_full_runs_do_not_expose_a_previous_gui_pass() {
    let scratch = scratch();
    let root = &scratch.0;
    fast_fixture(root);
    let script = root.join("tools/gui-proof/run.py");
    let mut body = fs::read_to_string(&script).unwrap();
    body.push_str(
        r#"
import time
pause = Path('target/pause-gui')
if pause.exists():
    Path('target/gui-paused').touch()
    for _ in range(4500):
        if not pause.exists():
            break
        time.sleep(0.02)
    else:
        raise RuntimeError('test did not release the GUI runner')
    Path('target/failed-scratch').write_text(__import__('os').environ['TMPDIR'])
    raise SystemExit(1)
"#,
    );
    fs::write(script, body).unwrap();
    let full = || run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    assert_eq!(full()["counts"]["verified"], 1);
    let pause = root.join("target/pause-gui");
    fs::write(&pause, "").unwrap();
    std::thread::scope(|scope| {
        let first = scope.spawn(full);
        let deadline = Instant::now() + Duration::from_secs(30);
        while !root.join("target/gui-paused").exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        if !root.join("target/gui-paused").exists() {
            fs::remove_file(&pause).unwrap();
            panic!("first full run did not reach the GUI fixture");
        }
        let second = scope.spawn(full);
        let report = fast_parity(root, HeatmapOptions::default());
        let invocations = fs::read_to_string(root.join("gui-runs")).unwrap();
        fs::remove_file(&pause).unwrap();
        assert_eq!(
            invocations, "edit\nedit\n",
            "a second full GUI run entered while the first was paused",
        );
        assert_stale(&report, GUI_FIXTURE_ID, "No receipt for verifier");
        assert_eq!(first.join().unwrap()["counts"]["verified"], 0);
        let _retained = Scratch(PathBuf::from(
            fs::read_to_string(root.join("target/failed-scratch")).unwrap(),
        ));
        assert_eq!(second.join().unwrap()["counts"]["verified"], 1);
    });
}

#[test]
fn fast_parity_invalidates_binary_harness_inputs_and_command_independently() {
    let scratch = scratch();
    let root = &scratch.0;
    fast_fixture(root);
    let full = run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    assert_eq!(full["counts"]["verified"], 1);
    for (path, reason) in [
        (
            "target/release/plastic-preview",
            "GUI editor binary hash changed",
        ),
        ("tools/gui-proof/run.py", "GUI-proof harness hash changed"),
        (
            "target/release/plastic",
            "GUI verifier input fingerprint changed",
        ),
    ] {
        let path = root.join(path);
        let original = fs::read(&path).unwrap();
        fs::write(&path, b"different bytes").unwrap();
        let report = fast_parity(root, HeatmapOptions::default());
        assert_stale(&report, GUI_FIXTURE_ID, reason);
        assert_eq!(report["items"][0]["effective_status"], "partial");
        assert_eq!(report["counts"]["verified"], 0);
        fs::write(path, original).unwrap();
    }
    let mut row = entry(Status::Verified, &[GUI_FIXTURE_ID]);
    row.verifiers[0].cmd = Some("python3 tools/gui-proof/run.py --only edit".into());
    heatmap_ledger(root, &row);
    let report = fast_parity(root, HeatmapOptions::default());
    assert_stale(&report, GUI_FIXTURE_ID, "GUI verifier command changed");
    assert_eq!(report["counts"]["verified"], 0);
    assert_eq!(fs::read_to_string(root.join("gui-runs")).unwrap(), "edit\n");
}

#[test]
fn fast_parity_keeps_missing_new_and_corrupt_gui_receipts_open() {
    let scratch = scratch();
    let root = &scratch.0;
    fast_fixture(root);
    let fast = || fast_parity(root, HeatmapOptions::default());
    let report = fast();
    assert_stale(&report, GUI_FIXTURE_ID, "full-run GUI receipt store");
    assert_eq!(report["counts"]["partial"], 1);
    run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    let new = "gui:new";
    write_test_ledger(root, [vec![GUI_FIXTURE_ID.into()], vec![new.into()]]);
    let report = fast();
    assert_stale(&report, new, "No receipt for verifier");
    assert_eq!(report["verifiers"][GUI_FIXTURE_ID]["outcome"], "passed");
    assert_eq!(report["items"][1]["effective_status"], "partial");
    let path = root.join("parity/.receipts/gui.json");
    let mut corrupt = read_json(&path).unwrap();
    corrupt["full_run"]["source_run"]["date"] = "incorrect but valid JSON".into();
    for bytes in [b"{".to_vec(), serde_json::to_vec(&corrupt).unwrap()] {
        fs::write(&path, bytes).unwrap();
        let report = fast();
        assert_stale(
            &report,
            GUI_FIXTURE_ID,
            "Corrupt full-run GUI receipt store",
        );
        assert_eq!(report["counts"]["partial"], 2);
    }
    assert_eq!(fs::read_to_string(root.join("gui-runs")).unwrap(), "edit\n");
}

#[test]
fn fast_parity_carries_cargo_and_node_until_inputs_change() {
    let scratch = cargo_fixture();
    let root = &scratch.0;
    let cargo = "cargo:parity-fixture::proof::test";
    let node = "node:proof.test.mjs::proof";
    fs::write(
        root.join("tests/proof.rs"),
        r#"#[test]
fn test() { assert!(!std::path::Path::new("fail-fresh").exists()); }"#,
    )
    .unwrap();
    fs::write(
        root.join("proof.test.mjs"),
        "import test from 'node:test'; import { existsSync } from 'node:fs'; import assert from 'node:assert/strict'; test('proof', () => assert.equal(existsSync('fail-fresh'), false));",
    ).unwrap();
    write_test_ledger(root, [vec![cargo.into()], vec![node.into()]]);
    assert_eq!(
        fast_parity(root, HeatmapOptions::default())["counts"]["verified"],
        2
    );
    let unchanged = fast_parity(root, HeatmapOptions::default());
    assert_eq!(executions(&unchanged, &[cargo, node]), ["carried"; 2]);
    fs::write(
        root.join("tests/proof.rs"),
        "#[test] fn test() { panic!(); }",
    )
    .unwrap();
    fs::write(
        root.join("proof.test.mjs"),
        "import test from 'node:test'; test('proof', () => { throw Error(); });",
    )
    .unwrap();
    let report = fast_parity(root, HeatmapOptions::default());
    assert_eq!(report["verifiers"][cargo]["outcome"], "failed");
    assert_eq!(report["verifiers"][node]["outcome"], "failed");
    assert_eq!(report["counts"]["partial"], 2);
}

const CARRY_CARGO: &str = "cargo:plastic-cli::parity_tsx_render::render";
const CARRY_PEER: &str = "cargo:plastic-cli::graphic_gate::render";
const CARRY_DOCS: &str = "node:tools/code-render/docs.test.mjs::proof";
const CARRY_NODE: &str = "node:tools/code-render/determinism.test.mjs::proof";

fn profiled_node(root: &Path, path: &str, label: &str) {
    fs::create_dir_all(root.join("tools/code-render")).unwrap();
    fs::create_dir_all(root.join("target/release")).unwrap();
    fs::write(root.join(CLI_BINARY), "first release binary").unwrap();
    fs::write(
        root.join(path),
        format!(
            r#"import test from 'node:test';
import assert from 'node:assert/strict';
import {{ appendFileSync, existsSync }} from 'node:fs';
test('proof', () => {{
  appendFileSync('target/node-runs', '{label}\n');
  assert.equal(existsSync('target/fail'), false);
}});"#
        ),
    )
    .unwrap();
}

fn executions(report: &Value, ids: &[&str]) -> Vec<String> {
    ids.iter()
        .map(|&id| {
            report["verifiers"][id]["execution"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}

#[test]
fn incremental_cargo_keys_follow_path_dependencies_not_other_crates() {
    let scratch = scratch();
    let root = &scratch.0;
    fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nresolver = \"3\"\nmembers = [\"a\", \"b\", \"support\"]\n",
    )
    .unwrap();
    fs::write(root.join(".parity-test-cargo-fixture"), "").unwrap();
    let embedded = root.join("skills/plastic-chat/SKILL.md");
    fs::create_dir_all(embedded.parent().unwrap()).unwrap();
    fs::write(&embedded, "known").unwrap();
    for name in ["a", "b", "support"] {
        fs::create_dir_all(root.join(name).join("src")).unwrap();
        let dependency = if name == "a" {
            "\n[dependencies]\nsupport = { package = \"plastic-cli\", path = \"../support\" }\n"
        } else {
            ""
        };
        let package = if name == "support" {
            "plastic-cli"
        } else {
            name
        };
        fs::write(root.join(name).join("Cargo.toml"), format!(
            "[package]\nname = \"{package}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n{dependency}"
        )).unwrap();
        let source = match name {
            "a" => {
                "#[test] fn proof() { assert_eq!(support::value(), 1); assert_eq!(support::DOC, \"known\"); }"
            }
            "b" => "#[test] fn proof() {}",
            _ => {
                "pub fn value() -> u32 { 1 } pub const DOC: &str = include_str!(\"../../skills/plastic-chat/SKILL.md\");"
            }
        };
        fs::write(root.join(name).join("src/lib.rs"), source).unwrap();
    }
    fs::write(root.join("Cargo.lock"), "version = 4\n\n[[package]]\nname = \"a\"\nversion = \"0.1.0\"\ndependencies = [\"plastic-cli\"]\n\n[[package]]\nname = \"b\"\nversion = \"0.1.0\"\n\n[[package]]\nname = \"plastic-cli\"\nversion = \"0.1.0\"\n").unwrap();
    let ids = ["cargo:a::lib::proof", "cargo:b::lib::proof"];
    write_test_ledger(root, ids.map(|id| vec![id.into()]));
    let run = || incremental(root, FIXTURE_TIMEOUT, HeatmapOptions::default());
    assert_eq!(executions(&run(), &ids), ["ran", "ran"]);
    assert_eq!(executions(&run(), &ids), ["carried", "carried"]);
    fs::write(&embedded, "changed embedded skill").unwrap();
    let changed = run();
    assert_eq!(executions(&changed, &ids), ["ran", "carried"]);
    assert_eq!(changed["verifiers"][ids[0]]["outcome"], "failed");
    fs::write(&embedded, "known").unwrap();
    assert_eq!(run()["counts"]["verified"], 2);
    fs::write(
        root.join("support/src/lib.rs"),
        "pub fn value() -> u32 { 2 } pub const DOC: &str = include_str!(\"../../skills/plastic-chat/SKILL.md\");",
    )
    .unwrap();
    let changed = run();
    assert_eq!(executions(&changed, &ids), ["ran", "carried"]);
    assert_eq!(changed["verifiers"][ids[0]]["outcome"], "failed");
    assert_eq!(changed["items"][0]["needs_reproof"], true);
    assert_eq!(changed["counts"]["verified"], 1);
    assert_eq!(executions(&run(), &ids), ["ran", "carried"]);
}

#[test]
fn incremental_cargo_keys_follow_shared_test_modules_and_generated_files() {
    let scratch = cargo_fixture();
    let root = &scratch.0;
    let manifest = root.join("Cargo.toml");
    fs::write(
        &manifest,
        format!(
            "{}\n[features]\ndefault = ['used']\nused = []\n",
            fs::read_to_string(&manifest).unwrap()
        ),
    )
    .unwrap();
    let module = root.join("tests/support.rs");
    fs::write(&module, "pub const EXPECTED: &str = \"generated\";").unwrap();
    let build = root.join("build.rs");
    let fixture_source = root.join("fixture-source");
    fs::write(&fixture_source, "generated").unwrap();
    let build_script = r#"
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=fixture-source");
    let out = std::env::var("OUT_DIR").unwrap();
    std::fs::copy("fixture-source", std::path::Path::new(&out).join("fixture")).unwrap();
}
"#;
    fs::write(&build, build_script).unwrap();
    fs::write(
        root.join("tests/with_support.rs"),
        r#"
#[path = "support.rs"]
mod value;
#[test] fn proof() {
    assert!(cfg!(feature = "used"));
    let out = std::path::Path::new(env!("OUT_DIR"));
    assert_eq!(std::fs::read_to_string(out.join("fixture")).unwrap(), value::EXPECTED);
    std::fs::write("generated-path", out.join("fixture").as_os_str().as_encoded_bytes()).unwrap();
}
"#,
    )
    .unwrap();
    let id = "cargo:parity-fixture::with_support::proof";
    write_test_ledger(root, [vec![id.into()]]);
    let run = || incremental(root, FIXTURE_TIMEOUT, HeatmapOptions::default());
    assert_eq!(run()["counts"]["verified"], 1);
    assert_eq!(executions(&run(), &[id]), ["carried"]);

    fs::write(&build, format!("{build_script}\n// changed build.rs only")).unwrap();
    assert_eq!(executions(&run(), &[id]), ["ran"]);
    assert_eq!(executions(&run(), &[id]), ["carried"]);

    fs::write(&fixture_source, "changed generator input").unwrap();
    let changed = run();
    assert_eq!(executions(&changed, &[id]), ["ran"]);
    assert_eq!(changed["verifiers"][id]["outcome"], "failed");
    fs::write(&fixture_source, "generated").unwrap();
    assert_eq!(run()["counts"]["verified"], 1);
    assert_eq!(executions(&run(), &[id]), ["carried"]);

    let generated = fs::read_to_string(root.join("generated-path")).unwrap();
    fs::write(generated, "edited output").unwrap();
    let changed = run();
    assert_eq!(executions(&changed, &[id]), ["ran"]);
    assert_eq!(changed["verifiers"][id]["outcome"], "failed");

    fs::write(&module, "pub const EXPECTED: &str = \"edited output\";").unwrap();
    assert_eq!(run()["counts"]["verified"], 1);
    assert_eq!(executions(&run(), &[id]), ["carried"]);
    fs::write(&module, "pub const EXPECTED: &str = \"wrong\";").unwrap();
    let changed = run();
    assert_eq!(executions(&changed, &[id]), ["ran"]);
    assert_eq!(changed["verifiers"][id]["outcome"], "failed");

    fs::write(&module, "pub const EXPECTED: &str = \"generated\";").unwrap();
    fs::write(&build, build_script).unwrap();
    assert_eq!(run()["counts"]["verified"], 1);
    assert_eq!(executions(&run(), &[id]), ["carried"]);
    let features = fs::read_to_string(&manifest).unwrap();
    fs::write(
        &manifest,
        features.replace("default = ['used']", "default = []"),
    )
    .unwrap();
    let changed = run();
    assert_eq!(executions(&changed, &[id]), ["ran"]);
    assert_eq!(changed["verifiers"][id]["outcome"], "failed");
}

fn incremental(root: &Path, timeout: Duration, heatmap: HeatmapOptions<'_>) -> Value {
    super::run_with_timeout(
        root,
        None,
        None,
        Some(&root.join("proof.md")),
        VerifierOptions {
            mode: RunMode::Incremental,
            ..jobs(2)
        },
        heatmap,
        timeout,
    )
    .unwrap()
}

#[test]
fn incremental_keeps_publishing_when_a_test_fails_or_times_out() {
    let scratch = scratch();
    let root = &scratch.0;
    init_heatmap_checkout(root);
    let ids = [
        "node:changed.test.mjs::proof",
        "node:slow.test.mjs::proof",
        "node:peer.test.mjs::proof",
    ];
    write_test_ledger(root, ids.map(|id| vec![id.into()]));
    fs::create_dir(root.join("modules")).unwrap();
    fs::write(root.join("modules/leaf.mjs"), "export const pass = true;").unwrap();
    fs::write(
        root.join("modules/reexport.mjs"),
        "export { pass } from './leaf.mjs';",
    )
    .unwrap();
    fs::write(root.join("changed.test.mjs"), "import test from 'node:test'; import { pass } from './modules/reexport.mjs'; test('proof', () => { if (!pass) throw Error(); });").unwrap();
    for file in ["slow", "peer"] {
        fs::write(
            root.join(format!("{file}.test.mjs")),
            "import test from 'node:test'; test('proof', () => {});",
        )
        .unwrap();
    }
    assert_eq!(
        incremental(root, FIXTURE_TIMEOUT, HeatmapOptions::default())["counts"]["verified"],
        3
    );
    fs::write(root.join("modules/leaf.mjs"), "export const pass = false;").unwrap();
    fs::write(root.join("slow.test.mjs"), "import test from 'node:test'; test('proof', () => new Promise(resolve => setTimeout(resolve, 30_000)));").unwrap();
    let svg = root.join("proof.svg");
    let report = incremental(
        root,
        Duration::from_secs(3),
        HeatmapOptions {
            svg: Some(&svg),
            ..HeatmapOptions::default()
        },
    );
    assert_eq!(executions(&report, &ids), ["ran", "ran", "carried"]);
    assert_eq!(report["verifiers"][ids[0]]["outcome"], "failed");
    assert_eq!(report["verifiers"][ids[1]]["detail"], "Verifier timed out");
    assert_eq!(report["counts"]["partial"], 2);
    assert_eq!(report["counts"]["verified"], 1);
    assert_eq!(read_json(&root.join("proof.json")).unwrap(), report);
    assert_eq!(
        fs::read_to_string(root.join("proof.md"))
            .unwrap()
            .matches("needs re-proof")
            .count(),
        2
    );
    assert_eq!(
        fs::read_to_string(svg)
            .unwrap()
            .matches("opacity=\"0.45\"")
            .count(),
        2
    );
}

#[test]
fn incremental_node_key_follows_a_runtime_url_fixture() {
    let scratch = scratch();
    let root = &scratch.0;
    let ids = ["node:reader.test.mjs::proof", "node:peer.test.mjs::proof"];
    write_test_ledger(root, ids.map(|id| vec![id.into()]));
    fs::write(root.join("reader.test.mjs"), r#"
import test from 'node:test';
import { strictEqual } from 'node:assert';
import { readFileSync } from 'node:fs';
test('proof', () => strictEqual(readFileSync(new URL('./fixture.txt', import.meta.url), 'utf8'), 'valid'));
"#).unwrap();
    fs::write(
        root.join("peer.test.mjs"),
        "import test from 'node:test'; test('proof', () => {});",
    )
    .unwrap();
    let fixture = root.join("fixture.txt");
    fs::write(&fixture, "valid").unwrap();
    let run = || incremental(root, FIXTURE_TIMEOUT, HeatmapOptions::default());
    assert_eq!(run()["counts"]["verified"], 2);
    assert_eq!(executions(&run(), &ids), ["carried", "carried"]);
    fs::write(fixture, "invalid").unwrap();
    let changed = run();
    assert_eq!(executions(&changed, &ids), ["ran", "carried"]);
    assert_eq!(changed["verifiers"][ids[0]]["outcome"], "failed");
}

#[test]
fn incremental_cargo_key_follows_the_contents_of_an_environment_path() {
    const MARKER: &str = "PLASTIC_ENV_PATH_TEST_CHILD";
    const PATH_VAR: &str = "PLASTIC_FIXTURE_MEDIA";
    if std::env::var_os(MARKER).is_none() {
        let fixture = scratch();
        let path = fixture.0.join("media");
        fs::write(&path, "valid").unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "parity::tests::incremental_cargo_key_follows_the_contents_of_an_environment_path",
            ])
            .env(MARKER, "1")
            .env(PATH_VAR, path)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{stdout}"
        );
        return;
    }
    let fixture = cargo_fixture();
    let root = &fixture.0;
    for name in ["Cargo.toml", "Cargo.lock"] {
        let path = root.join(name);
        fs::write(
            &path,
            fs::read_to_string(&path)
                .unwrap()
                .replace("parity-fixture", "plastic-media"),
        )
        .unwrap();
    }
    fs::write(
        root.join("src/lib.rs"),
        r#"
#[test] fn proof() {
    let path = std::env::var_os("PLASTIC_FIXTURE_MEDIA").unwrap();
    assert_eq!(std::fs::read_to_string(path).unwrap(), "valid");
}
"#,
    )
    .unwrap();
    let id = "cargo:plastic-media::lib::proof";
    write_test_ledger(root, [vec![id.into()]]);
    let run = || incremental(root, FIXTURE_TIMEOUT, HeatmapOptions::default());
    assert_eq!(run()["counts"]["verified"], 1);
    assert_eq!(executions(&run(), &[id]), ["carried"]);
    fs::write(std::env::var_os(PATH_VAR).unwrap(), "invalid").unwrap();
    let changed = run();
    assert_eq!(executions(&changed, &[id]), ["ran"]);
    assert_eq!(changed["verifiers"][id]["outcome"], "failed");
}

#[test]
fn incremental_gui_keys_follow_the_selected_step_file() {
    let scratch = scratch();
    let root = &scratch.0;
    fast_fixture(root);
    let ids = ["gui:step-one", "gui:step-two"];
    write_test_ledger(root, ids.map(|id| vec![id.into()]));
    let first = root.join("tools/gui-proof/first_steps.py");
    fs::write(&first, "NAMES = {'step-one'}\n").unwrap();
    fs::write(
        root.join("tools/gui-proof/second_steps.py"),
        "NAMES = {'step-two'}\n",
    )
    .unwrap();
    let run = || incremental(root, FIXTURE_TIMEOUT, HeatmapOptions::default());
    assert_eq!(executions(&run(), &ids), ["ran", "ran"]);
    assert_eq!(executions(&run(), &ids), ["carried", "carried"]);
    fs::write(&first, "NAMES = {'step-one'}\n# Changed proof").unwrap();
    let updated = run();
    assert_eq!(executions(&updated, &ids), ["ran", "carried"]);
    assert_eq!(updated["counts"]["verified"], 2);
}

#[test]
fn incremental_gui_key_follows_its_historical_reference() {
    let scratch = scratch();
    let root = &scratch.0;
    fast_fixture(root);
    let ids = ["gui:fit-overview", GUI_FIXTURE_ID];
    write_test_ledger(root, ids.map(|id| vec![id.into()]));
    let refs = root.join(".local/ui-ref");
    fs::create_dir_all(&refs).unwrap();
    let legacy = refs.join(plastic_core::format_ids::LEGACY_GUI_REFERENCE);
    fs::write(&legacy, "first reference").unwrap();
    let run = || incremental(root, FIXTURE_TIMEOUT, HeatmapOptions::default());
    assert_eq!(executions(&run(), &ids), ["ran", "ran"]);
    assert_eq!(executions(&run(), &ids), ["carried", "carried"]);
    fs::write(&legacy, "replacement legacy reference").unwrap();
    assert_eq!(executions(&run(), &ids), ["ran", "carried"]);

    let neutral = refs.join("reference-now.png");
    fs::write(&neutral, "neutral reference").unwrap();
    assert_eq!(executions(&run(), &ids), ["ran", "carried"]);
    fs::write(&legacy, "unselected legacy reference").unwrap();
    assert_eq!(executions(&run(), &ids), ["carried", "carried"]);
    fs::write(&neutral, "replacement neutral reference").unwrap();
    assert_eq!(executions(&run(), &ids), ["ran", "carried"]);
    fs::remove_file(neutral).unwrap();
    assert_eq!(executions(&run(), &ids), ["ran", "carried"]);
}

#[test]
fn incremental_withholds_a_pass_carried_before_its_input_changed() {
    let scratch = scratch();
    let root = &scratch.0;
    let ids = ["node:peer.test.mjs::proof", "node:writer.test.mjs::proof"];
    write_test_ledger(root, ids.map(|id| vec![id.into()]));
    let peer = root.join("peer.test.mjs");
    let writer = root.join("writer.test.mjs");
    let body = "import test from 'node:test'; import { appendFileSync } from 'node:fs'; test('proof', () => appendFileSync('peer-runs', 'ran\\n'));";
    fs::write(&peer, body).unwrap();
    fs::write(&writer, "import test from 'node:test'; test('proof', () => {});").unwrap();
    let run = || incremental(root, FIXTURE_TIMEOUT, HeatmapOptions::default());
    assert_eq!(run()["counts"]["verified"], 2);
    fs::write(&writer, "import test from 'node:test'; import { appendFileSync } from 'node:fs'; test('proof', () => appendFileSync('peer.test.mjs', '\\n// changed during proof'));").unwrap();
    let changed = run();
    assert_eq!(executions(&changed, &ids), ["ran", "ran"]);
    assert_eq!(changed["verifiers"][ids[0]]["outcome"], "passed");
    assert_eq!(changed["counts"]["verified"], 2);
    assert_eq!(
        fs::read_to_string(root.join("peer-runs")).unwrap(),
        "ran\nran\n"
    );
    assert_eq!(executions(&run(), &ids), ["carried", "carried"]);
}

#[test]
fn fast_parity_carries_heavy_passes_and_refreshes_only_changed_inputs() {
    if !isolated_receipt_test("fast_parity_carries_heavy_passes_and_refreshes_only_changed_inputs")
    {
        return;
    }
    let scratch = cargo_fixture();
    let root = &scratch.0;
    init_heatmap_checkout(root);
    for path in ["Cargo.toml", "Cargo.lock"] {
        let file = root.join(path);
        let content = fs::read_to_string(&file).unwrap();
        fs::write(file, content.replace("parity-fixture", "plastic-cli")).unwrap();
    }
    let mut manifest = fs::OpenOptions::new()
        .append(true)
        .open(root.join("Cargo.toml"))
        .unwrap();
    writeln!(
        manifest,
        "\n[[bin]]\nname = \"plastic\"\npath = \"src/main.rs\""
    )
    .unwrap();
    fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
    for (file, tag) in [("parity_tsx_render", "tsx"), ("graphic_gate", "graphics")] {
        fs::write(
            root.join(format!("tests/{file}.rs")),
            format!(
                r#"
#[test] fn render() {{
    use std::io::Write;
    let mut runs = std::fs::OpenOptions::new().create(true).append(true)
        .open("target/cargo-runs").unwrap();
    writeln!(runs, "{tag}").unwrap();
}}"#
            ),
        )
        .unwrap();
    }
    profiled_node(root, "tools/code-render/docs.test.mjs", "docs");
    profiled_node(
        root,
        "tools/code-render/determinism.test.mjs",
        "determinism",
    );
    let contract = root.join("parity/contracts/tsx.toml");
    fs::create_dir_all(contract.parent().unwrap()).unwrap();
    fs::write(&contract, "snippet = 'before'").unwrap();
    let ids = [CARRY_CARGO, CARRY_PEER, CARRY_DOCS, CARRY_NODE];
    write_test_ledger(root, ids.map(|id| vec![id.into()]));

    let full = run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    assert_eq!(full["counts"]["verified"], 4, "{full}");
    assert_eq!(executions(&full, &ids), ["ran"; 4]);
    let fast = || fast_parity(root, HeatmapOptions::default());
    let unchanged = fast();
    assert_eq!(executions(&unchanged, &ids), ["carried"; 4]);
    assert_eq!(unchanged["counts"], full["counts"]);
    let source = &unchanged["verifiers"][CARRY_CARGO]["carried_from"];
    assert!(source["id"].as_str().is_some());
    assert!(unchanged["verifiers"][CARRY_CARGO]["receipt_age_seconds"].is_u64());

    fs::write(root.join(WORKFLOW_CRITICAL_PATH), r#"{"ids":{"cli.item-0":"used","cli.item-1":"used","cli.item-2":"used","cli.item-3":"used"}}"#).unwrap();
    let critical = super::run_in(
        root,
        None,
        None,
        None,
        VerifierOptions {
            mode: RunMode::Critical(GuiMode::Carry),
            ..jobs(2)
        },
        HeatmapOptions::default(),
    )
    .unwrap();
    assert_eq!(executions(&critical, &ids), ["ran"; 4]);
    assert_eq!(critical["counts"]["verified"], 4);

    fs::write(contract, "snippet = 'after'").unwrap();
    assert_eq!(
        executions(&fast(), &ids),
        ["ran", "carried", "carried", "carried"]
    );
    let refreshed = fast();
    assert_eq!(executions(&refreshed, &ids), ["carried"; 4]);
    assert_ne!(refreshed["verifiers"][CARRY_CARGO]["carried_from"], *source);
    assert_eq!(refreshed["verifiers"][CARRY_PEER]["carried_from"], *source);

    fs::write(root.join(CLI_BINARY), "independently replaced CLI").unwrap();
    assert_eq!(
        executions(&fast(), &ids),
        ["carried", "carried", "ran", "carried"]
    );
    // Only the Cargo target that consumes this binary reruns. Cargo's
    // integration-test CLI is independent of the frozen release CLI.
    let cargo = fs::read_to_string(root.join("target/cargo-runs")).unwrap();
    let mut cargo = cargo.lines().collect::<Vec<_>>();
    cargo.sort_unstable();
    assert_eq!(cargo, ["graphics", "graphics", "tsx", "tsx", "tsx"]);
    let node = fs::read_to_string(root.join("target/node-runs")).unwrap();
    let mut node = node.lines().collect::<Vec<_>>();
    node.sort_unstable();
    assert_eq!(node, ["determinism", "determinism", "docs", "docs", "docs"]);
}

#[test]
fn fast_parity_reruns_failure_and_rejects_tampered_receipt_sources() {
    if !isolated_receipt_test("fast_parity_reruns_failure_and_rejects_tampered_receipt_sources") {
        return;
    }
    let scratch = scratch();
    let root = &scratch.0;
    init_heatmap_checkout(root);
    profiled_node(
        root,
        "tools/code-render/determinism.test.mjs",
        "determinism",
    );
    write_test_ledger(root, [vec![CARRY_NODE.into()]]);
    let fail = root.join("target/fail");
    fs::write(&fail, "").unwrap();
    let full = run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    assert_eq!(full["verifiers"][CARRY_NODE]["outcome"], "failed");
    let fast = || fast_parity(root, HeatmapOptions::default());
    assert_eq!(executions(&fast(), &[CARRY_NODE]), ["ran"]);
    fs::remove_file(fail).unwrap();
    let recovered = fast();
    assert_eq!(executions(&recovered, &[CARRY_NODE]), ["ran"]);
    assert_eq!(recovered["counts"]["verified"], 1);
    assert_eq!(executions(&fast(), &[CARRY_NODE]), ["carried"]);

    let path = root.join("parity/.receipts/gui.json");
    let mut store = read_json(&path).unwrap();
    store["full_run"]["verifiers"][CARRY_NODE]["source_run"]["id"] = "wrong-run".into();
    fs::write(path, serde_json::to_vec(&store).unwrap()).unwrap();
    let cached = root.join("parity/REPORT.json");
    let error = run_in(
        root,
        None,
        None,
        None,
        HeatmapOptions {
            from_report: Some(&cached),
            ..HeatmapOptions::default()
        },
    )
    .unwrap_err();
    assert!(error.to_string().contains("carried verifier receipts"));
    assert_eq!(executions(&fast(), &[CARRY_NODE]), ["ran"]);
    assert_eq!(executions(&fast(), &[CARRY_NODE]), ["carried"]);
    assert_eq!(
        fs::read_to_string(root.join("target/node-runs")).unwrap(),
        "determinism\n".repeat(4)
    );
}

#[test]
fn timeout_in_one_parallel_verifier_leaves_the_other_running() {
    let scratch = scratch();
    let root = &scratch.0;
    preview_build_fixture(root);
    let script = root.join("tools/gui-proof/run.py");
    fs::create_dir_all(script.parent().unwrap()).unwrap();
    fs::write(
        &script,
        r#"import argparse
import os
from pathlib import Path
import time

parser = argparse.ArgumentParser()
parser.add_argument('out')
parser.add_argument('--only', required=True)
step = parser.parse_args().only
slow_pid = Path('slow-pid')

if step == 'a-slow':
    Path('slow-scratch').write_text(os.environ['TMPDIR'])
    Path('slow-pid.tmp').write_text(str(os.getpid()))
    Path('slow-pid.tmp').rename(slow_pid)
    time.sleep(60)
elif step == 'b-warmup':
    # Start the gap only after the slow verifier publishes its PID.
    while not slow_pid.exists():
        time.sleep(0.02)
    time.sleep(6)
else:
    assert step == 'c-survivor'
    pid = int(slow_pid.read_text())
    os.kill(pid, 0)  # The verifier with the earlier deadline is still active.
    while True:
        try:
            os.kill(pid, 0)
        except ProcessLookupError:
            break
        time.sleep(0.02)
print(f'PASS {step}: proof')
"#,
    )
    .unwrap();
    let slow = "gui:a-slow";
    let warmup = "gui:b-warmup";
    let survivor = "gui:c-survivor";
    let receipts = run_verifiers(
        root,
        &[slow, warmup, survivor]
            .map(|id| (id, BTreeSet::new()))
            .into(),
        jobs(2),
        Duration::from_secs(20),
    );
    let retained = Scratch(PathBuf::from(
        fs::read_to_string(root.join("slow-scratch")).unwrap(),
    ));
    assert!(retained.0.join("proof").is_dir());
    assert_eq!(receipts[slow].outcome, Outcome::Failed);
    assert_eq!(receipts[slow].detail, "Verifier timed out");
    assert_eq!(receipts[warmup].outcome, Outcome::Passed);
    assert_eq!(
        receipts[survivor].outcome,
        Outcome::Passed,
        "{}",
        receipts[survivor].detail
    );
}

#[test]
fn run_uses_one_receipt_for_shared_tests_and_downgrades_a_failure() {
    let scratch = scratch();
    let root = &scratch.0;
    fs::write(
        root.join("passing.test.mjs"),
        r#"
import test from 'node:test';
import {appendFileSync} from 'node:fs';
test('runs once', () => appendFileSync('calls', 'pass\n'));
"#,
    )
    .unwrap();
    fs::write(
        root.join("failing.test.mjs"),
        r#"
import test from 'node:test';
import assert from 'node:assert/strict';
test('fails in practice', () => assert.equal('actual', 'expected'));
"#,
    )
    .unwrap();
    let pass = "node:passing.test.mjs::runs once";
    let fail = "node:failing.test.mjs::fails in practice";
    let mut first = entry(Status::Verified, &[pass]);
    first.id = "cli.pass".into();
    let mut second = entry(Status::Verified, &[pass, fail]);
    second.id = "cli.fail".into();
    let mut omitted = entry(Status::Excluded, &["node:absent.test.mjs"]);
    omitted.id = "cli.excluded".into();
    omitted.notes = "Out of scope".into();
    fs::write(
        root.join("parity/obligations/cli.json"),
        serde_json::to_vec(&[first, second, omitted]).unwrap(),
    )
    .unwrap();

    let report = evaluate(root, Some("cli"), None).unwrap();
    assert_eq!(fs::read_to_string(root.join("calls")).unwrap(), "pass\n");
    assert_eq!(report.verifiers.len(), 2);
    assert_eq!(report.verifiers[fail].outcome, Outcome::Failed);
    assert_eq!(
        report
            .items
            .iter()
            .map(|item| (item.obligation.id.as_str(), item.effective_status))
            .collect::<Vec<_>>(),
        [
            ("cli.excluded", Status::Excluded),
            ("cli.fail", Status::Partial),
            ("cli.pass", Status::Verified)
        ]
    );
    assert_eq!(
        (
            report.counts.partial,
            report.counts.verified,
            report.counts.excluded
        ),
        (1, 1, 1)
    );
    assert!(markdown(&report).contains("## Excluded items"));
}

#[test]
fn verifier_timeout_stops_a_grandchild_holding_stdout_open() {
    let root = scratch();
    let mut command = Command::new("sh");
    command
        .current_dir(&root.0)
        .args(["-c", "(touch started; sleep 0.8; touch survived) & exit 0"]);
    let start = Instant::now();
    let receipt = checked_output(
        &mut command,
        Duration::from_millis(300),
        |_| true,
        |_, _| false,
    );
    assert_eq!(receipt.outcome, Outcome::Failed);
    assert_eq!(receipt.detail, "Verifier timed out");
    assert!(start.elapsed() < Duration::from_millis(800));
    assert!(root.0.join("started").is_file());
    std::thread::sleep(Duration::from_millis(850));
    assert!(!root.0.join("survived").exists());
}

#[test]
fn failure_receipts_do_not_include_run_specific_output() {
    for output in ["/tmp/first-run 0.1s", "/tmp/second-run 0.9s"] {
        let mut command = Command::new("sh");
        command.args(["-c", "printf '%s' \"$1\"; exit 7", "fixture", output]);
        let receipt = checked_output(&mut command, Duration::from_secs(5), |_| true, |_, _| false);
        assert_eq!(receipt.outcome, Outcome::Failed);
        assert_eq!(receipt.detail, "Verifier exited with exit status: 7");
    }
}

#[test]
fn a_filter_does_not_hide_conflicting_verifier_declarations() {
    let root = scratch();
    fs::write(
        root.0.join("passing.test.mjs"),
        "import test from 'node:test'; test('named', () => {});",
    )
    .unwrap();
    let id = "node:passing.test.mjs::named";
    let mut first = entry(Status::Verified, &[id]);
    first.id = "cli.first".into();
    first.verifiers[0].cmd =
        Some("node parity/tools/node-verifier.mjs passing.test.mjs named".into());
    let mut second = entry(Status::Verified, &[id]);
    second.id = "cli.second".into();
    second.verifiers[0].cmd = Some("node different.test.mjs".into());
    fs::write(
        root.0.join("parity/obligations/cli.json"),
        serde_json::to_vec(&[first, second]).unwrap(),
    )
    .unwrap();
    let report = evaluate(&root.0, None, Some("cli.first")).unwrap();
    assert_eq!(report.verifiers[id].outcome, Outcome::NotRunnable);
    assert_eq!(
        report.verifiers[id].detail,
        "Conflicting command declarations"
    );
    assert_eq!(report.items[0].effective_status, Status::Partial);
}

#[test]
fn report_cannot_replace_its_ledger_input_with_a_json_sidecar() {
    let root = scratch();
    let input = root.0.join("parity/obligations/cli.json");
    let original = serde_json::to_vec(&[entry(Status::Open, &[])]).unwrap();
    fs::write(&input, &original).unwrap();
    for (path, expected) in [
        (
            input.with_extension("md"),
            "report cannot overwrite or add a ledger input",
        ),
        (
            root.0.join("parity/schema.md"),
            "report cannot overwrite or add a ledger input",
        ),
        (
            root.0.join("REPORT.JSON"),
            "--report names the Markdown report, not the JSON sidecar",
        ),
    ] {
        let error =
            run_in(&root.0, None, None, Some(&path), HeatmapOptions::default()).unwrap_err();
        assert_eq!(error.to_string(), expected);
        assert!(!path.exists());
        assert_eq!(fs::read(&input).unwrap(), original);
    }
    let report = root.0.join("review.md");
    assert_eq!(
        run_in(
            &root.0,
            None,
            None,
            Some(&report),
            HeatmapOptions::default()
        )
        .unwrap()["counts"]["open"],
        1
    );
    assert_eq!(
        read_json(&report.with_extension("json")).unwrap()["counts"]["open"],
        1
    );
}

#[test]
fn report_pair_waits_for_another_publisher_to_release_its_directory() {
    let scratch = scratch();
    let root = &scratch.0;
    write_test_ledger(root, [vec![]]);
    let path = root.join("shared.md");
    let directory = fs::File::open(root).unwrap();
    directory.lock().unwrap();
    std::thread::scope(|scope| {
        let (sent, done) = std::sync::mpsc::channel();
        let output = &path;
        scope.spawn(move || {
            let result = run_in(root, None, None, Some(output), HeatmapOptions::default());
            sent.send(result).unwrap();
        });
        let while_locked = done.recv_timeout(Duration::from_millis(750));
        let published_while_locked = path.exists() || path.with_extension("json").exists();
        drop(directory);
        assert!(matches!(
            while_locked,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        ));
        assert!(!published_while_locked);
        done.recv().unwrap().unwrap();
    });
    assert!(fs::read_to_string(&path).unwrap().contains("cli.item-0"));
    assert_eq!(
        read_json(&path.with_extension("json")).unwrap()["items"][0]["effective_status"],
        "open"
    );
}

#[test]
fn cached_heatmap_reproduces_live_artifacts_without_rerunning_verifiers() {
    let scratch = scratch();
    let root = &scratch.0;
    init_heatmap_checkout(root);
    fs::write(
        root.join("heatmap.test.mjs"),
        r#"
import test from 'node:test';
import {appendFileSync} from 'node:fs';
test('proof', () => appendFileSync('calls', 'ran\n'));
"#,
    )
    .unwrap();
    let proof = "node:heatmap.test.mjs::proof";
    let obligations = [
        ("mcp.a", "mcp", Status::Partial, &[proof][..]),
        ("cli.b", "cli", Status::Verified, &[][..]),
        ("cli.a", "cli", Status::Verified, &[proof][..]),
        ("tsx.a", "tsx", Status::Excluded, &[][..]),
    ]
    .map(|(id, area, status, verifiers)| {
        let mut row = entry(status, verifiers);
        row.id = id.into();
        row.area = area.into();
        row.notes = "Fixture".into();
        row
    });
    fs::write(
        root.join("parity/obligations/fixture.json"),
        serde_json::to_vec(&obligations).unwrap(),
    )
    .unwrap();
    fs::create_dir(root.join("docs")).unwrap();
    let svg_path = root.join("docs/parity.svg");
    let readme_path = root.join("README.md");
    let report_path = root.join("parity/REPORT.json");
    let tags = root.join("parity/workflow-critical.json");
    let options = |from_report| HeatmapOptions {
        svg: Some(&svg_path),
        readme: Some(&readme_path),
        from_report,
        ..HeatmapOptions::default()
    };
    fs::write(&readme_path, "# Plastic\n\nIntro.\n\n## Use\n").unwrap();
    fs::write(
        &tags,
        r#"{"ids":{"cli.a":"used","cli.b":"used","mcp.a":"used"}}"#,
    )
    .unwrap();

    run_in(root, None, None, None, options(None)).unwrap();
    let image = fs::read_to_string(&svg_path).unwrap();
    let readme = fs::read_to_string(&readme_path).unwrap();
    assert_eq!(
        image
            .lines()
            .filter(|line| line.starts_with("<circle "))
            .collect::<Vec<_>>(),
        [
            r##"<circle cx="23" cy="23" r="3" fill="#F0884A"/>"##,
            r##"<circle cx="32" cy="23" r="3" fill="#4A5060"/>"##,
            r##"<circle cx="41" cy="23" r="3" fill="#F0884A" opacity="0.45"/>"##,
            r##"<circle cx="50" cy="23" r="3" fill="#4A5060" opacity="0.15"/>"##,
        ]
    );
    assert_eq!(
        readme,
        "# Plastic\n\nIntro.\n\n<!-- parity:start -->\n![Parity](docs/parity.svg)\n\n1 verified · 1 partial · 1 open · 1 excluded · 33% of in-scope\nworkflow-critical: 1/3 verified\n<!-- parity:end -->\n\n## Use\n"
    );

    let mut report = read_json(&report_path).unwrap();
    report["items"].as_array_mut().unwrap().reverse();
    let cached = serde_json::to_vec(&report).unwrap();
    fs::write(&report_path, &cached).unwrap();
    let markdown_path = report_path.with_extension("md");
    let markdown = fs::read(&markdown_path).unwrap();
    fs::write(&readme_path, "# Plastic\n\nIntro.\n\n## Use\n").unwrap();
    for _ in 0..2 {
        let result = run_in(root, None, None, None, options(Some(&report_path))).unwrap();
        assert_eq!(result, report);
        assert_eq!(fs::read(&svg_path).unwrap(), image.as_bytes());
        assert_eq!(fs::read(&readme_path).unwrap(), readme.as_bytes());
    }
    assert_eq!(fs::read(&report_path).unwrap(), cached);
    assert_eq!(fs::read(&markdown_path).unwrap(), markdown);
    assert_eq!(fs::read_to_string(root.join("calls")).unwrap(), "ran\n");

    let missing_tags = tags.with_extension("absent");
    fs::rename(&tags, &missing_tags).unwrap();
    run_in(root, None, None, None, options(Some(&report_path))).unwrap();
    assert_eq!(
        fs::read_to_string(&readme_path).unwrap(),
        readme.replace("workflow-critical: 1/3 verified\n", "")
    );

    fs::write(&tags, r#"{"ids":{"cli.b":"used","mcp.a":"used"}}"#).unwrap();
    run_in(root, None, None, None, options(Some(&report_path))).unwrap();
    let retagged = readme.replace(
        "workflow-critical: 1/3 verified",
        "workflow-critical: 0/2 verified",
    );
    assert_eq!(fs::read_to_string(&readme_path).unwrap(), retagged);
    for (id, expected) in [
        ("tsx.a", "tsx.a, which is excluded"),
        (
            "cli.removed",
            "cli.removed, which is not a ledger obligation",
        ),
    ] {
        fs::write(&tags, format!(r#"{{"ids":{{"{id}":"used"}}}}"#)).unwrap();
        let error = run_in(root, None, None, None, options(Some(&report_path))).unwrap_err();
        assert!(error.to_string().contains(expected), "{error:#}");
        assert_eq!(fs::read_to_string(&readme_path).unwrap(), retagged);
        assert_eq!(fs::read(&svg_path).unwrap(), image.as_bytes());
        assert_eq!(fs::read(&report_path).unwrap(), cached);
    }

    report["area_filter"] = "cli".into();
    fs::write(&report_path, serde_json::to_vec(&report).unwrap()).unwrap();
    let error = run_in(root, None, None, None, options(Some(&report_path))).unwrap_err();
    assert_eq!(error.to_string(), "heatmap needs an unfiltered report");
    report["area_filter"] = Value::Null;
    report["items"].as_array_mut().unwrap().pop();
    fs::write(&report_path, serde_json::to_vec(&report).unwrap()).unwrap();
    let error = run_in(root, None, None, None, options(Some(&report_path))).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("report does not match the current ledger")
    );
    assert_eq!(fs::read(&svg_path).unwrap(), image.as_bytes());
    assert_eq!(fs::read_to_string(&readme_path).unwrap(), retagged);
    assert_eq!(fs::read_to_string(root.join("calls")).unwrap(), "ran\n");
}

fn heatmap_ledger(root: &Path, item: &Obligation) {
    fs::write(
        root.join("parity/obligations/cli.json"),
        serde_json::to_vec(&[item]).unwrap(),
    )
    .unwrap();
}

fn init_heatmap_checkout(root: &Path) {
    let result = Command::new("git")
        .args(["init", "-q"])
        .current_dir(root)
        .output()
        .unwrap();
    assert!(result.status.success(), "{:?}", result.stderr);
}

#[test]
fn cached_heatmap_rejects_changed_claims_with_unchanged_ids() {
    let scratch = scratch();
    let root = &scratch.0;
    init_heatmap_checkout(root);
    heatmap_ledger(root, &entry(Status::Open, &[]));
    let svg = root.join("existing.svg");
    let report = root.join("parity/REPORT.json");
    let before = run_in(
        root,
        None,
        None,
        None,
        HeatmapOptions {
            svg: Some(&svg),
            ..HeatmapOptions::default()
        },
    )
    .unwrap();
    let original = fs::read(&svg).unwrap();
    let cached = || {
        run_in(
            root,
            None,
            None,
            None,
            HeatmapOptions {
                svg: Some(&svg),
                from_report: Some(&report),
                ..HeatmapOptions::default()
            },
        )
    };
    assert!(before["counts"].get("deliberate").is_none());
    assert!(before["areas"]["cli"].get("deliberate").is_none());
    assert_eq!(cached().unwrap(), before);

    let mut excluded = entry(Status::Excluded, &[]);
    excluded.notes = "Not in scope anymore".into();
    let mut deliberate = entry(Status::Deliberate, &["node:missing.test.mjs::never-runs"]);
    deliberate.notes = "See parity/DECISIONS.md#one-exact-preview-renderer.".into();
    fs::write(
        root.join("parity/DECISIONS.md"),
        "# Decisions\n\n### One exact preview renderer\n",
    )
    .unwrap();
    for item in [&excluded, &deliberate] {
        heatmap_ledger(root, item);
        let error = cached().unwrap_err();
        assert!(
            error
                .to_string()
                .contains("report does not match the current ledger"),
            "{error:#}"
        );
        assert_eq!(fs::read(&svg).unwrap(), original);
    }

    let current = run_in(
        root,
        None,
        None,
        None,
        HeatmapOptions {
            svg: Some(&svg),
            ..HeatmapOptions::default()
        },
    )
    .unwrap();
    assert_eq!(current["counts"]["deliberate"], 1);
    assert_eq!(current["items"][0]["effective_status"], "deliberate");
    assert_eq!(current["verifiers"], serde_json::json!({}));
    assert_eq!(cached().unwrap(), current);
    assert!(fs::read_to_string(&svg).unwrap().contains("opacity=\"0.2\""));
}

#[test]
fn cached_heatmap_rejects_changed_proof_with_unchanged_ledger() {
    let scratch = scratch();
    let root = &scratch.0;
    init_heatmap_checkout(root);
    let proof = root.join("proof.test.mjs");
    fs::write(
        &proof,
        "import test from 'node:test';\ntest('proof', () => {});\n",
    )
    .unwrap();
    heatmap_ledger(
        root,
        &entry(Status::Verified, &["node:proof.test.mjs::proof"]),
    );
    let report = root.join("parity/REPORT.json");
    let options = || HeatmapOptions {
        from_report: Some(&report),
        ..HeatmapOptions::default()
    };
    let live = run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    assert_eq!(live["counts"]["verified"], 1);
    assert_eq!(
        run_in(root, None, None, None, options()).unwrap()["counts"]["verified"],
        1
    );

    fs::write(
        &proof,
        "import test from 'node:test';\ntest('proof', () => { throw new Error('regression'); });\n",
    )
    .unwrap();
    let error = run_in(root, None, None, None, options()).unwrap_err();
    assert!(
        error.to_string().contains("proof inputs changed"),
        "{error:#}"
    );
}

#[test]
fn cached_heatmap_rejects_changed_contract_inputs() {
    let scratch = scratch();
    let root = &scratch.0;
    init_heatmap_checkout(root);
    fs::create_dir(root.join("parity/contracts")).unwrap();
    let contract = root.join("parity/contracts/sample.json");
    fs::write(&contract, r#"{"enabled":true}"#).unwrap();
    fs::write(root.join("proof.test.mjs"), r#"
import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
test('proof', () => assert.equal(JSON.parse(readFileSync('parity/contracts/sample.json')).enabled, true));
"#).unwrap();
    heatmap_ledger(
        root,
        &entry(Status::Verified, &["node:proof.test.mjs::proof"]),
    );
    let live = run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    assert_eq!(live["counts"]["verified"], 1);
    let report = root.join("parity/REPORT.json");
    let options = || HeatmapOptions {
        from_report: Some(&report),
        ..HeatmapOptions::default()
    };
    assert_eq!(
        run_in(root, None, None, None, options()).unwrap()["counts"]["verified"],
        1
    );
    fs::write(&contract, r#"{"enabled":false}"#).unwrap();
    let error = run_in(root, None, None, None, options()).unwrap_err();
    assert!(
        error.to_string().contains("proof inputs changed"),
        "{error:#}"
    );
}

#[test]
fn gui_fixture_fingerprint_includes_referenced_media() {
    let scratch = scratch();
    let root = &scratch.0;
    init_heatmap_checkout(root);
    let project = root.join("fixture.plastic");
    fs::create_dir(&project).unwrap();
    fs::write(
        project.join("project.json"),
        r#"{"project":{"media":{"video":{"path":"picture.mov"}}}}"#,
    )
    .unwrap();
    let media = project.join("picture.mov");
    fs::write(&media, "old media bytes").unwrap();
    let proof = || {
        let mut bytes = Vec::new();
        hash_gui_fixture(root, &project, &mut bytes, None).unwrap();
        bytes
    };
    let old = proof();
    assert_eq!(old, proof());
    fs::write(&media, "new media bytes").unwrap();
    assert_ne!(old, proof());
}

#[test]
fn cached_heatmap_rejects_inconsistent_statuses_and_totals() {
    let scratch = scratch();
    let root = &scratch.0;
    init_heatmap_checkout(root);
    heatmap_ledger(root, &entry(Status::Open, &[]));
    let report_path = root.join("parity/REPORT.json");
    let report = run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    for (section, field, value) in [
        ("counts", "verified", 42.into()),
        ("items", "effective_status", "verified".into()),
    ] {
        let mut invalid = report.clone();
        if section == "items" {
            invalid[section][0][field] = value;
        } else {
            invalid[section][field] = value;
        }
        fs::write(&report_path, serde_json::to_vec(&invalid).unwrap()).unwrap();
        let error = run_in(
            root,
            None,
            None,
            None,
            HeatmapOptions {
                from_report: Some(&report_path),
                ..HeatmapOptions::default()
            },
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("report has inconsistent"),
            "{error:#}"
        );
    }
}

#[test]
fn cached_report_rejects_an_unexpected_cli_exit_status_field() {
    let scratch = scratch();
    let root = &scratch.0;
    init_heatmap_checkout(root);
    heatmap_ledger(root, &entry(Status::Open, &[]));
    let path = root.join("parity/REPORT.json");
    let mut report = run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    report["ok"] = false.into();
    fs::write(&path, serde_json::to_vec(&report).unwrap()).unwrap();
    let svg = root.join("output.svg");
    let error = run_in(
        root,
        None,
        None,
        None,
        HeatmapOptions {
            from_report: Some(&path),
            svg: Some(&svg),
            readme: None,
            ..HeatmapOptions::default()
        },
    )
    .unwrap_err();
    assert!(format!("{error:#}").contains("unknown field `ok`"));
    assert!(!svg.exists());
}

#[test]
fn filtered_report_does_not_destroy_the_default_full_report() {
    let scratch = scratch();
    let root = &scratch.0;
    heatmap_ledger(root, &entry(Status::Open, &[]));
    let full_path = root.join("parity/REPORT.json");
    run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    let full = fs::read(&full_path).unwrap();
    run_in(root, Some("cli"), None, None, HeatmapOptions::default()).unwrap();
    assert_eq!(fs::read(&full_path).unwrap(), full);
    assert_eq!(
        read_json(&root.join("parity/REPORT.filtered.json")).unwrap()["area_filter"],
        "cli"
    );
}

#[test]
fn heatmap_link_uses_the_requested_svg_from_the_readme_directory() {
    let scratch = scratch();
    let root = &scratch.0;
    heatmap_ledger(root, &entry(Status::Open, &[]));
    fs::create_dir(root.join("docs")).unwrap();
    let readme = root.join("docs/README.md");
    let svg = root.join("parity #1.svg");
    fs::write(&readme, "# Plastic\n").unwrap();
    run_in(
        root,
        None,
        None,
        None,
        HeatmapOptions {
            readme: Some(&readme),
            svg: Some(&svg),
            from_report: None,
            ..HeatmapOptions::default()
        },
    )
    .unwrap();
    let readme = fs::read_to_string(readme).unwrap();
    assert!(
        readme.contains("![Parity](../parity%20%231.svg)"),
        "{readme}"
    );
    assert!(
        fs::read_to_string(svg)
            .unwrap()
            .contains(r##"fill="#4A5060""##)
    );
}

#[test]
fn readme_refresh_rejects_inline_and_fenced_markers_without_writing() {
    let scratch = scratch();
    let root = &scratch.0;
    heatmap_ledger(root, &entry(Status::Open, &[]));
    let readme = root.join("README.md");
    let svg = root.join("parity.svg");
    fs::write(&svg, "old svg").unwrap();
    for original in [
        "# Plastic\n\nInline <!-- parity:start -->\n## Keep this\n<!-- parity:end --> suffix\n",
        "# Plastic\n\n```md\n<!-- parity:start -->\n## Keep this\n<!-- parity:end -->\n```\n",
    ] {
        fs::write(&readme, original).unwrap();
        let error = run_in(
            root,
            None,
            None,
            None,
            HeatmapOptions {
                readme: Some(&readme),
                svg: Some(&svg),
                from_report: None,
                ..HeatmapOptions::default()
            },
        )
        .unwrap_err();
        assert!(
            error.to_string().contains("README needs one ordered pair"),
            "{error:#}"
        );
        assert_eq!(fs::read_to_string(&readme).unwrap(), original);
        assert_eq!(fs::read_to_string(&svg).unwrap(), "old svg");
        assert!(!root.join("parity/REPORT.json").exists());
    }
}

#[test]
fn writing_an_svg_does_not_overwrite_a_hardlinked_readme() {
    let scratch = scratch();
    let root = &scratch.0;
    heatmap_ledger(root, &entry(Status::Open, &[]));
    let readme = root.join("README.md");
    let svg = root.join("parity.svg");
    fs::write(&readme, "# Plastic\n").unwrap();
    fs::hard_link(&readme, &svg).unwrap();
    run_in(
        root,
        None,
        None,
        None,
        HeatmapOptions {
            svg: Some(&svg),
            ..HeatmapOptions::default()
        },
    )
    .unwrap();
    assert_eq!(fs::read_to_string(readme).unwrap(), "# Plastic\n");
    assert!(fs::read_to_string(svg).unwrap().contains("<svg "));
}

#[test]
fn workflow_critical_tags_cannot_be_a_parity_output() {
    let scratch = scratch();
    let root = &scratch.0;
    heatmap_ledger(root, &entry(Status::Open, &[]));
    let tags = root.join("parity/workflow-critical.json");
    let report = tags.with_extension("md");
    let original = r#"{"ids":{"cli.media.grab":"used"}}"#;
    for (report_path, svg, readme) in [
        (Some(report.as_path()), None, None),
        (None, Some(tags.as_path()), None),
        (None, None, Some(tags.as_path())),
    ] {
        fs::write(&tags, original).unwrap();
        let result = run_in(
            root,
            None,
            None,
            report_path,
            HeatmapOptions {
                svg,
                readme,
                from_report: None,
                ..HeatmapOptions::default()
            },
        );
        assert_eq!(fs::read_to_string(&tags).unwrap(), original);
        let error = result.unwrap_err();
        assert!(
            error
                .to_string()
                .contains("cannot overwrite or add a ledger input"),
            "{error:#}"
        );
        assert!(!report.exists());
        assert!(!root.join("parity/REPORT.json").exists());
    }

    let target = root.join("aliased-tags.json");
    fs::rename(&tags, &target).unwrap();
    std::os::unix::fs::symlink(&target, &tags).unwrap();
    let result = run_in(
        root,
        None,
        None,
        None,
        HeatmapOptions {
            svg: Some(&target),
            ..HeatmapOptions::default()
        },
    );
    assert_eq!(fs::read_to_string(&tags).unwrap(), original);
    let error = result.unwrap_err();
    assert!(
        error
            .to_string()
            .contains("cannot overwrite or add a ledger input"),
        "{error:#}"
    );
}

#[test]
fn workflow_critical_rejects_malformed_tags_before_writing_artifacts() {
    let scratch = scratch();
    let root = &scratch.0;
    heatmap_ledger(root, &entry(Status::Open, &[]));
    let tags = root.join("parity/workflow-critical.json");
    let readme = root.join("README.md");
    let svg = root.join("parity.svg");
    fs::write(&readme, "# Plastic\n").unwrap();
    fs::write(&svg, "old svg").unwrap();
    let options = || HeatmapOptions {
        svg: Some(&svg),
        readme: Some(&readme),
        from_report: None,
        ..HeatmapOptions::default()
    };
    for (input, expected) in [
        (
            r#"{"ids":{"cli.media.grab":null}}"#,
            "cli.media.grab needs a non-empty string reason",
        ),
        (
            r#"{"ids":{"cli.media.grab":"  "}}"#,
            "cli.media.grab needs a non-empty string reason",
        ),
        (
            r#"{"ids":{"cli.media.grab":{}}}"#,
            "cli.media.grab needs a non-empty string reason",
        ),
        ("{", "parse "),
    ] {
        fs::write(&tags, input).unwrap();
        let result = run_in(root, None, None, None, options());
        assert_eq!(fs::read_to_string(&readme).unwrap(), "# Plastic\n");
        assert_eq!(fs::read_to_string(&svg).unwrap(), "old svg");
        assert!(!root.join("parity/REPORT.json").exists());
        let error = result.unwrap_err();
        assert!(
            error.to_string().contains("workflow-critical.json"),
            "{error:#}"
        );
        assert!(error.to_string().contains(expected), "{error:#}");
    }
}

#[test]
fn invalid_svg_destination_leaves_the_readme_unchanged() {
    let scratch = scratch();
    let root = &scratch.0;
    heatmap_ledger(root, &entry(Status::Open, &[]));
    let readme = root.join("README.md");
    let svg = root.join("occupied.svg");
    fs::write(&readme, "# Plastic\n").unwrap();
    fs::create_dir(&svg).unwrap();
    let error = run_in(
        root,
        None,
        None,
        None,
        HeatmapOptions {
            svg: Some(&svg),
            readme: Some(&readme),
            from_report: None,
            ..HeatmapOptions::default()
        },
    )
    .unwrap_err();
    assert!(format!("{error:#}").contains("not a regular file"));
    assert_eq!(fs::read_to_string(readme).unwrap(), "# Plastic\n");
    assert!(!root.join("parity/REPORT.json").exists());
}

#[test]
fn heatmap_orders_areas_then_ids_independently_of_input_order() {
    use Status::{Excluded, Open, Partial, Verified};
    let ids = [
        ("another", "a", Excluded),
        ("workflow", "b", Partial),
        ("recipe", "a", Verified),
        ("chat-skill", "a", Open),
        ("docs", "a", Excluded),
        ("ui", "a", Partial),
        ("render", "a", Verified),
        ("tsx", "a", Open),
        ("mcp", "a", Excluded),
        ("cli", "b", Partial),
        ("cli", "a", Verified),
        ("zeta", "a", Open),
    ];
    let image = svg(ids
        .into_iter()
        .map(|(area, id, effective_status)| Dot {
            id,
            area,
            effective_status,
        })
        .collect());
    let paint = [
        r##"fill="#F0884A"/>"##,
        r##"fill="#F0884A" opacity="0.45"/>"##,
        r##"fill="#4A5060" opacity="0.15"/>"##,
        r##"fill="#4A5060"/>"##,
    ];
    assert_eq!(
        image
            .lines()
            .filter_map(|line| line.split_once(r#"r="3" "#).map(|(_, paint)| paint))
            .collect::<Vec<_>>(),
        paint.repeat(3)
    );
}

#[test]
fn readme_refresh_replaces_only_the_marked_block() {
    let original = "# Plastic\r\n\r\nIntro.\r\n\r\n<!-- parity:start -->\r\nold block\r\n<!-- parity:end -->\r\n\r\n## Use\r\n";
    let counts = Counts {
        excluded: 2,
        ..Counts::default()
    };
    let result = readme_block(original, &counts, None, "docs/parity.svg").unwrap();
    assert_eq!(
        result,
        "# Plastic\r\n\r\nIntro.\r\n\r\n<!-- parity:start -->\r\n![Parity](docs/parity.svg)\r\n\r\n0 verified · 0 partial · 0 open · 2 excluded · 0% of in-scope\r\n<!-- parity:end -->\r\n\r\n## Use\r\n"
    );
    assert_eq!(
        readme_block(&result, &counts, None, "docs/parity.svg").unwrap(),
        result
    );
    assert!(
        readme_block(
            "<!-- parity:start -->\nno end marker",
            &counts,
            None,
            "docs/parity.svg"
        )
        .unwrap_err()
        .to_string()
        .contains("README needs one ordered pair of parity markers")
    );
}

#[test]
fn readme_block_adds_the_workflow_critical_line() {
    let counts = Counts {
        verified: 3,
        open: 1,
        ..Counts::default()
    };
    let block = readme_block(
        "<!-- parity:start -->\n<!-- parity:end -->\n",
        &counts,
        Some((2, 5)),
        "docs/parity.svg",
    )
    .unwrap();
    assert!(block.contains("3 verified · 0 partial · 1 open · 0 excluded · 75% of in-scope\nworkflow-critical: 2/5 verified\n<!-- parity:end -->"), "{block}");
}

#[test]
fn workflow_critical_counts_listed_rows_and_rejects_unknown_or_decided_ids() {
    let root = scratch();
    let item = |id: &str, status: Status| {
        let mut obligation = entry(status, &[]);
        obligation.id = id.into();
        Item {
            needs_reproof: false,
            obligation,
            effective_status: status,
            pending_gui: false,
        }
    };
    let items = vec![
        item("cli.a", Status::Verified),
        item("cli.b", Status::Open),
        item("cli.c", Status::Excluded),
        item("cli.d", Status::Deliberate),
    ];
    assert_eq!(
        super::workflow_critical(&root.0, &items).unwrap(),
        None,
        "absent file means no line"
    );
    let tags = root.0.join("parity/workflow-critical.json");
    fs::create_dir_all(tags.parent().unwrap()).unwrap();
    fs::write(&tags, r#"{"ids":{"cli.a":"used","cli.b":"used"}}"#).unwrap();
    assert_eq!(
        super::workflow_critical(&root.0, &items).unwrap(),
        Some((1, 2))
    );
    fs::write(&tags, r#"{"ids":{"cli.a":"used","cli.zz":"typo"}}"#).unwrap();
    assert!(
        super::workflow_critical(&root.0, &items)
            .unwrap_err()
            .to_string()
            .contains("cli.zz, which is not a ledger obligation")
    );
    fs::write(&tags, r#"{"ids":{"cli.c":"used"}}"#).unwrap();
    assert!(
        super::workflow_critical(&root.0, &items)
            .unwrap_err()
            .to_string()
            .contains("cli.c, which is excluded")
    );
    fs::write(&tags, r#"{"ids":{"cli.d":"used"}}"#).unwrap();
    assert!(
        super::workflow_critical(&root.0, &items)
            .unwrap_err()
            .to_string()
            .contains("cli.d, which is a deliberate difference")
    );
    fs::write(&tags, r#"["cli.a"]"#).unwrap();
    assert!(
        super::workflow_critical(&root.0, &items)
            .unwrap_err()
            .to_string()
            .contains("needs an \"ids\" object")
    );
}

#[test]
fn gui_proof_runs_only_an_addressable_step_with_its_own_pass() {
    let root = scratch();
    preview_build_fixture(&root.0);
    let script = root.0.join("tools/gui-proof/run.py");
    fs::create_dir_all(script.parent().unwrap()).unwrap();
    fs::write(
        &script,
        "from pathlib import Path\nPath('gui-ran').touch()\n# parser.add_argument('--only')\n",
    )
    .unwrap();
    let receipt = run_verifier(&root.0, "gui-proof:trim", None, VERIFIER_TIMEOUT);
    assert_eq!(receipt.outcome, Outcome::NotRunnable);
    assert_eq!(receipt.detail, "GUI proof does not declare --only");
    assert!(!root.0.join("gui-ran").exists());

    fs::write(
        &script,
        r#"import argparse
from pathlib import Path
parser = argparse.ArgumentParser()
parser.add_argument('out', type=Path)
parser.add_argument('--only', required=True)
args = parser.parse_args()
assert args.out.is_dir() and not list(args.out.iterdir())
step = args.only
assert step in ('trim', 'wrong')
Path(step).write_text(str(args.out.parent))
print('PASS trim: selected trim proof')
"#,
    )
    .unwrap();
    assert_eq!(
        run_verifier(&root.0, "gui-proof:trim", None, VERIFIER_TIMEOUT).outcome,
        Outcome::Passed
    );
    assert_eq!(
        run_verifier(&root.0, "gui-proof:wrong", None, VERIFIER_TIMEOUT).outcome,
        Outcome::Failed
    );
    let passed = PathBuf::from(fs::read_to_string(root.0.join("trim")).unwrap());
    let failed = Scratch(PathBuf::from(
        fs::read_to_string(root.0.join("wrong")).unwrap(),
    ));
    assert!(!passed.exists());
    assert!(failed.0.join("proof").is_dir());
}

fn assert_gui_timeout_reaps_editor(real: bool, timeout: Duration) {
    let root = scratch();
    let source = checkout().join("tools/gui-proof");
    fs::write(root.0.join("proof-source"), source.as_os_str().as_bytes()).unwrap();
    let binary = preview_build_fixture(&root.0);
    if real {
        let preview = checkout().join("target/release/plastic-preview");
        assert!(
            preview.is_file(),
            "build the release editor before this test"
        );
        fs::write(root.0.join("real-editor"), "").unwrap();
    } else {
        // The headless fixture speaks the same stdin lease protocol. A separate
        // GUI test below runs this verifier against the real build.
        let stamp = editor_build_inputs::fingerprint(&root.0).unwrap();
        fs::write(
            &binary,
            format!(
                r#"#!/usr/bin/env python3
import os, sys
from pathlib import Path
if sys.argv[1] == "--proof-build-fingerprint":
    print("{stamp}")
    raise SystemExit(0)
assert os.getpgid(0) == os.getpid()
assert os.environ['PLASTIC_PROOF_STDIN_LEASE'] == '1'
Path(sys.argv[1]).with_name('step-started').write_text(str(os.getpid()))
sys.stdin.buffer.read()
"#
            ),
        )
        .unwrap();
        fs::set_permissions(&binary, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let script = root.0.join("tools/gui-proof/run.py");
    fs::create_dir_all(script.parent().unwrap()).unwrap();
    fs::write(
        &script,
        r#"import argparse, os, sys, time
from pathlib import Path
parser = argparse.ArgumentParser()
parser.add_argument('--only', required=True)
source = Path('proof-source').read_text()
# Import the real runner, not this entry point with the same name.
sys.path.insert(0, source)
import run as gui
from test_lifecycle import fixture

Path('out').write_text(sys.argv[-1])
binary = Path(os.environ['PLASTIC_PROOF_BIN_DIR']) / 'plastic-preview'
if Path('real-editor').exists():
    # The process-level fixture uses this checkout's real release editor.
    gui.BIN = Path(source).parents[1] / 'target/release'
    sys.exit(fixture('pause'))

def headless_step(args, parser):
    project = gui.OUT / 'p.plastic'
    env = os.environ.copy()
    # This launches a script, not an editor. An inherited idle guard must
    # never prevent the fake lease holder from starting.
    env.pop('PLASTIC_GUI_MIN_IDLE_SECONDS', None)
    gui.EditorProcess([binary, project, '--no-activate'], env=env)
    gui.wait_for(lambda: project.with_name('step-started').read_text())
    time.sleep(120)

gui.prepare_and_run = headless_step
sys.exit(gui.main())
"#,
    )
    .unwrap();

    let receipt = run_verifier(&root.0, "gui:split-at-playhead", None, timeout);
    assert_eq!(receipt.outcome, Outcome::Failed);
    assert_eq!(receipt.detail, "Verifier timed out");
    let out = PathBuf::from(fs::read_to_string(root.0.join("out")).expect("editor did not start"));
    let run = Scratch(out.parent().unwrap().to_owned());
    assert!(
        out.join("step-started").is_file(),
        "editor did not reach the step"
    );
    let unique = run.0.file_name().unwrap().to_string_lossy();
    let pattern = format!("plastic-preview .*{unique}/proof/p[.]plastic( |$)");
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let found = Command::new("pgrep")
            .args(["-f", &pattern])
            .output()
            .unwrap();
        match found.status.code() {
            Some(1) => break,
            Some(0) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            Some(0) => {
                let pids = String::from_utf8(found.stdout).unwrap();
                // Clean up the fixture even when a regression leaves an orphan.
                for pid in pids.split_whitespace() {
                    let _ = Command::new("kill").args(["-KILL", pid]).status();
                }
                panic!("editor outlived the GUI timeout: {pids}");
            }
            _ => panic!("pgrep failed: {:?}", found),
        }
    }
}

#[test]
fn gui_verifier_timeout_closes_detached_editor_lease() {
    assert_gui_timeout_reaps_editor(false, FIXTURE_TIMEOUT);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires a release GUI build and a macOS desktop session"]
fn gui_verifier_timeout_reaps_real_editor() {
    assert_gui_timeout_reaps_editor(true, Duration::from_secs(25));
}

#[test]
fn gui_refuses_to_launch_a_stale_preview_build() {
    use std::fs::FileTimes;
    use std::time::UNIX_EPOCH;

    let root = scratch();
    let script = root.0.join("tools/gui-proof/run.py");
    fs::create_dir_all(script.parent().unwrap()).unwrap();
    fs::write(&script, "import argparse\nfrom pathlib import Path\nparser = argparse.ArgumentParser()\nparser.add_argument('--only')\nPath('gui-ran').touch()\nprint('PASS trim: proof')\n").unwrap();
    let source = root.0.join("crates/plastic-preview/src/nested/editor.rs");
    fs::create_dir_all(source.parent().unwrap()).unwrap();
    fs::write(&source, "initial").unwrap();
    preview_build_fixture(&root.0);
    fs::write(&source, "changed").unwrap();
    fs::File::open(&source)
        .unwrap()
        .set_times(FileTimes::new().set_modified(UNIX_EPOCH + Duration::from_secs(1)))
        .unwrap();

    let receipt = run_verifier(&root.0, "gui:trim", None, VERIFIER_TIMEOUT);
    assert_eq!(receipt.outcome, Outcome::NotRunnable);
    assert_eq!(
        receipt.detail,
        "GUI editor source hash changed; rebuild plastic-preview"
    );
    assert!(!root.0.join("gui-ran").exists());

    preview_build_fixture(&root.0);
    let receipt = run_verifier(&root.0, "gui:trim", None, VERIFIER_TIMEOUT);
    assert_eq!(receipt.outcome, Outcome::Passed, "{}", receipt.detail);
    assert!(root.0.join("gui-ran").is_file());
}

#[test]
fn parallel_gui_jobs_overlap_without_sharing_dirs_or_exceeding_two() {
    let root = scratch();
    preview_build_fixture(&root.0);
    let script = root.0.join("tools/gui-proof/run.py");
    fs::create_dir_all(script.parent().unwrap()).unwrap();
    fs::write(
        &script,
        r#"import argparse
import fcntl
from pathlib import Path
import tempfile
import time

parser = argparse.ArgumentParser()
parser.add_argument('out', type=Path)
parser.add_argument('--only', required=True)
args = parser.parse_args()
assert not list(args.out.iterdir())
(args.out / 'proof').touch()
tmp = Path(tempfile.gettempdir()).resolve()
Path(args.only).write_text(str(tmp))
assert args.out.parent == tmp

def update(delta):
    with open('lock', 'a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        state = Path('state')
        active, peak, started = map(int, state.read_text().split()) if state.exists() else (0, 0, 0)
        active += delta
        peak = max(active, peak)
        started += delta == 1
        state.write_text(f'{active} {peak} {started}')
        return started

update(1)
try:
    while update(0) < 2:
        time.sleep(0.01)
    time.sleep(0.25)
finally:
    update(-1)
print(f'PASS {args.only}: own proof')
"#,
    )
    .unwrap();
    let ids = ["gui-proof:one", "gui-proof:two", "gui:three", "gui:four"];
    let receipts = run_verifiers(
        &root.0,
        &ids.map(|id| (id, BTreeSet::new())).into(),
        jobs(6),
        // This tests overlap, not how quickly Python starts under load.
        Duration::from_secs(20),
    );
    for id in ids {
        assert_eq!(
            receipts[id].outcome,
            Outcome::Passed,
            "{}",
            receipts[id].detail
        );
    }
    assert_eq!(fs::read_to_string(root.0.join("state")).unwrap(), "0 2 4");
    let dirs =
        ["one", "two", "three", "four"].map(|step| fs::read_to_string(root.0.join(step)).unwrap());
    assert_eq!(BTreeSet::from(dirs).len(), 4);
}

#[test]
fn verifier_timeout_reads_the_override_and_rejects_bad_values() {
    assert_eq!(
        super::verifier_timeout(None).unwrap(),
        Duration::from_secs(300)
    );
    assert_eq!(
        super::verifier_timeout(Some("1".as_ref())).unwrap(),
        Duration::from_secs(1)
    );
    assert_eq!(
        super::verifier_timeout(Some("7200".as_ref())).unwrap(),
        Duration::from_secs(7200)
    );
    assert_eq!(
        super::verifier_timeout(Some("600".as_ref())).unwrap(),
        Duration::from_secs(600)
    );
    assert_eq!(
        super::verifier_timeout(Some(" 900 ".as_ref())).unwrap(),
        Duration::from_secs(900)
    );
    for bad in [
        b"".as_slice(),
        b"0",
        b"7201",
        b"-5",
        b"1.5",
        b"ten",
        b"\xff",
        b"18446744073709551616",
    ] {
        assert!(
            super::verifier_timeout(Some(std::ffi::OsStr::from_bytes(bad))).is_err(),
            "{bad:?} must be rejected"
        );
    }
}

#[test]
fn explicit_timeout_does_not_expand_for_cargo_batches() {
    const MARKER: &str = "PLASTIC_TIMEOUT_TEST_CHILD";
    if std::env::var_os(MARKER).is_none() {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "parity::tests::explicit_timeout_does_not_expand_for_cargo_batches",
            ])
            .env(MARKER, "1")
            // Room for each quick batch to start under machine load; the slow test still overruns it.
            .env(VERIFIER_TIMEOUT_ENV, "6")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{stdout}"
        );
        return;
    }
    let scratch = cargo_fixture();
    let root = &scratch.0;
    let mut source = String::from(
        r#"#[test] fn z_slow() {
    std::thread::sleep(std::time::Duration::from_millis(8400));
    std::fs::write("completed-slow-test", "").unwrap();
}"#,
    );
    for i in 0..10 {
        writeln!(source, "#[test] fn quick_{i}() {{}}").unwrap();
    }
    fs::write(root.join("tests/deadline.rs"), source).unwrap();
    let target = CargoTarget {
        package: "parity-fixture",
        target: "deadline",
    };
    assert!(
        cargo_command(root, target, 1)
            .arg("--no-run")
            .status()
            .unwrap()
            .success()
    );
    let slow = "cargo:parity-fixture::deadline::z_slow";
    write_test_ledger(
        root,
        (0..10)
            .map(|i| vec![format!("cargo:parity-fixture::deadline::quick_{i}")])
            .chain([vec![slow.to_owned()]]),
    );
    let report = run_in(root, None, None, None, HeatmapOptions::default()).unwrap();
    assert_eq!(report["verifiers"][slow]["detail"], "Verifier timed out");
    assert_eq!(report["counts"]["verified"], 10);
    assert_eq!(report["counts"]["partial"], 1);
    assert!(!root.join("completed-slow-test").exists());
}

#[test]
fn ledger_cli_rejects_every_run_mode_and_filter() {
    use clap::Parser as _;
    let base = [
        "plastic",
        "parity",
        "--from-ledger",
        "--readme",
        "README.md",
        "--last-full-run",
        "2026-11-21 (a0d88d7)",
    ];
    assert!(crate::Cli::try_parse_from(base).is_ok());
    for args in [
        &["--full"][..],
        &["--fast"],
        &["--critical"],
        &["--critical", "--gui", "carry"],
        &["--area", "cli"],
        &["--id", "cli.media.grab"],
        &["--report", "out.md"],
        &["--from-report", "report.json"],
        &["--jobs", "1"],
        &["--skip-kind", "gui"],
    ] {
        let error = crate::Cli::try_parse_from(base.into_iter().chain(args.iter().copied()))
            .err()
            .expect("arguments conflicted");
        assert_eq!(
            error.kind(),
            clap::error::ErrorKind::ArgumentConflict,
            "{args:?}: {error}"
        );
    }
}

#[test]
fn from_ledger_publishes_statuses_without_running_verifiers_and_replaces_the_footnote() {
    let scratch = scratch();
    let root = &scratch.0;
    init_heatmap_checkout(root);
    // These verifiers would fail if anything ran them: the test file does not exist.
    let missing = "node:missing.test.mjs::never-runs";
    let mut rows = vec![
        entry(Status::Verified, &[missing]),
        entry(Status::Partial, &[missing]),
        entry(Status::Open, &[missing]),
        entry(Status::Verified, &[missing]),
        entry(Status::Excluded, &[]),
    ];
    rows[4].notes = "Not part of scope".into();
    for (index, row) in rows.iter_mut().enumerate() {
        row.id = format!("cli.ledger-{index}");
    }
    fs::write(
        root.join("parity/obligations/fixture.json"),
        serde_json::to_vec(&rows).unwrap(),
    )
    .unwrap();
    fs::write(
        root.join(WORKFLOW_CRITICAL_PATH),
        r#"{"ids":{"cli.ledger-0":"used","cli.ledger-1":"used","cli.ledger-2":"used"}}"#,
    )
    .unwrap();
    let svg_path = root.join("out.svg");
    let readme_path = root.join("README.md");
    fs::write(&readme_path, "# Plastic\r\n\r\n## Keep\r\n").unwrap();
    let publish = |footnote: &str| {
        super::run_in(
            root,
            None,
            None,
            None,
            VerifierOptions::default(),
            HeatmapOptions {
                svg: Some(&svg_path),
                readme: Some(&readme_path),
                from_ledger: true,
                last_full_run: Some(footnote),
                ..HeatmapOptions::default()
            },
        )
    };
    let report = publish("2026-11-21 (a0d88d7)").unwrap();
    assert_eq!(
        report,
        serde_json::json!({"mode":"ledger","counts":{"open":1,"partial":1,"verified":2,"excluded":1},"critical":{"verified":1,"total":3}})
    );
    let first = fs::read_to_string(&readme_path).unwrap();
    assert_eq!(
        first,
        "# Plastic\r\n\r\n<!-- parity:start -->\r\n![Parity](out.svg)\r\n\r\n2 verified · 1 partial · 1 open · 1 excluded · 50% of in-scope\r\nworkflow-critical: 1/3 verified\r\nStatuses from per-PR proofs; last full re-run: 2026-11-21 (a0d88d7)\r\n<!-- parity:end -->\r\n\r\n## Keep\r\n"
    );
    let svg = fs::read_to_string(&svg_path).unwrap();
    assert_eq!(
        svg.matches(r##"fill="#F0884A" opacity="0.45""##).count(),
        1,
        "one partial dot"
    );
    assert_eq!(
        svg.matches(r##"fill="#F0884A""##).count(),
        3,
        "verified plus partial"
    );
    assert_eq!(
        svg.matches(r##"fill="#4A5060"/>"##).count(),
        1,
        "one open dot"
    );
    assert_eq!(
        svg.matches(r##"opacity="0.15""##).count(),
        1,
        "one excluded dot"
    );
    assert!(!root.join("parity/REPORT.json").exists());
    // Publishing again replaces the footnote instead of adding a second one.
    publish("2026-11-22 (bf16fde)").unwrap();
    let readme = fs::read_to_string(&readme_path).unwrap();
    assert_eq!(
        readme,
        first.replace("2026-11-21 (a0d88d7)", "2026-11-22 (bf16fde)")
    );
    assert_eq!(
        readme_critical_line(&readme, 0, 3, 1).unwrap(),
        readme.replace("1/3 verified", "0/3 verified (1 pending GUI proof)")
    );
    fs::create_dir_all(root.join("parity")).unwrap();
    fs::write(root.join("parity/STATUS.md"), &readme).unwrap();
    let refresh = include_str!("refresh-parity.sh");
    let helpers = refresh
        .split_once("\nsummary_line()")
        .unwrap()
        .1
        .split_once("\nscope=full")
        .unwrap()
        .0;
    let refresh = |body: &str| {
        let output = Command::new("zsh")
            .args([
                "-c",
                &format!("set -euo pipefail\nsummary_line(){helpers}\n{body}"),
            ])
            .current_dir(root)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{body}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    };
    assert_eq!(
        refresh("scope=critical; summary_line parity/STATUS.md"),
        "workflow-critical: 1/3 verified\n"
    );
    fs::write(root.join("lf.md"), readme.replace("\r\n", "\n")).unwrap();
    assert_eq!(
        refresh("scope=full; summary_line lf.md"),
        "2 verified · 1 partial · 1 open · 1 excluded · 50% of in-scope\n"
    );
    fs::write(
        root.join("staged.md"),
        readme_critical_line(&readme, 0, 3, 0).unwrap(),
    )
    .unwrap();
    fs::write(root.join("proof.json"), serde_json::to_vec(&serde_json::json!({
        "mode": "critical", "area_filter": null, "id_filter": null,
        "items": (0..3).map(|i| serde_json::json!({"id": format!("cli.ledger-{i}"), "effective_status": "open"})).collect::<Vec<_>>(),
        "counts": {"verified": 0, "open": 3, "partial": 0, "excluded": 0},
        "verifiers": { missing: {"execution": "ran", "outcome": "failed"} },
        "witnessed_failures": [missing]
    })).unwrap()).unwrap();
    assert_eq!(
        refresh("parity_python proof.json critical staged.md"),
        "report ok: 3 obligations, 1 verifiers\n"
    );
    for invalid in [
        "",
        "two\nlines",
        "two\rlines",
        "two\u{2028}lines",
        "2026-11-21 <!-- parity:end -->",
    ] {
        assert!(publish(invalid).is_err(), "{invalid:?}");
        assert_eq!(fs::read_to_string(&readme_path).unwrap(), readme);
        assert_eq!(fs::read_to_string(&svg_path).unwrap(), svg);
    }
    assert!(
        super::run_in(
            root,
            None,
            None,
            None,
            VerifierOptions::default(),
            HeatmapOptions {
                readme: Some(&readme_path),
                from_ledger: true,
                ..HeatmapOptions::default()
            }
        )
        .is_err(),
        "--from-ledger needs --last-full-run"
    );
}

#[test]
fn svg_only_ledger_publish_validates_critical_tags_before_writing() {
    let scratch = scratch();
    let root = &scratch.0;
    heatmap_ledger(root, &entry(Status::Open, &[]));
    fs::write(
        root.join(WORKFLOW_CRITICAL_PATH),
        r#"{"ids":{"cli.unknown":"typo"}}"#,
    )
    .unwrap();
    let svg = root.join("parity.svg");
    fs::write(&svg, "old svg").unwrap();
    assert!(
        run_in(
            root,
            None,
            None,
            None,
            HeatmapOptions {
                svg: Some(&svg),
                from_ledger: true,
                last_full_run: Some("2026-11-21 (a0d88d7)"),
                ..HeatmapOptions::default()
            }
        )
        .is_err()
    );
    assert_eq!(fs::read_to_string(svg).unwrap(), "old svg");
}

#[test]
fn publish_script_protects_checkouts_and_reports_push_rejection() {
    let scratch = scratch();
    let root = scratch.0.canonicalize().unwrap();
    let git = |cwd: &Path, args: &[&str]| {
        let output = Command::new("git")
            .args(args)
            .current_dir(cwd)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .unwrap()
            .trim_end()
            .to_string()
    };
    git(&root, &["init", "-q", "-b", "main"]);
    git(&root, &["config", "user.name", "Parity Test"]);
    git(&root, &["config", "user.email", "parity@example.invalid"]);
    fs::create_dir(root.join("docs")).unwrap();
    fs::write(root.join(".gitignore"), "/target\n/.worktrees/\n").unwrap();
    fs::create_dir_all(root.join("parity")).unwrap();
    fs::write(root.join("parity/STATUS.md"), "1 verified · 0 partial\n").unwrap();
    fs::write(root.join("docs/parity.svg"), "old svg").unwrap();
    fs::write(root.join("other"), "keep this commit unchanged").unwrap();
    let script = root.join("parity/tools/publish-ledger.sh");
    fs::write(&script, include_str!("publish-ledger.sh")).unwrap();
    git(&root, &["add", "."]);
    git(
        &root,
        &[
            "commit",
            "-qm",
            "docs(parity): refresh heatmap (0 -> 1 verified)",
        ],
    );
    let full = git(&root, &["rev-parse", "HEAD"]);
    git(
        &root,
        &[
            "commit",
            "--allow-empty",
            "-qm",
            "docs(parity): refresh heatmap (1 -> 1 verified)",
        ],
    );
    let fast = git(&root, &["rev-parse", "HEAD"]);
    let remote = root.join(".worktrees/remote.git");
    fs::create_dir(root.join(".worktrees")).unwrap();
    git(
        &root,
        &["clone", "-q", "--bare", ".", remote.to_str().unwrap()],
    );
    git(
        &root,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    let target = root.join(".worktrees/publisher");
    git(
        &root,
        &[
            "worktree",
            "add",
            "-q",
            "--detach",
            target.to_str().unwrap(),
            &full,
        ],
    );

    let bin = root.join(".worktrees/bin");
    fs::create_dir(&bin).unwrap();
    let taskpolicy = bin.join("taskpolicy");
    fs::write(
        &taskpolicy,
        r#"#!/bin/zsh
set -euo pipefail
mkdir -p target/release
print -r -- '#!/bin/zsh
set -euo pipefail
for arg in "$@"; do
  if [[ $arg == --last-full-run ]]; then
    shift
    footnote=$1
    break
  fi
  shift
done
print -r -- "2 verified · 0 partial
workflow-critical: 1/1 verified
Statuses from per-PR proofs; last full re-run: $footnote" > parity/STATUS.md
print -r -- "new svg" > docs/parity.svg
print -r -- "unrelated local change" > other' > target/release/plastic
chmod +x target/release/plastic
"#,
    )
    .unwrap();
    fs::set_permissions(&taskpolicy, fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::join_paths(
        std::iter::once(bin).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let publish = |worktree: &Path| {
        Command::new("zsh")
            .args([script.as_os_str(), full.as_ref()])
            .current_dir(&root)
            .env("PATH", &path)
            .env("PUBLISH_WORKTREE", worktree)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .output()
            .unwrap()
    };
    let refusal = |worktree: &Path, message: &str| {
        let output = publish(worktree);
        assert!(!output.status.success());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(message), "{error}");
    };
    refusal(&root, "cannot be the invoking checkout");
    fs::write(target.join("untracked"), "keep me").unwrap();
    refusal(&target, "has local changes");
    assert_eq!(git(&target, &["rev-parse", "HEAD"]), full);
    fs::remove_file(target.join("untracked")).unwrap();
    fs::write(target.join("other"), "staged edit").unwrap();
    git(&target, &["add", "other"]);
    refusal(&target, "has local changes");
    assert_eq!(git(&target, &["diff", "--cached", "--name-only"]), "other");
    assert_eq!(git(&target, &["rev-parse", "HEAD"]), full);

    let reject = remote.join("hooks/pre-receive");
    fs::write(
        &reject,
        "#!/bin/sh\nset -eu\nprintf 'Fixture rejected push\\n' >&2\nexit 1\n",
    )
    .unwrap();
    fs::set_permissions(&reject, fs::Permissions::from_mode(0o755)).unwrap();
    let rejecting = root.join(".worktrees/rejecting");
    refusal(&rejecting, "push to origin/main failed");
    assert_eq!(git(&remote, &["rev-parse", "main"]), fast);
    assert_eq!(
        git(
            &rejecting,
            &["diff-tree", "--no-commit-id", "--name-only", "-r", "HEAD"]
        ),
        "docs/parity.svg\nparity/STATUS.md"
    );
    assert_eq!(git(&rejecting, &["diff", "--name-only"]), "other");
    let last = git(&root, &["show", "-s", "--format=%cs (%h)", &full]);
    assert!(
        fs::read_to_string(rejecting.join("parity/STATUS.md"))
            .unwrap()
            .contains(&format!("last full re-run: {last}\n"))
    );
    assert_eq!(git(&root, &["branch", "--show-current"]), "main");
    assert_eq!(git(&root, &["rev-parse", "HEAD"]), fast);
    assert_eq!(git(&root, &["status", "--porcelain=v1"]), "");
}

#[test]
fn deliberate_rows_need_a_decision_heading_and_count_as_closed() {
    let scratch = scratch();
    let root = &scratch.0;
    let mut row = entry(Status::Deliberate, &["contract:never-runs"]);
    let load_error = |row: &Obligation| {
        heatmap_ledger(root, row);
        load(root).err().map(|error| error.to_string())
    };

    row.notes = "Behaves differently on purpose.".into();
    assert!(
        load_error(&row)
            .unwrap()
            .contains("must link its parity/DECISIONS.md#<anchor>")
    );

    row.notes = "Deliberate difference: see parity/DECISIONS.md#one-exact-preview-renderer.".into();
    fs::write(
        root.join("parity/DECISIONS.md"),
        "# Decisions\n\n```markdown\n### One exact preview renderer\n```\n",
    )
    .unwrap();
    assert!(
        load_error(&row)
            .unwrap()
            .contains("no heading for #one-exact-preview-renderer")
    );

    fs::write(
        root.join("parity/DECISIONS.md"),
        "# Decisions\n\n<!--\n### One exact preview renderer\n-->\n",
    )
    .unwrap();
    assert!(
        load_error(&row)
            .unwrap()
            .contains("no heading for #one-exact-preview-renderer")
    );

    fs::write(
        root.join("parity/DECISIONS.md"),
        "# Decisions\n\n### One exact preview renderer\n",
    )
    .unwrap();
    row.notes = "See parity/DECISIONS.md#one-exact-preview-renderer/invalid.".into();
    assert!(load_error(&row).unwrap().contains("must link"));
    row.notes = "See parity/DECISIONS.md#one-exact-preview-renderer.".into();
    assert_eq!(load_error(&row), None);

    // Closed by decision: its verifiers are not needed and it keeps its status.
    let all = load(root).unwrap();
    assert!(verifier_specs(&all, |_| true).is_empty());
    assert_eq!(effective(&all[0], &BTreeMap::new()), Status::Deliberate);

    let counts = Counts {
        verified: 2,
        open: 1,
        deliberate: 1,
        ..Counts::default()
    };
    let block = readme_block(
        "<!-- parity:start -->\n<!-- parity:end -->\n",
        &counts,
        None,
        "p.svg",
    )
    .unwrap();
    assert!(
        block.contains(
            "2 verified · 0 partial · 1 open · 0 excluded · 1 deliberate · 75% of in-scope"
        ),
        "{block}"
    );
    assert!(
        !serde_json::to_string(&Counts::default())
            .unwrap()
            .contains("deliberate")
    );
}

#[test]
fn parity_artifacts_cannot_overwrite_the_decision_document() {
    let scratch = scratch();
    let root = &scratch.0;
    let mut row = entry(Status::Deliberate, &[]);
    row.notes = "See parity/DECISIONS.md#kept-by-design.".into();
    heatmap_ledger(root, &row);
    let decisions = root.join("parity/DECISIONS.md");
    let original = "# Decisions\n\n### Kept by design\n";
    fs::write(&decisions, original).unwrap();

    let live = run_in(root, None, None, Some(&decisions), HeatmapOptions::default());
    let published = run_in(
        root,
        None,
        None,
        None,
        HeatmapOptions {
            svg: Some(&decisions),
            from_ledger: true,
            last_full_run: Some("2026-11-23 (abcdef0)"),
            ..HeatmapOptions::default()
        },
    );
    assert_eq!(fs::read_to_string(&decisions).unwrap(), original);
    for result in [live, published] {
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("cannot overwrite or add a ledger input")
        );
    }
}

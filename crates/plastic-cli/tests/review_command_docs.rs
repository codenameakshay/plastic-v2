#[test]
fn queued_proxy_example_documents_the_status_condition_and_command() {
    let docs = include_str!("../../../skills/plastic/commands/media.md");

    assert!(docs.contains("plastic media add ./demo.plastic second-angle.mov --proxy-later --json"));
    assert!(docs.contains("plastic media proxy-job \"$job_id\" --json"));
    let wrapped_prose = docs.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(wrapped_prose.contains("If the video import queued a proxy job, set `job_id` to the returned"));
    assert!(wrapped_prose.contains("`.proxy_status.jobId` before running `media proxy-job`."));
    assert!(wrapped_prose.contains("each added row has its own `.added[].proxy_status`."));
    assert!(wrapped_prose.contains("Still-image imports return no `proxy_status`."));
}

#[test]
fn still_import_with_proxy_later_has_no_queued_job() {
    let fixture = support::Fixture::new();
    let report = fixture.json(&[
        "media",
        "add",
        "$project",
        "still.png",
        "--proxy-later",
    ]);

    assert_eq!(report["media"], "still");
    assert!(report.get("proxy_status").is_none(), "{report}");
    assert!(report.get("derivative_error").is_none(), "{report}");
}
#[path = "../../../parity/contracts/support.rs"]
mod support;

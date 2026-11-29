use super::*;

#[test]
fn no_person_means_a_completed_empty_detection_for_each_active_source() {
    let mut reports = SubjectReports::default();
    let early = (Time::from_millis(0), Time::from_millis(1000));
    let late = (Time::from_millis(2000), Time::from_millis(3000));
    let current = [("a", late.0), ("b", late.0)];
    let empty = SubjectDetection::Detected { subject_frames: Some(0), frames: 24 };
    reports.record(("a".into(), early, empty));
    reports.record(("b".into(), late, empty));
    assert_eq!(reports.caption_status(&current), None, "the old window must not count");
    reports.record(("a".into(), late, SubjectDetection::Detecting));
    assert_eq!(reports.caption_status(&current).unwrap().0, "Detecting person…");
    reports.record(("a".into(), late, SubjectDetection::Detected { subject_frames: None, frames: 24 }));
    assert_eq!(reports.caption_status(&current), None, "unknown is not empty");
    reports.record(("a".into(), late, empty));
    assert_eq!(reports.caption_status(&current).unwrap().0, "No person found");
    reports.record(("b".into(), late, SubjectDetection::Detected { subject_frames: Some(1), frames: 24 }));
    assert_eq!(reports.caption_status(&current).unwrap().0, "Subject matte ready");
    assert_eq!(reports.caption_status(&[("b", late.0), ("unchecked", late.0)]), None,
        "one ready source does not complete the active picture");
}

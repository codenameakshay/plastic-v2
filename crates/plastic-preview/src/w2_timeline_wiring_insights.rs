use super::*;

#[test]
fn insight_text_keeps_source_ranges_across_pauses() {
    let word = |text: &str, start: f64, end: f64| SpokenWord { text: text.into(), start, end };
    let lines = segments(&[
        word("first", 0.2, 0.45), word("part", 0.5, 0.7), word("after", 3.3, 3.6), word("the pause.", 3.7, 4.0),
    ]);
    assert_eq!(lines.len(), 2);
    assert_eq!((&*lines[0].text, lines[0].from, lines[0].to), ("first part", 0.2, 0.7));
    assert_eq!((&*lines[1].text, lines[1].from, lines[1].to), ("after the pause.", 3.3, 4.0));
}

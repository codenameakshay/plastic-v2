use super::FontSearch;
use crate::panels::u1_inspector_color::{Scratch, fixture, frame};
use plastic_core::{model::Look, ops, time::Time};
use serde_json::json;

#[test]
fn u1_inspector_font_search_prefers_exact_then_prefix_matches() {
    let search = FontSearch {
        families: ["A Courier", "Courier New", "Courier", "Inter", "Courier Prime"]
            .map(String::from).to_vec(),
        selected: 0,
        targets: Vec::new(),
    };
    assert_eq!(search.matches("  cOuRiEr "), ["Courier", "Courier New", "Courier Prime", "A Courier"]);
    assert_eq!(search.matches("er n"), ["Courier New"]);
    assert!(search.matches("absent").is_empty());
    assert_eq!(search.matches("").len(), 5);
}

#[test]
fn u1_inspector_font_search_applies_the_chosen_family_to_rendered_text() {
    let search = FontSearch {
        families: ["Georgia", "Courier New", "Inter"].map(String::from).to_vec(),
        selected: 0,
        targets: vec!["title".into()],
    };
    let scratch = Scratch::new();
    let mut project = fixture(json!([{
        "id":"titles","name":"Titles","kind":"video","visible":true,"muted":false,
        "items":[{"id":"title","name":"Title","type":"text","text":"Mimi wide",
                  "start":0,"end":Time::from_millis(1500),"look":Look::default(),
                  "style":{"font_family":"Inter","font_size":170.}}]
    }]), json!({}));
    let original = frame(&scratch, &project, 15);
    assert!(search.targets_current(&project, &["title".into()]));
    assert!(!search.targets_current(&project, &[]));
    assert!(search.choice("courier ne", 1).is_none());
    let (_, set) = search.choice("courier ne", 0).unwrap();
    ops::apply(&mut project, &ops::Op::Patch { item: "title".into(), set }).unwrap();
    let painted = frame(&scratch, &project, 15);
    assert_ne!(painted, original);
    assert!(painted.as_chunks::<4>().0.iter().any(|p| p[0] > 200));
}

#[test]
fn u1_inspector_font_search_rejects_a_changed_selection_with_the_same_primary() {
    let title = |id, start| json!({
        "id":id,"name":id,"type":"text","text":id,"start":Time::from_millis(start),
        "end":Time::from_millis(start + 500),"look":Look::default(),"style":{"font_family":"Inter"}
    });
    let project = fixture(json!([{
        "id":"titles","name":"Titles","kind":"video","visible":true,"muted":false,
        "items":[title("a", 0), title("b", 500), title("c", 1000)]
    }]), json!({}));
    let search = FontSearch {
        families: vec!["Inter".into()],
        selected: 0,
        targets: vec!["a".into(), "b".into()],
    };
    assert!(search.targets_current(&project, &["a".into(), "b".into()]));
    assert!(!search.targets_current(&project, &["a".into()]));
    assert!(!search.targets_current(&project, &["a".into(), "c".into()]));
}

use super::*;

fn request(user: &str) -> Request {
    Request {
        provider: Provider::Claude,
        agent: "/bin/false".into(),
        dir: "/not-run".into(),
        playhead: 0.,
        selection: vec![],
        session: None,
        choice: Default::default(),
        skills: vec![],
        user: user.into(),
        attachments: vec![],
    }
}

#[test]
fn dispatch_keeps_fifo_order_except_for_steer_and_drops_the_withdrawn_turn() {
    let mut queue = queue::Queue::default();
    for label in ["one", "withdraw", "two", "steer", "three"] {
        assert!(queue.add(request(label)));
    }
    let ids: Vec<_> = queue.iter().map(|(id, _)| *id).collect();
    queue.withdraw(ids[1]);
    assert!(!queue.steer(ids[1]));
    assert!(queue.steer(ids[3]));
    let dispatched: Vec<_> = std::iter::from_fn(|| queue.next()).map(|request| request.user).collect();
    assert_eq!(dispatched, ["steer", "one", "two", "three"]);
}

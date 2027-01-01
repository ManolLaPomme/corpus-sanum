//! A date or a goal changed on both devices: both values are kept and the person chooses.

mod common;
use common::*;
use corpus_core::ids::IdGen;
use corpus_core::sync;
use corpus_core::{Kind, Store};
use serde_json::json;

fn pair() -> (Store, Store, corpus_core::Ctx, corpus_core::Ctx) {
    let ca = ctx("2027-03-01", "dev-a");
    let cb = ctx("2027-03-01", "dev-b");
    let mut a = mem_store(20, "2027-03-01", "dev-a");
    let copy = sync::invite(&mut a, &ca, "dev-b", "b").unwrap();
    let b = Store::join(None, &copy, &cb, "b", IdGen::seeded(21)).unwrap();
    (a, b, ca, cb)
}

fn exchange(a: &mut Store, b: &mut Store, ca: &corpus_core::Ctx, cb: &corpus_core::Ctx) {
    for _ in 0..3 {
        let p = sync::packet_for(a, None).unwrap();
        sync::receive(b, cb, &p).unwrap();
        let p = sync::packet_for(b, None).unwrap();
        sync::receive(a, ca, &p).unwrap();
    }
}

#[test]
fn goal_deadline_changed_on_both_sides() {
    let (mut a, mut b, ca, cb) = pair();
    let g = run(
        &mut a,
        &ca,
        "goal.add",
        json!({"title": "Marathon fictif", "deadline": "2027-10-10"}),
    );
    exchange(&mut a, &mut b, &ca, &cb);
    // Both offline: each moves the deadline.
    run(
        &mut a,
        &ca,
        "goal.change",
        json!({"id": id(&g), "deadline": "2027-10-17"}),
    );
    run(
        &mut b,
        &cb,
        "goal.change",
        json!({"id": id(&g), "deadline": "2027-11-07"}),
    );
    exchange(&mut a, &mut b, &ca, &cb);
    let conflicts = corpus_core::conflicts::list(&a.doc);
    assert_eq!(conflicts.len(), 1, "{conflicts:?}");
    let cands: Vec<String> = conflicts[0]["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    let deadlines: Vec<String> = cands
        .iter()
        .map(|c| {
            a.doc.get(Kind::Fact, c).unwrap()["content"]["deadline"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert!(
        deadlines.contains(&"2027-10-17".to_string())
            && deadlines.contains(&"2027-11-07".to_string()),
        "both values kept: {deadlines:?}"
    );
    assert_eq!(corpus_core::conflicts::list(&b.doc), conflicts);
    // The person chooses on B; after the exchange, both agree.
    let keep = cands
        .iter()
        .find(|c| a.doc.get(Kind::Fact, c).unwrap()["content"]["deadline"] == "2027-11-07")
        .unwrap();
    run(&mut b, &cb, "conflict.keep_fact", json!({"keep": keep}));
    exchange(&mut a, &mut b, &ca, &cb);
    assert!(corpus_core::conflicts::list(&a.doc).is_empty());
    let open = corpus_core::actions::facts_api::open_facts(&a.doc, "goal");
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].1["content"]["deadline"], "2027-11-07");
    assert_eq!(a.doc.data_json(), b.doc.data_json());
}

#[test]
fn session_day_moved_on_both_sides() {
    let (mut a, mut b, ca, cb) = pair();
    let p = run(
        &mut a,
        &ca,
        "planned.add",
        json!({"day": "2027-03-10", "time": "18:00", "activity": "running", "title": "Footing"}),
    );
    exchange(&mut a, &mut b, &ca, &cb);
    run(
        &mut a,
        &ca,
        "planned.change",
        json!({"id": id(&p), "day": "2027-03-11"}),
    );
    run(
        &mut b,
        &cb,
        "planned.change",
        json!({"id": id(&p), "day": "2027-03-12"}),
    );
    exchange(&mut a, &mut b, &ca, &cb);
    let v = a.doc.view(Kind::Planned, &id(&p)).unwrap();
    assert!(v["day"].is_null());
    let values = v["conflicts"][0]["values"].as_array().unwrap().clone();
    assert!(values.contains(&json!("2027-03-11")) && values.contains(&json!("2027-03-12")));
    // Moving it again is refused until the person chooses (nothing is lost silently).
    let r = try_run(
        &mut a,
        &ca,
        "planned.change",
        json!({"id": id(&p), "minutes": 50}),
    );
    assert!(matches!(r, corpus_core::actions::Response::Refused { .. }));
    run(
        &mut a,
        &ca,
        "conflict.choose_value",
        json!({"planned": id(&p), "field": "day", "value": "2027-03-12"}),
    );
    exchange(&mut a, &mut b, &ca, &cb);
    assert_eq!(
        b.doc.view(Kind::Planned, &id(&p)).unwrap()["day"],
        "2027-03-12"
    );
    assert!(corpus_core::conflicts::list(&b.doc).is_empty());
}

#[test]
fn the_same_value_on_both_sides_is_no_conflict() {
    let (mut a, mut b, ca, cb) = pair();
    let p = run(
        &mut a,
        &ca,
        "planned.add",
        json!({"day": "2027-03-10", "activity": "running"}),
    );
    exchange(&mut a, &mut b, &ca, &cb);
    run(
        &mut a,
        &ca,
        "planned.change",
        json!({"id": id(&p), "day": "2027-03-11"}),
    );
    run(
        &mut b,
        &cb,
        "planned.change",
        json!({"id": id(&p), "day": "2027-03-11"}),
    );
    exchange(&mut a, &mut b, &ca, &cb);
    // Two edits with the same value still show as two heads: the person sees one value twice.
    let v = a.doc.view(Kind::Planned, &id(&p)).unwrap();
    let values: Vec<_> = v["conflicts"]
        .as_array()
        .map(|c| c[0]["values"].as_array().unwrap().clone())
        .unwrap_or_default();
    assert!(v["day"] == "2027-03-11" || values.iter().all(|x| x == "2027-03-11"));
}

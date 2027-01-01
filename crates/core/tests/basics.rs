mod common;
use common::*;
use corpus_core::Kind;
use serde_json::json;

#[test]
fn goal_session_export_import() {
    let c = ctx("2027-01-04", "dev-a");
    let mut s = mem_store(1, "2027-01-04", "dev-a");
    let g = run(
        &mut s,
        &c,
        "goal.add",
        json!({"title": "Trail des crêtes", "deadline": "2027-06-12", "activity": "trail", "is_race": true, "distance_km": 32.5}),
    );
    let g2 = run(
        &mut s,
        &c,
        "goal.change",
        json!({"id": id(&g), "deadline": "2027-06-19"}),
    );
    let p = run(
        &mut s,
        &c,
        "planned.add",
        json!({"day": "2027-01-06", "activity": "running", "title": "Footing", "minutes": 45}),
    );
    run(
        &mut s,
        &c,
        "done.record",
        json!({"planned": id(&p), "day": "2027-01-04", "minutes": 40, "difficulty": 5, "pleasure": 8, "remark": "vent fort"}),
    );
    let f = s.doc.get(Kind::Fact, &id(&g2)).unwrap();
    assert_eq!(f["content"]["deadline"], "2027-06-19");
    assert_eq!(f["replaces"], id(&g).as_str());
    let e = run(&mut s, &c, "data.export", json!({}));
    let mut s2 = mem_store(2, "2027-01-04", "dev-b");
    run(&mut s2, &c, "data.import", json!({"export": e}));
    let e2 = run(&mut s2, &c, "data.export", json!({}));
    let e2 = with_person(&e2, &s2.doc.person(), &s.doc.person());
    assert_eq!(
        corpus_core::export::differences(&e["data"], &e2["data"]),
        Vec::<String>::new()
    );
}

#[test]
fn erase_single_device_removes_text_from_file() {
    let dir = tempfile::tempdir().unwrap();
    let c = ctx("2027-01-04", "dev-a");
    let mut s = corpus_core::Store::create(
        Some(dir.path()),
        &c,
        "phone",
        corpus_core::ids::IdGen::seeded(3),
    )
    .unwrap();
    let n = run(
        &mut s,
        &c,
        "note.add",
        json!({"text": "genou-secret-douleur"}),
    );
    let n2 = run(
        &mut s,
        &c,
        "note.change",
        json!({"id": id(&n), "text": "genou-secret-v2"}),
    );
    assert!(
        all_files(dir.path())
            .iter()
            .any(|(_, b)| contains(b, "genou-secret"))
    );
    run(
        &mut s,
        &c,
        "item.erase",
        json!({"kind": "facts", "id": id(&n2)}),
    );
    for (p, b) in all_files(dir.path()) {
        assert!(!contains(&b, "genou-secret"), "found in {}", p.display());
    }
    let s = corpus_core::Store::open(dir.path()).unwrap();
    assert_eq!(s.doc.count(Kind::Fact), 0);
}

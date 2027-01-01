//! Criterion: export then import loses nothing, compared field by field, on random people.

mod common;
use common::*;
use corpus_core::ids::IdGen;
use corpus_core::{Kind, Store, sync};
use rand::{RngExt, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde_json::json;

/// Run an action, confirming its warnings; a refusal (e.g. two sessions at the same time) changes nothing.
fn act(s: &mut Store, c: &corpus_core::Ctx, action: &str, args: serde_json::Value) {
    let r = try_run(s, c, action, args.clone());
    if let corpus_core::actions::Response::NeedsConfirmation { .. } = r {
        let keys = r.warning_keys();
        s.execute(
            c,
            &corpus_core::actions::Request::new(action, args).confirmed(&keys),
        )
        .unwrap();
    }
}

fn random_person(seed: u64) -> Store {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let c = ctx("2027-05-03", "dev-a");
    let mut a = mem_store(seed, "2027-05-03", "dev-a");
    // A second device makes concurrent changes, so conflicts and edit histories are exported too.
    let copy = sync::invite(&mut a, &c, "dev-b", "b").unwrap();
    let cb = ctx("2027-05-03", "dev-b");
    let mut b = Store::join(None, &copy, &cb, "b", IdGen::seeded(seed + 7)).unwrap();
    let texts = [
        "Genou\tdouloureux",
        "ligne1\nligne2",
        "guillemets \" et \\ barre",
        "émoji 🏃",
        "",
    ];
    for i in 0..rng.random_range(5..40) {
        let t = texts[rng.random_range(0..texts.len())];
        let on_b = rng.random_range(0..3) == 0;
        let (s, cc) = if on_b { (&mut b, &cb) } else { (&mut a, &c) };
        let day = format!("2027-05-{:02}", rng.random_range(3..29));
        match rng.random_range(0..9) {
            0 => {
                act(
                    s,
                    cc,
                    "goal.add",
                    json!({"title": format!("but {i} {t}"), "deadline": day, "distance_km": rng.random_range(1..100) as f64 / 3.0, "is_race": true}),
                );
            }
            1 => {
                act(
                    s,
                    cc,
                    "planned.add",
                    json!({"day": day, "time": format!("{:02}:15", rng.random_range(6..22)), "title": t, "content": {"steps": [{"instruction": t, "quantities": {"duration": 10.5}}]}}),
                );
            }
            2 => {
                act(
                    s,
                    cc,
                    "done.record",
                    json!({"day": "2027-05-02", "minutes": rng.random_range(1..200), "remark": t, "weather": {"temperature_c": -3.5, "night": true}, "measures": {"hr": [120, 140]}}),
                );
            }
            3 => {
                act(
                    s,
                    cc,
                    "health.add",
                    json!({"zone": "achilles", "side": "left", "title": t, "since": "2027-04-01"}),
                );
            }
            4 => {
                act(
                    s,
                    cc,
                    "setting.set",
                    json!({"key": "backup.monthly_copies", "value": rng.random_range(6..30)}),
                );
            }
            5 => {
                act(
                    s,
                    cc,
                    "checkin.record",
                    json!({"date": "2027-05-03", "zones": [{"zone": "knee", "score": rng.random_range(0..11)}], "word": t}),
                );
            }
            6 => {
                let ids: Vec<String> = s.doc.ids(Kind::Planned);
                if let Some(p) = ids.first() {
                    act(s, cc, "planned.change", json!({"id": p, "day": day}));
                }
            }
            7 => {
                let ids: Vec<String> = s
                    .doc
                    .ids(Kind::Fact)
                    .into_iter()
                    .filter(|i| s.doc.live(Kind::Fact, i))
                    .collect();
                if let Some(f) = ids.first() {
                    act(s, cc, "item.delete", json!({"kind": "facts", "id": f}));
                }
            }
            _ => {
                act(
                    s,
                    cc,
                    "availability.set",
                    json!({"days": [1, 3], "slots": [{"day": 1, "start": "07:00", "end": "08:00", "taste": "like"}]}),
                );
            }
        }
        if rng.random_range(0..4) == 0 {
            let p = sync::packet_for(&a, None).unwrap();
            sync::receive(&mut b, &cb, &p).unwrap();
            let p = sync::packet_for(&b, None).unwrap();
            sync::receive(&mut a, &c, &p).unwrap();
        }
    }
    let p = sync::packet_for(&b, None).unwrap();
    sync::receive(&mut a, &c, &p).unwrap();
    a
}

#[test]
fn export_then_import_loses_nothing() {
    let (mut with_conflicts, mut fields) = (0, 0usize);
    for seed in 0..200 {
        let mut a = random_person(seed);
        let c = ctx("2027-05-03", "dev-a");
        let e1 = run(&mut a, &c, "data.export", json!({}));
        let mut fresh = mem_store(seed + 1000, "2027-05-03", "dev-c");
        run(
            &mut fresh,
            &ctx("2027-05-03", "dev-c"),
            "data.import",
            json!({"export": e1}),
        );
        // Field by field, the imported data equals the original data (under the device's person id).
        let (pa, pf) = (a.doc.person(), fresh.doc.person());
        let imported = with_person(&fresh.doc.data_json(), &pf, &pa);
        let diff = corpus_core::export::differences(&a.doc.data_json(), &imported);
        assert!(diff.is_empty(), "seed {seed}: {diff:?}");
        let e2 = run(
            &mut fresh,
            &ctx("2027-05-03", "dev-c"),
            "data.export",
            json!({}),
        );
        let e2 = with_person(&e2, &pf, &pa);
        assert!(corpus_core::export::differences(&e1["data"], &e2["data"]).is_empty());
        // Conflicts survive the round trip.
        assert_eq!(
            corpus_core::conflicts::list(&a.doc),
            corpus_core::conflicts::list(&fresh.doc)
        );
        with_conflicts += usize::from(!corpus_core::conflicts::list(&a.doc).is_empty());
        fields += e1.to_string().matches("\":").count();
    }
    println!(
        "200 people exported and imported, {with_conflicts} with pending choices, {fields} fields compared"
    );
    assert!(with_conflicts > 5, "the cases do not exercise conflicts");
}

#[test]
fn the_comparison_sees_a_lost_field() {
    let mut a = random_person(3);
    let c = ctx("2027-05-03", "dev-a");
    let mut e = run(&mut a, &c, "data.export", json!({}));
    let first = e["data"]["facts"]
        .as_object()
        .unwrap()
        .keys()
        .next()
        .unwrap()
        .clone();
    e["data"]["facts"][&first]
        .as_object_mut()
        .unwrap()
        .remove("created_at");
    let mut fresh = mem_store(99, "2027-05-03", "dev-c");
    run(
        &mut fresh,
        &ctx("2027-05-03", "dev-c"),
        "data.import",
        json!({"export": e}),
    );
    let imported = with_person(&fresh.doc.data_json(), &fresh.doc.person(), &a.doc.person());
    let diff = corpus_core::export::differences(&a.doc.data_json(), &imported);
    assert_eq!(diff, vec![format!("/facts/{first}/created_at")]);
}

#[test]
fn an_import_goes_through_the_checks_and_keeps_what_is_refused() {
    let c = ctx("2027-03-01", "dev-a");
    let mut a = mem_store(41, "2027-03-01", "dev-a");
    let p = id(&run(
        &mut a,
        &c,
        "planned.add",
        json!({"day": "2027-03-02", "activity": "running"}),
    ));
    let mut e = run(&mut a, &c, "data.export", json!({}));
    let rec = |extra: serde_json::Value| {
        let mut r = json!({"person": "x", "created_at": "2027-02-01T08:00:00", "created_by": "person",
            "updated_at": "2027-02-01T08:00:00", "updated_by": "person"});
        r.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        r
    };
    e["data"]["done"]["x1"] = rec(
        json!({"day": "2027-02-01", "difficulty": 99, "pleasure": "a lot", "minutes": -40, "remark": "kept"}),
    );
    e["data"]["done"]["x2"] = rec(json!({"minutes": 30}));
    e["data"]["done"]["x3"] =
        rec(json!({"day": "2027-02-02", "planned": p, "done": true, "cause": "time"}));
    e["data"]["facts"]["f1"] = rec(json!({"rubric": "availability", "since": "2027-01-01",
        "content": {"days": [0, 6], "slots": [{"day": 2, "start": "19:00", "end": "18:00"}], "max_sessions": 3}}));
    e["data"]["facts"]["f2"] = rec(json!({"rubric": "no-such-rubric", "content": {}}));
    e["data"]["settings"]["backup.daily_copies"] = json!({"value": "seven"});
    e["data"]["settings"]["backup.monthly_copies"] = json!({"value": 6});
    e["data"]["meta"]["generation"] = json!(-5);
    let mut b = mem_store(42, "2027-03-01", "dev-z");
    let r = try_run(&mut b, &c, "data.import", json!({"export": e}));
    assert!(r.is_done(), "{r:?}");
    assert_eq!(b.doc.generation(), 1);
    let d = b.doc.get(Kind::Done, "x1").unwrap();
    assert_eq!(d["remark"], "kept");
    for f in ["difficulty", "pleasure", "minutes"] {
        assert!(d.get(f).is_none(), "{f} entered unchecked");
        assert!(d["extra"].get(f).is_some(), "{f} lost");
        assert!(d["extra_reasons"][f]["id"].is_string(), "{f}: no reason");
    }
    let x3 = b.doc.get(Kind::Done, "x3").unwrap();
    assert!(x3.get("cause").is_none() && x3["extra"]["cause"] == "time");
    let f1 = b.doc.get(Kind::Fact, "f1").unwrap();
    assert_eq!(f1["content"]["max_sessions"], 3);
    assert_eq!(f1["extra"]["content.days"], json!([0, 6]));
    assert!(f1["extra"]["content.slots"].is_array());
    // Records that cannot stand are set aside whole, with their reason; nothing is lost.
    assert!(!b.doc.exists(Kind::Done, "x2") && !b.doc.exists(Kind::Fact, "f2"));
    let aside = b.doc.simple_root(corpus_core::doc::SET_ASIDE);
    let ids: Vec<&str> = aside.values().map(|v| v["id"].as_str().unwrap()).collect();
    for i in ["x2", "f2", "backup.daily_copies"] {
        assert!(ids.contains(&i), "{i} not set aside: {ids:?}");
    }
    assert!(aside.values().all(|v| v["reason"]["id"].is_string()));
    assert_eq!(b.doc.person_settings()["backup.monthly_copies"], 6);
    assert!(!b.doc.person_settings().contains_key("backup.daily_copies"));
}

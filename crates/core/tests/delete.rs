//! Criteria: erased text is in no file (read byte by byte); a device that was
//! off during "delete everything" brings nothing back.

mod common;
use common::*;
use corpus_core::actions::{Request, Response};
use corpus_core::ids::IdGen;
use corpus_core::sync::{self, Outcome};
use corpus_core::{Kind, Store};
use serde_json::json;

fn files_contain(dirs: &[&std::path::Path], needle: &str) -> Vec<String> {
    dirs.iter()
        .flat_map(|d| all_files(d))
        .filter(|(_, b)| contains(b, needle))
        .map(|(p, _)| p.display().to_string())
        .collect()
}

#[test]
fn device_off_during_delete_everything_brings_nothing_back() {
    let (da, db, backups) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let ca = ctx("2027-02-01", "dev-a");
    let cb = ctx("2027-02-01", "dev-b");
    let mut a = Store::create(Some(da.path()), &ca, "a", IdGen::seeded(10)).unwrap();
    let copy = sync::invite(&mut a, &ca, "dev-b", "b").unwrap();
    let mut b = Store::join(Some(db.path()), &copy, &cb, "b", IdGen::seeded(11)).unwrap();
    run(
        &mut a,
        &ca,
        "note.add",
        json!({"text": "avant-effacement-AAA"}),
    );
    run(
        &mut b,
        &cb,
        "health.add",
        json!({"zone": "knee", "title": "avant-effacement-BBB"}),
    );
    run(
        &mut a,
        &ca,
        "backup.run",
        json!({"folder": backups.path().to_str().unwrap()}),
    );
    let (pa, pb) = (
        sync::packet_for(&a, None).unwrap(),
        sync::packet_for(&b, None).unwrap(),
    );
    sync::receive(&mut b, &cb, &pa).unwrap();
    sync::receive(&mut a, &ca, &pb).unwrap();
    run(
        &mut b,
        &cb,
        "backup.run",
        json!({"folder": backups.path().to_str().unwrap()}),
    );
    // B is now off. A deletes everything, then writes something new.
    let old_b_packet = sync::packet_for(&b, None).unwrap();
    let r = try_run(&mut a, &ca, "data.wipe_all", json!({}));
    assert!(
        matches!(r, corpus_core::actions::Response::NeedsConfirmation { .. }),
        "one warning first"
    );
    run(&mut a, &ca, "data.wipe_all", json!({}));
    run(&mut a, &ca, "note.add", json!({"text": "apres-effacement"}));
    assert!(files_contain(&[da.path(), backups.path()], "avant-effacement-AAA").is_empty());
    // B comes back and speaks first: refused, nothing imported.
    assert_eq!(
        sync::receive(&mut a, &ca, &old_b_packet).unwrap(),
        Outcome::SenderObsolete
    );
    assert!(files_contain(&[da.path()], "avant-effacement-BBB").is_empty());
    // A answers: B asks the person, then deletes its files and takes the new generation.
    let pa = sync::packet_for(&a, None).unwrap();
    assert_eq!(
        sync::receive(&mut b, &cb, &pa).unwrap(),
        Outcome::ConfirmWipe
    );
    assert_eq!(sync::accept_wipe(&mut b, &cb, &pa).unwrap(), Outcome::Wiped);
    let pb = sync::packet_for(&b, Some(&pa.version)).unwrap();
    sync::receive(&mut a, &ca, &pb).unwrap();
    for t in ["avant-effacement-AAA", "avant-effacement-BBB"] {
        let found = files_contain(&[da.path(), db.path(), backups.path()], t);
        assert!(found.is_empty(), "{t} found in {found:?}");
        for s in [&a, &b] {
            assert!(!contains(
                &s.doc.loro.export(loro::ExportMode::Snapshot).unwrap(),
                t
            ));
        }
    }
    assert_eq!(a.doc.generation(), 2);
    assert_eq!(a.doc.data_json(), b.doc.data_json());
    assert!(files_contain(&[db.path()], "apres-effacement").len() == 1);
}

#[test]
fn erase_cleans_previous_version_and_backups() {
    let (d, backups) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let c = ctx("2027-02-01", "dev-a");
    let mut s = Store::create(Some(d.path()), &c, "a", IdGen::seeded(12)).unwrap();
    let n = run(&mut s, &c, "note.add", json!({"text": "texte-prive-XYZ"}));
    let p = run(
        &mut s,
        &c,
        "planned.add",
        json!({"day": "2027-02-03", "title": "titre-prive-QRS", "activity": "running"}),
    );
    for day in ["2027-02-01", "2027-02-02", "2027-03-05"] {
        run(
            &mut s,
            &ctx(day, "dev-a"),
            "backup.run",
            json!({"folder": backups.path().to_str().unwrap()}),
        );
    }
    assert!(!files_contain(&[d.path(), backups.path()], "texte-prive-XYZ").is_empty());
    let r = try_run(
        &mut s,
        &c,
        "item.erase",
        json!({"kind": "facts", "id": id(&n)}),
    );
    assert!(matches!(
        r,
        corpus_core::actions::Response::NeedsConfirmation { .. }
    ));
    run(
        &mut s,
        &c,
        "item.erase",
        json!({"kind": "facts", "id": id(&n)}),
    );
    run(
        &mut s,
        &c,
        "item.erase",
        json!({"kind": "planned", "id": id(&p)}),
    );
    for t in ["texte-prive-XYZ", "titre-prive-QRS"] {
        let found = files_contain(&[d.path(), backups.path()], t);
        assert!(found.is_empty(), "{t} found in {found:?}");
    }
    // The backups still open, without the erased records.
    for (_, path) in corpus_core::backup::list(backups.path(), &s.doc.person()) {
        let doc = corpus_core::PersonDoc::from_bytes(&std::fs::read(path).unwrap(), 5).unwrap();
        assert_eq!(doc.count(Kind::Fact), 0);
    }
}

#[test]
fn soft_delete_restore_then_erase_due() {
    let c = ctx("2027-02-01", "dev-a");
    let mut s = mem_store(13, "2027-02-01", "dev-a");
    let n = run(&mut s, &c, "note.add", json!({"text": "a garder"}));
    run(
        &mut s,
        &c,
        "item.delete",
        json!({"kind": "facts", "id": id(&n)}),
    );
    assert!(!s.doc.live(Kind::Fact, &id(&n)));
    run(
        &mut s,
        &c,
        "item.restore",
        json!({"kind": "facts", "id": id(&n)}),
    );
    assert!(s.doc.live(Kind::Fact, &id(&n)));
    run(
        &mut s,
        &c,
        "item.delete",
        json!({"kind": "facts", "id": id(&n)}),
    );
    // The days count from the first housekeeping that sees the deletion here.
    for day in ["2027-02-01", "2027-02-05"] {
        let early = run(&mut s, &ctx(day, "dev-a"), "data.erase_due", json!({}));
        assert_eq!(early["erased"].as_array().unwrap().len(), 0);
    }
    let due = run(
        &mut s,
        &ctx("2027-02-08", "dev-a"),
        "data.erase_due",
        json!({}),
    );
    assert_eq!(due["erased"].as_array().unwrap().len(), 1);
    assert!(!s.doc.exists(Kind::Fact, &id(&n)));
}

#[test]
fn removed_device_must_rejoin() {
    let ca = ctx("2027-02-01", "dev-a");
    let cb = ctx("2027-02-01", "dev-b");
    let mut a = mem_store(14, "2027-02-01", "dev-a");
    let copy = sync::invite(&mut a, &ca, "dev-b", "b").unwrap();
    let mut b = Store::join(None, &copy, &cb, "b", IdGen::seeded(15)).unwrap();
    sync::receive(&mut a, &ca, &sync::packet_for(&b, None).unwrap()).unwrap();
    // B is lost; A removes it, then erases a note: A alone decides the deletion point.
    run(
        &mut b,
        &cb,
        "note.add",
        json!({"text": "ecrit sur b perdu"}),
    );
    let n = run(&mut a, &ca, "note.add", json!({"text": "a effacer"}));
    run(&mut a, &ca, "device.remove", json!({"device": "dev-b"}));
    run(
        &mut a,
        &ca,
        "item.erase",
        json!({"kind": "facts", "id": id(&n)}),
    );
    let va = a.doc.loro.oplog_vv().encode();
    let out = sync::receive(&mut a, &ca, &sync::packet_for(&b, Some(&va)).unwrap()).unwrap();
    assert_eq!(out, Outcome::SenderMustRejoin);
    let copy = sync::invite(&mut a, &ca, "dev-b", "b").unwrap();
    sync::rejoin(&mut b, &cb, &copy).unwrap();
    let va = a.doc.loro.oplog_vv().encode();
    sync::receive(&mut a, &ca, &sync::packet_for(&b, Some(&va)).unwrap()).unwrap();
    assert_eq!(a.doc.data_json(), b.doc.data_json());
}

#[test]
fn changes_of_a_removed_device_are_refused_even_before_any_erasure() {
    let ca = ctx("2027-02-01", "dev-a");
    let cb = ctx("2027-02-01", "dev-b");
    let mut a = mem_store(16, "2027-02-01", "dev-a");
    let copy = sync::invite(&mut a, &ca, "dev-b", "b").unwrap();
    let mut b = Store::join(None, &copy, &cb, "b", IdGen::seeded(17)).unwrap();
    run(&mut a, &ca, "device.remove", json!({"device": "dev-b"}));
    // B does not know yet; nothing was erased, so its changes could still be read.
    run(
        &mut b,
        &cb,
        "note.add",
        json!({"text": "written on a removed device"}),
    );
    let out = sync::receive(&mut a, &ca, &sync::packet_for(&b, None).unwrap()).unwrap();
    assert_eq!(out, Outcome::SenderMustRejoin);
    assert!(!a.doc.data_json().to_string().contains("removed device"));
}

#[test]
fn a_clock_ahead_never_shortens_the_days_before_erasing() {
    let c = ctx("2027-03-01", "dev-a");
    let mut a = mem_store(31, "2027-03-01", "dev-a");
    let g = id(&run(
        &mut a,
        &c,
        "goal.add",
        json!({"title": "Goal", "deadline": "2027-06-12"}),
    ));
    run(&mut a, &c, "item.delete", json!({"kind": "facts", "id": g}));
    // The phone thinks it is a month later, and does its housekeeping.
    let wrong = ctx("2027-04-01", "dev-a");
    let r = run(&mut a, &wrong, "data.erase_due", json!({}));
    assert_eq!(r["erased"].as_array().unwrap().len(), 0);
    // The next day (clock right again), the goal can still be restored.
    let back = try_run(
        &mut a,
        &ctx("2027-03-02", "dev-a"),
        "item.restore",
        json!({"kind": "facts", "id": g}),
    );
    assert!(back.is_done(), "{back:?}");
    // A deletion stamped in the future (another device's clock ahead) is never due.
    let mut f = serde_json::Map::new();
    f.insert("deleted_at".into(), json!("2030-01-01T00:00:00"));
    a.doc
        .update_record(Kind::Fact, &g, &f, &c, &mut || "e".into())
        .unwrap();
    for day in ["2027-03-03", "2027-03-20", "2027-04-20"] {
        let r = run(&mut a, &ctx(day, "dev-a"), "data.erase_due", json!({}));
        assert_eq!(r["erased"].as_array().unwrap().len(), 0, "{day}");
    }
}

#[test]
fn only_the_person_erases_for_good() {
    let c = ctx("2027-03-01", "dev-a");
    let mut a = mem_store(32, "2027-03-01", "dev-a");
    let copy = sync::invite(&mut a, &c, "dev-b", "b").unwrap();
    let _b = Store::join(
        None,
        &copy,
        &ctx("2027-03-01", "dev-b"),
        "b",
        IdGen::seeded(33),
    );
    let g = id(&run(
        &mut a,
        &c,
        "goal.add",
        json!({"title": "Trail", "deadline": "2027-06-12"}),
    ));
    for author in [
        corpus_core::Author::Connector,
        corpus_core::Author::AiApproved,
    ] {
        let mut x = c.clone();
        x.author = author;
        for (action, args) in [
            ("item.erase", json!({"kind": "facts", "id": g})),
            ("data.wipe_all", json!({})),
            ("device.remove", json!({"device": "dev-b"})),
            (
                "setting.set",
                json!({"key": "data.erase_after_days", "value": 0}),
            ),
        ] {
            let r = a
                .execute(&x, &Request::new(action, args).confirmed(&all_keys()))
                .unwrap();
            assert!(
                matches!(r, Response::Refused { .. }),
                "{author:?} may {action}"
            );
        }
        // Deleting stays possible, and can be undone.
        run(&mut a, &x, "item.delete", json!({"kind": "facts", "id": g}));
        run(
            &mut a,
            &c,
            "item.restore",
            json!({"kind": "facts", "id": g}),
        );
    }
    assert!(a.doc.live(Kind::Fact, &g));
    assert_eq!(a.doc.generation(), 1);
}

fn all_keys() -> Vec<String> {
    ["erase-final", "wipe-all", "setting-safety"]
        .iter()
        .map(|s| s.to_string())
        .chain((0..4).map(|i| format!("setting-outside-advised-{i}")))
        .collect()
}

fn goal_in(s: &mut Store, c: &corpus_core::Ctx, title: &str) -> String {
    id(&run(
        s,
        c,
        "goal.add",
        json!({"title": title, "deadline": "2027-06-12"}),
    ))
}

#[test]
fn a_missing_backup_folder_is_cleaned_when_it_comes_back() {
    let t = tempfile::tempdir().unwrap();
    let (d, cloud, card) = (
        t.path().join("a"),
        t.path().join("cloud"),
        t.path().join("card"),
    );
    let c = ctx("2027-01-04", "dev-a");
    let mut s = Store::create(Some(&d), &c, "a", IdGen::seeded(34)).unwrap();
    let g = goal_in(&mut s, &c, "SECRET-goal");
    for f in [&cloud, &card] {
        run(
            &mut s,
            &c,
            "backup.run",
            json!({"folder": f.to_str().unwrap()}),
        );
    }
    // The card is out while the goal is erased for good.
    let out = t.path().join("card-out");
    std::fs::rename(&card, &out).unwrap();
    run(&mut s, &c, "item.erase", json!({"kind": "facts", "id": g}));
    assert!(files_contain(&[&cloud], "SECRET-goal").is_empty());
    assert!(!s.pending_messages().is_empty(), "the person is not told");
    std::fs::rename(&out, &card).unwrap();
    // Any later action does what was left.
    goal_in(&mut s, &c, "other");
    assert!(files_contain(&[&card], "SECRET-goal").is_empty());
    assert!(s.pending_messages().is_empty());
    // Delete everything while the card is out: the card is not forgotten.
    let g = goal_in(&mut s, &c, "SECRET-two");
    run(
        &mut s,
        &c,
        "backup.run",
        json!({"folder": card.to_str().unwrap()}),
    );
    let _ = g;
    std::fs::rename(&card, &out).unwrap();
    run(&mut s, &c, "data.wipe_all", json!({}));
    std::fs::rename(&out, &card).unwrap();
    drop(s);
    let s = Store::open(&d).unwrap();
    for t in ["SECRET-two", "SECRET-goal", "other"] {
        assert!(files_contain(&[&card, &cloud, &d], t).is_empty(), "{t}");
    }
    assert!(s.pending_messages().is_empty());
}

#[test]
fn a_damaged_backup_copy_does_not_stop_the_cleanup() {
    let t = tempfile::tempdir().unwrap();
    let (d, cloud) = (t.path().join("a"), t.path().join("cloud"));
    let c = ctx("2027-01-04", "dev-a");
    let mut s = Store::create(Some(&d), &c, "a", IdGen::seeded(35)).unwrap();
    let g = goal_in(&mut s, &c, "SECRET-goal");
    for day in ["2027-01-02", "2027-01-03", "2027-01-04"] {
        run(
            &mut s,
            &ctx(day, "dev-a"),
            "backup.run",
            json!({"folder": cloud.to_str().unwrap()}),
        );
    }
    let damaged = cloud.join(s.doc.person()).join("2027-01-03.loro");
    std::fs::write(&damaged, b"damaged").unwrap();
    let r = try_run(&mut s, &c, "item.erase", json!({"kind": "facts", "id": g}));
    let r = match r {
        Response::NeedsConfirmation { .. } => s
            .execute(
                &c,
                &Request::new("item.erase", json!({"kind": "facts", "id": g}))
                    .confirmed(&r.warning_keys()),
            )
            .unwrap(),
        r => r,
    };
    assert!(r.is_done(), "the erase itself is done: {r:?}");
    assert!(files_contain(&[&cloud, &d], "SECRET-goal").is_empty());
    let left = s.pending_messages();
    assert_eq!(
        left.len(),
        1,
        "the damaged copy is left, and said: {left:?}"
    );
    // Once the damaged copy is gone, nothing is left to do.
    std::fs::remove_file(&damaged).unwrap();
    goal_in(&mut s, &c, "other");
    assert!(s.pending_messages().is_empty());
}

#[test]
fn erasing_a_session_erases_its_watch_recording() {
    let (d, cloud) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let c = ctx("2027-03-01", "dev-a");
    let mut a = Store::create(Some(d.path()), &c, "a", IdGen::seeded(51)).unwrap();
    let s = id(&run(
        &mut a,
        &c,
        "done.record",
        json!({"day": "2027-03-01", "activity": "running", "minutes": 40, "watch_activity": "w-77"}),
    ));
    a.put_watch_file(&s, b"GPS-TRACE-HOME").unwrap();
    a.put_watch_file("w-77", b"GPS-TRACE-WATCH").unwrap();
    run(
        &mut a,
        &c,
        "backup.run",
        json!({"folder": cloud.path().to_str().unwrap()}),
    );
    run(&mut a, &c, "item.erase", json!({"kind": "done", "id": s}));
    for t in ["GPS-TRACE-HOME", "GPS-TRACE-WATCH"] {
        let left = files_contain(&[d.path(), cloud.path()], t);
        assert!(left.is_empty(), "{t} still in {left:?}");
    }
}

/// Exchange until nothing moves (both devices active, no deletion of everything).
fn settle(a: &mut Store, b: &mut Store, day: &str) {
    for _ in 0..8 {
        let p = sync::packet_for(a, None).unwrap();
        let o = sync::receive(b, &ctx(day, &b.local.device.clone()), &p).unwrap();
        assert!(matches!(o, Outcome::Ok | Outcome::Resend), "{o:?}");
        let p = sync::packet_for(b, None).unwrap();
        let o = sync::receive(a, &ctx(day, &a.local.device.clone()), &p).unwrap();
        assert!(matches!(o, Outcome::Ok | Outcome::Resend), "{o:?}");
    }
}

#[test]
fn erasing_wins_over_a_change_made_elsewhere() {
    let ca = ctx("2027-03-01", "dev-a");
    let mut a = mem_store(36, "2027-03-01", "dev-a");
    let copy = sync::invite(&mut a, &ca, "dev-b", "b").unwrap();
    let mut b = Store::join(
        None,
        &copy,
        &ctx("2027-03-01", "dev-b"),
        "b",
        IdGen::seeded(37),
    )
    .unwrap();
    let g = goal_in(&mut a, &ca, "SECRET-Trail");
    run(
        &mut a,
        &ca,
        "availability.set",
        json!({"days": [2], "max_sessions": 3}),
    );
    settle(&mut a, &mut b, "2027-03-01");
    let av = corpus_core::actions::facts_api::open_facts(&a.doc, "availability")[0]
        .0
        .clone();
    // Both offline: B changes only the date (twice) and the availability; A erases both.
    let cb = ctx("2027-03-02", "dev-b");
    let g2 = id(&run(
        &mut b,
        &cb,
        "goal.change",
        json!({"id": g, "deadline": "2027-06-19"}),
    ));
    run(
        &mut b,
        &cb,
        "goal.change",
        json!({"id": g2, "deadline": "2027-06-26"}),
    );
    run(
        &mut b,
        &cb,
        "availability.set",
        json!({"days": [4], "max_sessions": 9}),
    );
    let ca = ctx("2027-03-02", "dev-a");
    run(&mut a, &ca, "item.erase", json!({"kind": "facts", "id": g}));
    run(
        &mut a,
        &ca,
        "item.erase",
        json!({"kind": "facts", "id": av}),
    );
    settle(&mut a, &mut b, "2027-03-03");
    assert_eq!(a.doc.state_json(), b.doc.state_json());
    for s in [&a, &b] {
        let snapshot = s.doc.loro.export(loro::ExportMode::Snapshot).unwrap();
        assert!(
            !contains(&snapshot, "SECRET-Trail"),
            "the erased title survived"
        );
        assert!(corpus_core::actions::facts_api::open_facts(&s.doc, "availability").is_empty());
        assert!(corpus_core::actions::facts_api::open_facts(&s.doc, "goal").is_empty());
    }
}

#[test]
fn an_exchange_file_says_when_it_may_hold_erased_text() {
    let ca = ctx("2027-03-01", "dev-a");
    let mut a = mem_store(38, "2027-03-01", "dev-a");
    let copy = sync::invite(&mut a, &ca, "dev-b", "b").unwrap();
    let mut b = Store::join(
        None,
        &copy,
        &ctx("2027-03-01", "dev-b"),
        "b",
        IdGen::seeded(39),
    )
    .unwrap();
    let g = goal_in(&mut a, &ca, "SECRET-goal");
    assert!(!sync::holds_erased_text(&a));
    run(&mut a, &ca, "item.erase", json!({"kind": "facts", "id": g}));
    // B has not confirmed yet: the history still holds the text, and the app says so.
    assert!(sync::holds_erased_text(&a));
    let first = sync::packet_for(&a, None).unwrap();
    assert!(contains(&first.data, "SECRET-goal"));
    settle(&mut a, &mut b, "2027-03-02");
    // Once every device has confirmed, nothing is said and nothing is carried.
    for s in [&a, &b] {
        assert!(!sync::holds_erased_text(s));
        assert!(!contains(
            &sync::packet_for(s, None).unwrap().data,
            "SECRET-goal"
        ));
    }
}

#[test]
fn a_removed_device_is_told_and_starts_again_keeping_its_erasures() {
    let ca = ctx("2027-03-01", "dev-a");
    let mut a = mem_store(43, "2027-03-01", "dev-a");
    let copy = sync::invite(&mut a, &ca, "dev-b", "b").unwrap();
    let cb = ctx("2027-03-01", "dev-b");
    let mut b = Store::join(None, &copy, &cb, "b", IdGen::seeded(44)).unwrap();
    let g = goal_in(&mut a, &ca, "SECRET-goal");
    settle(&mut a, &mut b, "2027-03-01");
    // A removes B, then erases something alone: its history is trimmed at once.
    run(&mut a, &ca, "device.remove", json!({"device": "dev-b"}));
    let n = run(&mut a, &ca, "note.add", json!({"text": "after"}));
    run(
        &mut a,
        &ca,
        "item.erase",
        json!({"kind": "facts", "id": id(&n)}),
    );
    // Meanwhile B erases the goal for good.
    run(&mut b, &cb, "item.erase", json!({"kind": "facts", "id": g}));
    let pa = sync::packet_for(&a, None).unwrap();
    assert_eq!(sync::receive(&mut b, &cb, &pa).unwrap(), Outcome::Removed);
    let pb = sync::packet_for(&b, None).unwrap();
    assert_eq!(
        sync::receive(&mut a, &ca, &pb).unwrap(),
        Outcome::SenderMustRejoin
    );
    // B starts again from A's copy; what the person erased on B stays erased.
    let copy = sync::invite(&mut a, &ca, "dev-b", "b").unwrap();
    sync::rejoin(&mut b, &cb, &copy).unwrap();
    settle(&mut a, &mut b, "2027-03-02");
    assert_eq!(a.doc.state_json(), b.doc.state_json());
    for s in [&a, &b] {
        assert!(!s.doc.exists(Kind::Fact, &g));
        assert!(!contains(
            &s.doc.loro.export(loro::ExportMode::Snapshot).unwrap(),
            "SECRET-goal"
        ));
    }
}

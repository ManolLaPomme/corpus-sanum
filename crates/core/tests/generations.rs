//! Generations ("delete everything") and what a device accepts from another:
//! nothing is deleted before the new copy is built, checked and saved.

mod common;
use common::*;
use corpus_core::ids::IdGen;
use corpus_core::sync::{self, Outcome};
use corpus_core::{Kind, Store};
use serde_json::json;
use std::path::Path;

fn pair_on_disk(a_dir: &Path, b_dir: &Path, seed: u64) -> (Store, Store) {
    let ca = ctx("2027-03-01", "dev-a");
    let mut a = Store::create(Some(a_dir), &ca, "a", IdGen::seeded(seed)).unwrap();
    let copy = sync::invite(&mut a, &ca, "dev-b", "b").unwrap();
    let b = Store::join(
        Some(b_dir),
        &copy,
        &ctx("2027-03-01", "dev-b"),
        "b",
        IdGen::seeded(seed + 1),
    )
    .unwrap();
    (a, b)
}

/// Exchange until nothing moves; a delete-everything is accepted by the person.
fn exchange(a: &mut Store, b: &mut Store, day: &str) {
    for _ in 0..6 {
        let p = sync::packet_for(a, None).unwrap();
        let c = ctx(day, &b.local.device.clone());
        if sync::receive(b, &c, &p).unwrap() == Outcome::ConfirmWipe {
            sync::accept_wipe(b, &c, &p).unwrap();
        }
        let p = sync::packet_for(b, None).unwrap();
        let c = ctx(day, &a.local.device.clone());
        if sync::receive(a, &c, &p).unwrap() == Outcome::ConfirmWipe {
            sync::accept_wipe(a, &c, &p).unwrap();
        }
    }
}

fn goals(s: &Store) -> Vec<String> {
    let mut v = vec![];
    s.doc.each(Kind::Fact, |_, f| {
        if f["rubric"] == "goal" {
            v.push(
                f["content"]["title"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            );
        }
    });
    v.sort();
    v
}

#[test]
fn import_after_delete_everything_keeps_the_generation() {
    let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut a, mut b) = pair_on_disk(da.path(), db.path(), 60);
    let ca = ctx("2027-03-01", "dev-a");
    run(
        &mut a,
        &ca,
        "goal.add",
        json!({"title": "Half marathon", "deadline": "2027-04-18"}),
    );
    exchange(&mut a, &mut b, "2027-03-01");
    let saved = corpus_core::export::export(&a.doc, &ca);
    // A deletes everything, B follows, then A imports its export again.
    let ca2 = ctx("2027-03-02", "dev-a");
    run(&mut a, &ca2, "data.wipe_all", json!({}));
    exchange(&mut a, &mut b, "2027-03-02");
    assert_eq!(b.doc.generation(), 2);
    run(&mut a, &ca2, "data.import", json!({"export": saved}));
    assert_eq!(
        a.doc.generation(),
        2,
        "the import took the file's generation"
    );
    // B now sends its changes: A keeps the imported goal and still opens.
    exchange(&mut a, &mut b, "2027-03-03");
    drop(a);
    let a = Store::open(da.path()).expect("A opens");
    assert_eq!(goals(&a), vec!["Half marathon".to_string()]);
    assert_eq!(a.doc.data_json(), b.doc.data_json());
}

#[test]
fn a_tampered_exchange_file_deletes_nothing() {
    let (da, db, backups) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let (a, mut b) = pair_on_disk(da.path(), db.path(), 61);
    let cb = ctx("2027-03-01", "dev-b");
    run(
        &mut b,
        &cb,
        "goal.add",
        json!({"title": "Lyon marathon", "deadline": "2027-10-03"}),
    );
    run(
        &mut b,
        &cb,
        "backup.run",
        json!({"folder": backups.path().to_str().unwrap()}),
    );
    let before = all_files(backups.path()).len();
    let mut p = sync::packet_for(&a, None).unwrap();
    p.generation = 99;
    let out = sync::receive(&mut b, &ctx("2027-03-02", "dev-b"), &p);
    assert!(
        !matches!(out, Ok(Outcome::Ok)),
        "a packet whose data does not carry the announced generation is accepted: {out:?}"
    );
    // Even if the person says yes, nothing is deleted on the faith of such a file.
    let _ = sync::accept_wipe(&mut b, &ctx("2027-03-02", "dev-b"), &p);
    assert_eq!(all_files(backups.path()).len(), before);
    drop(b);
    let b = Store::open(db.path()).unwrap();
    assert_eq!(b.doc.generation(), 1);
    assert_eq!(goals(&b), vec!["Lyon marathon".to_string()]);
}

#[test]
fn delete_everything_received_waits_for_the_person() {
    let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut a, mut b) = pair_on_disk(da.path(), db.path(), 62);
    let cb = ctx("2027-03-01", "dev-b");
    run(&mut b, &cb, "note.add", json!({"text": "kept-until-yes"}));
    let ca = ctx("2027-03-02", "dev-a");
    run(&mut a, &ca, "data.wipe_all", json!({}));
    let p = sync::packet_for(&a, None).unwrap();
    let cb = ctx("2027-03-02", "dev-b");
    assert_eq!(
        sync::receive(&mut b, &cb, &p).unwrap(),
        Outcome::ConfirmWipe
    );
    assert!(
        all_files(db.path())
            .iter()
            .any(|(_, bytes)| contains(bytes, "kept-until-yes")),
        "nothing is deleted before the person says yes"
    );
    assert_eq!(b.doc.generation(), 1);
    // Only the person can say yes.
    let mut app = cb.clone();
    app.author = corpus_core::Author::Connector;
    assert!(sync::accept_wipe(&mut b, &app, &p).is_err());
    assert_eq!(sync::accept_wipe(&mut b, &cb, &p).unwrap(), Outcome::Wiped);
    assert_eq!(b.doc.generation(), 2);
    assert!(
        all_files(db.path())
            .iter()
            .all(|(_, bytes)| !contains(bytes, "kept-until-yes"))
    );
}

#[test]
fn newer_format_received_is_refused_and_nothing_is_written() {
    let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (a, mut b) = pair_on_disk(da.path(), db.path(), 63);
    let cb = ctx("2027-03-01", "dev-b");
    run(
        &mut b,
        &cb,
        "goal.add",
        json!({"title": "B goal", "deadline": "2027-06-12"}),
    );
    // A, updated, moves to the next format.
    let ca = ctx("2027-03-01", "dev-a");
    a.doc
        .loro
        .get_map(corpus_core::doc::META)
        .insert("format", corpus_core::FORMAT_VERSION + 1)
        .unwrap();
    a.doc.commit(&ca, "format.upgrade");
    let p = sync::packet_for(&a, None).unwrap();
    let out = sync::receive(&mut b, &cb, &p);
    assert!(out.is_err(), "newer format accepted: {out:?}");
    drop(b);
    let b = Store::open(db.path()).expect("B still opens its own data");
    assert_eq!(goals(&b), vec!["B goal".to_string()]);
}

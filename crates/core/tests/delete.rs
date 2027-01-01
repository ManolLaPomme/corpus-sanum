//! Criteria: erased text is in no file (read byte by byte); a device that was
//! off during "delete everything" brings nothing back.

mod common;
use common::*;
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
    // A answers: B deletes its files and takes the new generation.
    let pa = sync::packet_for(&a, None).unwrap();
    assert_eq!(sync::receive(&mut b, &cb, &pa).unwrap(), Outcome::Ok);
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
fn erase_cleans_previous_version_backups_and_format_copies() {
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
    // A copy taken before a format change also holds the text.
    std::fs::write(
        d.path().join("person.format-0.loro"),
        s.doc.loro.export(loro::ExportMode::Snapshot).unwrap(),
    )
    .unwrap();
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
    let early = run(
        &mut s,
        &ctx("2027-02-05", "dev-a"),
        "data.erase_due",
        json!({}),
    );
    assert_eq!(early["erased"].as_array().unwrap().len(), 0);
    let due = run(
        &mut s,
        &ctx("2027-02-09", "dev-a"),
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

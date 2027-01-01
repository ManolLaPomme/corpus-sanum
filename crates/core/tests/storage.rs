//! Newer formats, damaged files, settings layers, backup rotation.

mod common;
use chrono::{Duration, NaiveDate};
use common::*;
use corpus_core::Store;
use corpus_core::backup::retain;
use corpus_core::ids::IdGen;
use corpus_core::settings::{Layer, SettingsCatalog};
use rand::{RngExt, SeedableRng};
use serde_json::json;
use std::collections::BTreeSet;

#[test]
fn a_file_of_a_newer_format_is_refused_not_changed() {
    let d = tempfile::tempdir().unwrap();
    let c = ctx("2027-01-04", "dev-a");
    let mut s = Store::create(Some(d.path()), &c, "a", IdGen::seeded(40)).unwrap();
    run(&mut s, &c, "note.add", json!({"text": "written before"}));
    s.doc
        .loro
        .get_map(corpus_core::doc::META)
        .insert("format", corpus_core::FORMAT_VERSION + 1)
        .unwrap();
    s.doc.commit(&c, "test.new-format");
    s.save().unwrap();
    let before = std::fs::read(d.path().join("person.loro")).unwrap();
    assert!(Store::open(d.path()).is_err());
    assert_eq!(std::fs::read(d.path().join("person.loro")).unwrap(), before);
}

#[test]
fn settings_have_three_layers() {
    let catalog = include_str!("../../../settings/catalog.toml");
    let tuned = "[values]\n\"backup.daily_copies\" = 10\n\"backup.monthly_copies\" = 6\n";
    let c = SettingsCatalog::parse(catalog, tuned).unwrap();
    let mut person = std::collections::BTreeMap::new();
    person.insert("backup.monthly_copies".to_string(), json!(24));
    let r = c.resolve(&person);
    assert_eq!(r.values["backup.daily_copies"], (json!(10), Layer::Tuned));
    assert_eq!(
        r.values["backup.monthly_copies"],
        (json!(24), Layer::Person)
    );
    assert_eq!(r.values["load.window_days"].1, Layer::Shipped);
    // A tuned value outside the possible range is refused when loading.
    assert!(
        SettingsCatalog::parse(catalog, "[values]\n\"backup.daily_copies\" = 100000\n").is_err()
    );
    // Every setting has a unit, ranges that hold its value, and a source when it claims one.
    for s in &c.items {
        if let (Some((lo, hi)), Some((alo, ahi))) = (s.possible, s.advised) {
            assert!(lo <= alo && alo <= ahi && ahi <= hi, "{}", s.key);
        }
        if s.status == corpus_core::settings::Status::Source {
            assert!(s.source.is_some(), "{} says it has a source", s.key);
        }
    }
    assert!(c.items.len() > 300);
    // The version changes with any value.
    assert_ne!(c.resolve(&Default::default()).version(), r.version());
}

#[test]
fn backup_rotation_keeps_the_right_copies() {
    let mut rng = rand_chacha::ChaCha8Rng::seed_from_u64(7);
    for _ in 0..500 {
        let base = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let dates: Vec<NaiveDate> = (0..rng.random_range(0..120))
            .map(|_| base + Duration::days(rng.random_range(0..800)))
            .collect();
        let (daily, monthly) = (rng.random_range(0..10), rng.random_range(0..15));
        let keep = retain(&dates, daily, monthly);
        let distinct: BTreeSet<NaiveDate> = dates.iter().copied().collect();
        assert!(keep.is_subset(&distinct));
        // The `daily` most recent days are kept.
        for d in distinct.iter().rev().take(daily) {
            assert!(keep.contains(d));
        }
        // For each of the `monthly` most recent months, its latest copy is kept.
        let mut months: Vec<(i32, u32)> = distinct
            .iter()
            .map(|d| (chrono::Datelike::year(d), chrono::Datelike::month(d)))
            .collect();
        months.dedup();
        months.reverse();
        let recent_months: Vec<(i32, u32)> = months.iter().take(monthly).copied().collect();
        for m in &recent_months {
            let last = distinct
                .iter()
                .rev()
                .find(|d| (chrono::Datelike::year(*d), chrono::Datelike::month(*d)) == *m)
                .unwrap();
            assert!(keep.contains(last));
        }
        // Nothing else.
        assert!(keep.len() <= daily + monthly);
    }
}

#[test]
fn four_hundred_days_of_backups() {
    let (d, backups) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let start = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
    let c0 = corpus_core::Ctx::new(
        start.and_hms_opt(8, 0, 0).unwrap(),
        corpus_core::Author::App,
        "dev-a",
    );
    let mut s = Store::create(Some(d.path()), &c0, "a", IdGen::seeded(41)).unwrap();
    s.put_watch_file("watch-1", b"recording").unwrap();
    for i in 0..400 {
        let c = corpus_core::Ctx::new(
            (start + Duration::days(i)).and_hms_opt(8, 0, 0).unwrap(),
            corpus_core::Author::App,
            "dev-a",
        );
        run(
            &mut s,
            &c,
            "backup.run",
            json!({"folder": backups.path().to_str().unwrap()}),
        );
    }
    let copies = corpus_core::backup::list(backups.path(), &s.doc.person());
    // 7 daily copies and the last copy of 12 months (the current month counts in both).
    assert!(
        copies.len() <= 7 + 12 && copies.len() >= 12,
        "{} copies",
        copies.len()
    );
    let last = start + Duration::days(399);
    assert_eq!(copies.last().unwrap().0, last);
    assert!(
        backups
            .path()
            .join(s.doc.person())
            .join("watch/watch-1.fit")
            .exists()
    );
}

#[test]
fn a_damaged_file_is_set_aside_and_the_person_told() {
    let d = tempfile::tempdir().unwrap();
    let c = ctx("2027-01-04", "dev-a");
    let mut s = Store::create(Some(d.path()), &c, "a", IdGen::seeded(42)).unwrap();
    run(&mut s, &c, "note.add", json!({"text": "note-one"}));
    run(&mut s, &c, "note.add", json!({"text": "note-two"}));
    drop(s);
    // A few damaged bytes in the current file.
    let path = d.path().join("person.loro");
    let mut bytes = std::fs::read(&path).unwrap();
    let at = bytes.len() / 2;
    bytes[at..at + 4].copy_from_slice(b"XXXX");
    std::fs::write(&path, &bytes).unwrap();
    let mut s = Store::open(d.path()).unwrap();
    assert!(
        !s.notices.is_empty(),
        "the previous version was opened silently"
    );
    let aside: Vec<_> = all_files(d.path())
        .into_iter()
        .filter(|(p, b)| p.to_string_lossy().contains(".damaged-") && *b == bytes)
        .collect();
    assert_eq!(aside.len(), 1, "the damaged file is kept aside, as it was");
    // The next write never puts the damaged file in place of the version before.
    run(&mut s, &c, "note.add", json!({"text": "note-three"}));
    let prev = std::fs::read(d.path().join("person.loro.prev")).unwrap();
    assert_ne!(prev, bytes);
    assert!(corpus_core::PersonDoc::from_bytes(&prev, 3).is_ok());
    let s = Store::open(d.path()).unwrap();
    assert!(s.notices.is_empty());
}

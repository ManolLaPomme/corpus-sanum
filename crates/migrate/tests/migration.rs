//! Criteria: migrating the fictitious database counts right on both sides,
//! and every record is what it must be, value by value and field by field;
//! what has no place or is refused is kept apart, with its reason.

use corpus_core::{Kind, Store};
use corpus_migrate::fake::Expected;
use corpus_migrate::migrate::{Options, Report};
use corpus_migrate::{dump, fake, migrate, tz};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

fn options(seed: u64, zone: tz::Zone) -> Options {
    Options {
        now: chrono::NaiveDate::from_ymd_opt(2027, 1, 4)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap(),
        device: "phone-1".into(),
        seed: Some(seed),
        zone,
    }
}

fn migrate_fake(people: usize, seed: u64) -> (Report, Expected, tempfile::TempDir) {
    let (sql, exp) = fake::generate(people, seed);
    let tables = dump::parse(&sql).unwrap();
    let out = tempfile::tempdir().unwrap();
    let report =
        migrate::migrate(&tables, out.path(), &options(seed, tz::Zone::default())).unwrap();
    (report, exp, out)
}

fn kind_of(table: &str) -> Kind {
    match table {
        "seances" => Kind::Planned,
        "realises" => Kind::Done,
        "demandes" => Kind::Checkin,
        "conditions" => Kind::Condition,
        "revisions" => Kind::Revision,
        "periodes" => Kind::Cycle,
        "fil" => Kind::Message,
        _ => Kind::Fact,
    }
}

/// `@{table:old id}` -> the new id the migration gave that row.
fn resolve(v: &Value, ids: &BTreeMap<String, String>) -> Value {
    let mut text = v.to_string();
    for (old, new) in ids {
        text = text.replace(&format!("@{{{old}}}"), new);
    }
    assert!(!text.contains("@{"), "unresolved reference in {text}");
    serde_json::from_str(&text).unwrap()
}

/// A stored record as the expectation writes it: no person id, reasons as message ids.
fn comparable(mut r: Value) -> Value {
    let o = r.as_object_mut().unwrap();
    o.remove("person");
    if let Some(why) = o.get_mut("extra_reasons") {
        for v in why.as_object_mut().unwrap().values_mut() {
            *v = v["id"].clone();
        }
    }
    r
}

/// Every difference between what the records are and what they must be.
fn wrong_fields(p: &migrate::PersonReport, exp: &Expected) -> Vec<String> {
    let s = Store::open(Path::new(&p.folder)).unwrap();
    let mut out = vec![];
    let expected = &exp.records[&p.legacy_id];
    for (key, e) in expected {
        let kind = kind_of(key.split(':').next().unwrap());
        let Some(id) = p.ids.get(key) else {
            out.push(format!("{key}: no record"));
            continue;
        };
        let stored = comparable(s.doc.get(kind, id).unwrap_or_default());
        for d in corpus_core::export::differences(&resolve(e, &p.ids), &stored) {
            out.push(format!(
                "{key}{d}: must be {} but is {}",
                pick(&resolve(e, &p.ids), &d),
                pick(&stored, &d)
            ));
        }
    }
    // Nothing more than expected.
    for k in Kind::ALL {
        let n = expected
            .keys()
            .filter(|key| kind_of(key.split(':').next().unwrap()) == k)
            .count();
        if s.doc.count(k) != n {
            out.push(format!(
                "{}: {} records, {n} expected",
                k.as_str(),
                s.doc.count(k)
            ));
        }
    }
    out
}

fn pick(v: &Value, path: &str) -> Value {
    v.pointer(path).cloned().unwrap_or(Value::Null)
}

#[test]
fn every_record_is_right_value_by_value() {
    let mut fields = 0usize;
    for seed in 0..8 {
        let (report, exp, _out) = migrate_fake(1 + seed as usize % 3, seed);
        let mut expected_extra: BTreeMap<(String, String), usize> = BTreeMap::new();
        for p in &report.people {
            let wrong = wrong_fields(p, &exp);
            assert!(
                wrong.is_empty(),
                "seed {seed}, {}:\n{}",
                p.legacy_id,
                wrong.join("\n")
            );
            for (key, e) in &exp.records[&p.legacy_id] {
                fields += e.to_string().matches("\":").count();
                let table = key.split(':').next().unwrap();
                for (f, why) in e["extra_reasons"].as_object().into_iter().flatten() {
                    *expected_extra
                        .entry((format!("{table}.{f}"), why.as_str().unwrap().into()))
                        .or_default() += 1;
                }
            }
            assert_eq!(
                p.zones_not_recognised,
                exp.zones_not_said
                    .get(&p.legacy_id)
                    .cloned()
                    .unwrap_or_default()
            );
            // Records set aside whole: in the report and in the person's file, with the reason.
            let s = Store::open(Path::new(&p.folder)).unwrap();
            let aside = s.doc.simple_root(corpus_core::doc::SET_ASIDE);
            for (key, why) in &exp.set_aside[&p.legacy_id] {
                let (table, old) = key.split_once(':').unwrap();
                assert!(report.set_aside.iter().any(|a| a.table == table
                    && a.id == old
                    && a.person == p.legacy_id
                    && a.reason.id == *why));
                assert_eq!(aside.len(), exp.set_aside[&p.legacy_id].len());
            }
            assert_eq!(
                s.doc.meta("followup_since"),
                Some(json!(exp.followup_since[&p.legacy_id]))
            );
        }
        // The report lists, per field, what went to `extra` and why.
        let reported: BTreeMap<(String, String), usize> = report
            .extra
            .iter()
            .flat_map(|(f, r)| r.iter().map(|(why, k)| ((f.clone(), why.clone()), k.count)))
            .collect();
        assert_eq!(reported, expected_extra, "seed {seed}");
        // A row that names no known person is kept aside with its reason, never dropped.
        for o in &exp.orphans {
            let (table, old) = o.split_once(':').unwrap();
            assert!(report.set_aside.iter().any(|a| a.table == table
                && a.id == old
                && a.reason.id == "migrate-why-no-person"
                && a.row.is_some()));
        }
    }
    println!("8 fictitious databases migrated: {fields} expected fields compared");
    assert!(fields > 10_000);
}

#[test]
fn the_comparison_sees_a_wrong_value() {
    let (report, mut exp, _out) = migrate_fake(1, 3);
    let p = &report.people[0];
    let key = exp.records[&p.legacy_id]
        .keys()
        .find(|k| k.starts_with("realises:"))
        .unwrap()
        .clone();
    let rec = exp
        .records
        .get_mut(&p.legacy_id)
        .unwrap()
        .get_mut(&key)
        .unwrap();
    rec["minutes"] = json!(rec["minutes"].as_i64().unwrap() + 1);
    let wrong = wrong_fields(p, &exp);
    assert_eq!(wrong.len(), 1, "{wrong:?}");
    assert!(wrong[0].contains("/minutes"));
}

#[test]
fn fictitious_database_counts_right_on_both_sides() {
    for seed in 0..12 {
        let people = 1 + (seed as usize % 4);
        let (report, exp, _out) = migrate_fake(people, seed);
        assert_eq!(report.people.len(), people);
        assert_eq!(
            report.knowledge_missing.get("exercices"),
            Some(&vec!["exercice-ajoute-par-la-veille".to_string()])
        );
        assert!(!report.knowledge_missing.contains_key("grandeurs"));
        // Every table of the dump is either fully taken or has a written reason.
        for (name, t) in &report.tables {
            assert!(
                t.read == t.taken || !t.not_taken_reason.is_empty(),
                "table {name}: {} read, {} taken, no reason",
                t.read,
                t.taken
            );
        }
        for p in &report.people {
            let e = &exp.rows[&p.legacy_id];
            for (table, n) in e {
                assert_eq!(
                    p.read.get(table).copied().unwrap_or_default(),
                    *n,
                    "{table} read"
                );
            }
            for (table, kind) in migrate::TAKEN {
                let read = e.get(*table).copied().unwrap_or_default();
                let aside = exp.set_aside[&p.legacy_id]
                    .keys()
                    .filter(|k| k.starts_with(&format!("{table}:")))
                    .count();
                let taken = p.taken.get(*table).copied().unwrap_or_default();
                assert_eq!(taken + aside, read, "{}: {table}", p.legacy_id);
                // Counted in the reopened file: one record per taken row (+ location, first name).
                let more = if *kind == Kind::Fact {
                    p.taken.get("meteo_reglages").copied().unwrap_or_default()
                        + p.taken.get("users").copied().unwrap_or_default()
                } else {
                    0
                };
                assert_eq!(p.written[kind.as_str()], taken + more, "{}", kind.as_str());
            }
            assert_eq!(
                p.watch_files,
                e.get("fichiers_montre").copied().unwrap_or_default()
            );
            let s = Store::open(Path::new(&p.folder)).unwrap();
            let data = serde_json::to_string(&s.doc.data_json()).unwrap();
            // Every text comes back exactly (tabs, new lines, backslashes, quotes, emoji).
            for t in &exp.texts[&p.legacy_id] {
                let enc = serde_json::to_string(t).unwrap();
                assert!(data.contains(&enc), "{}: text lost: {t:?}", p.legacy_id);
            }
        }
        assert!(report.not_taken.contains_key("users.email"));
    }
}

#[test]
fn zones_are_read_from_the_free_text() {
    for (text, zones, side) in [
        ("Genou, à gauche", vec!["knee"], Some("left")),
        ("Épaule droite", vec!["shoulder"], Some("right")),
        ("les deux chevilles", vec!["ankle"], Some("both")),
        (
            "Arrière de la cuisse gauche",
            vec!["back_thigh"],
            Some("left"),
        ),
        ("tendon d'Achille", vec!["achilles"], None),
        ("cou", vec!["neck"], None),
        ("coude", vec!["elbow"], None),
        ("genoux, bas du dos", vec!["lower_back", "knee"], None),
        ("rien de précis", vec![], None),
    ] {
        assert_eq!(migrate::zones_of(text), (zones, side), "{text}");
    }
}

/// A zone file with one change: +01:00 until the given instant, +02:00 after.
fn zone_file(change: i64) -> Vec<u8> {
    let mut b = b"TZif2".to_vec();
    b.extend([0u8; 15]);
    let counts = |b: &mut Vec<u8>, time: usize| {
        for c in [0u32, 0, 0, 1, 2, 4] {
            b.extend(c.to_be_bytes());
        }
        let _ = time;
    };
    counts(&mut b, 4);
    b.extend((change as i32).to_be_bytes());
    b.push(1);
    for off in [3600i32, 7200] {
        b.extend(off.to_be_bytes());
        b.extend([0u8, 0]);
    }
    b.extend(b"ab\0\0");
    b.extend(b"TZif2");
    b.extend([0u8; 15]);
    counts(&mut b, 8);
    b.extend(change.to_be_bytes());
    b.push(1);
    for off in [3600i32, 7200] {
        b.extend(off.to_be_bytes());
        b.extend([0u8, 0]);
    }
    b.extend(b"ab\0\0");
    b
}

#[test]
fn a_day_drawn_from_an_instant_is_the_day_in_the_person_zone() {
    // 2025-03-30T01:00:00Z: the change of the fictitious zone.
    let change = 1_743_296_400;
    let zone = tz::Zone::parse("Fictitious/Zone", &zone_file(change)).unwrap();
    let local = |v: &str| {
        zone.local(v)
            .unwrap()
            .format("%Y-%m-%dT%H:%M:%S")
            .to_string()
    };
    assert_eq!(local("2025-02-28 23:30:00+00"), "2025-03-01T00:30:00");
    assert_eq!(local("2025-03-01 00:30:00.75+01"), "2025-03-01T00:30:00");
    assert_eq!(local("2025-06-30 22:30:00+00"), "2025-07-01T00:30:00");
    // The migration writes the day and the time of the person's zone.
    let sql = "COPY public.users (id, display_name, created_at) FROM stdin;\n\
        p\tP\t2025-02-28 23:30:00+00\n\\.\n\
        COPY public.faits (id, user_id, rubrique, nature, contenu, texte, appui, auteur, created_at, remplace, clos_le, clos_raison) FROM stdin;\n\
        1\tp\tnote\tdeclare\t{}\tsame instant\t\\N\tpersonne\t2025-02-28 23:30:00.75+00\t\\N\t\\N\t\\N\n\\.\n";
    let tables = dump::parse(sql).unwrap();
    let out = tempfile::tempdir().unwrap();
    let report = migrate::migrate(&tables, out.path(), &options(1, zone)).unwrap();
    let s = Store::open(Path::new(&report.people[0].folder)).unwrap();
    let mut seen = 0;
    s.doc.each(Kind::Fact, |_, f| {
        assert_eq!(f["since"], "2025-03-01", "{f}");
        assert_eq!(f["created_at"], "2025-03-01T00:30:00");
        seen += 1;
    });
    assert_eq!(seen, 2, "the note and the first name");
}

#[test]
fn dump_reader_handles_escapes() {
    let sql = "COPY public.t (a, b, c) FROM stdin;\nx\\ty\\nz\t\\N\tC:\\\\dir\\101\n\\.\n";
    let t = dump::parse(sql).unwrap();
    let r: Vec<_> = t["t"].rows().collect();
    assert_eq!(r[0].get("a"), Some("x\ty\nz"));
    assert_eq!(r[0].get("b"), None);
    assert_eq!(r[0].get("c"), Some("C:\\dirA"));
    assert_eq!(
        dump::array("{a,\"b c\",\"d\\\"e\",NULL}"),
        vec!["a", "b c", "d\"e"]
    );
    assert_eq!(dump::bytea("\\x00ff10"), vec![0, 255, 16]);
}

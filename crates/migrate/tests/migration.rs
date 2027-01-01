//! Criterion: migrating the fictitious database counts right on both sides,
//! and lists what it does not take.

use corpus_core::{Kind, Store};
use corpus_migrate::{dump, fake, migrate};
use std::path::Path;

fn run(people: usize, seed: u64) {
    let (sql, exp) = fake::generate(people, seed);
    let tables = dump::parse(&sql).unwrap();
    let out = tempfile::tempdir().unwrap();
    let now = chrono::NaiveDate::from_ymd_opt(2027, 1, 4)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap();
    let report = migrate::migrate(&tables, out.path(), now, "phone-1", Some(seed)).unwrap();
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
        // Source side: rows read = rows generated.
        for (table, n) in e {
            assert_eq!(
                p.read.get(table).copied().unwrap_or_default(),
                *n,
                "{}: {table} read",
                p.legacy_id
            );
        }
        // Taken = read for every table turned into records.
        for (table, kind) in migrate::TAKEN {
            let n = e.get(*table).copied().unwrap_or_default();
            assert_eq!(
                p.taken.get(*table).copied().unwrap_or_default(),
                n,
                "{}: {table} taken",
                p.legacy_id
            );
            // Target side, counted in the reopened file: one record per row (+ the location fact).
            let extra = if *kind == Kind::Fact {
                e.get("meteo_reglages").copied().unwrap_or_default()
            } else {
                0
            };
            assert_eq!(
                p.written[kind.as_str()],
                n + extra,
                "{}: {} written",
                p.legacy_id,
                kind.as_str()
            );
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
        assert!(!exp.texts[&p.legacy_id].is_empty());
        // History links and zone answers point to records that exist.
        s.doc.each(Kind::Fact, |_, f| {
            if let Some(r) = f["replaces"].as_str() {
                assert!(s.doc.exists(Kind::Fact, r));
            }
        });
        s.doc.each(Kind::Checkin, |_, c| {
            for (k, _) in c["answers"].as_object().into_iter().flatten() {
                if let Some(id) = k.strip_prefix("zone-") {
                    assert!(
                        s.doc.exists(Kind::Fact, id),
                        "zone answer points nowhere: {k}"
                    );
                }
            }
        });
        assert!(s.doc.meta("followup_since").is_some());
        // The first name went to the identity fact.
        let mut first_name = false;
        s.doc.each(Kind::Fact, |_, f| {
            first_name |= f["content"]["first_name"].is_string()
        });
        assert!(first_name);
    }
}

#[test]
fn fictitious_database_counts_right_on_both_sides() {
    for seed in 0..12 {
        run(1 + (seed as usize % 4), seed);
    }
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

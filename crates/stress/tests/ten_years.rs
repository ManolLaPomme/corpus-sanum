//! Criterion: ten years of data open and a note is saved; times and memory are measured.
//! Run with `cargo test --release -p corpus-stress --test ten_years -- --nocapture`.

use chrono::{Duration, NaiveDate};
use corpus_core::actions::{Request, Response};
use corpus_core::ids::IdGen;
use corpus_core::{Author, Ctx, Kind, Store};
use rand::{RngExt, SeedableRng};
use serde_json::{Value, json};
use std::process::Command;

fn run(s: &mut Store, c: &Ctx, action: &str, args: Value) -> Value {
    let mut r = s.execute(c, &Request::new(action, args.clone())).unwrap();
    if let Response::NeedsConfirmation { .. } = r {
        let k = r.warning_keys();
        r = s
            .execute(c, &Request::new(action, args).confirmed(&k))
            .unwrap();
    }
    match r {
        Response::Done { result, .. } => result,
        other => panic!("{action}: {other:?}"),
    }
}

#[test]
fn ten_years_open_and_note() {
    let mut rng = rand_chacha::ChaCha8Rng::seed_from_u64(10);
    let start = NaiveDate::from_ymd_opt(2017, 1, 2).unwrap();
    let ctx = |d: NaiveDate, a: Author| Ctx::new(d.and_hms_opt(7, 0, 0).unwrap(), a, "writer");
    let mut s = Store::create(
        None,
        &ctx(start, Author::Person),
        "writer",
        IdGen::seeded(10),
    )
    .unwrap();
    let acts = ["running", "cycling", "swimming", "strength", "walking"];
    let mut goal = run(
        &mut s,
        &ctx(start, Author::Person),
        "goal.add",
        json!({"title": "Premier objectif", "deadline": "2017-06-01"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    for d in 0..3652 {
        let day = start + Duration::days(d);
        if rng.random_range(0..100) < 85 {
            let p = run(
                &mut s,
                &ctx(day, Author::App),
                "planned.add",
                json!({"day": day.to_string(), "activity": acts[rng.random_range(0..5)], "title": {"msg": {"id": "session-title-easy"}}, "minutes": rng.random_range(20..120), "difficulty": rng.random_range(2..8)}),
            );
            if rng.random_range(0..100) < 90 {
                run(
                    &mut s,
                    &ctx(day, Author::Person),
                    "done.record",
                    json!({"planned": p["id"], "day": day.to_string(), "minutes": rng.random_range(15..130), "difficulty": rng.random_range(0..11), "pleasure": rng.random_range(0..11), "remark": format!("Séance du jour {d}, sensations correctes")}),
                );
            }
        }
        if d % 7 == 0 {
            run(
                &mut s,
                &ctx(day, Author::Person),
                "checkin.record",
                json!({"date": day.to_string(), "form": rng.random_range(1..6), "sleep": rng.random_range(1..6), "mood": rng.random_range(1..6)}),
            );
        }
        if d % 90 == 0 {
            goal = run(
                &mut s,
                &ctx(day, Author::Person),
                "goal.change",
                json!({"id": goal, "deadline": (day + Duration::days(120)).to_string()}),
            )["id"]
                .as_str()
                .unwrap()
                .to_string();
            run(
                &mut s,
                &ctx(day, Author::Person),
                "note.add",
                json!({"text": format!("Note du jour {d}")}),
            );
        }
    }
    let counts: Vec<(String, usize)> = Kind::ALL
        .iter()
        .map(|k| (k.as_str().to_string(), s.doc.count(*k)))
        .collect();
    let dir = tempfile::tempdir().unwrap();
    s.dir = Some(dir.path().to_path_buf());
    s.save_local().unwrap();
    s.save().unwrap();
    let size = std::fs::metadata(dir.path().join("person.loro"))
        .unwrap()
        .len();
    let out = Command::new(env!("CARGO_BIN_EXE_ten-years-measure"))
        .arg(dir.path())
        .arg("7")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let m: Value = serde_json::from_slice(&out.stdout).unwrap();
    println!("ten years: {counts:?}, file {} KiB", size / 1024);
    println!("measures: {m}");
    let targets = corpus_core::settings::SettingsCatalog::shipped().resolve(&Default::default());
    println!(
        "targets (settings): open {} s, note {} s",
        targets.f64("perf.open_seconds_target"),
        targets.f64("perf.note_seconds_target")
    );
    assert!(s.doc.count(Kind::Done) > 2500);
    assert!(m["open_seconds_median"].as_f64().unwrap() > 0.0);
}

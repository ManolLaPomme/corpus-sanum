//! Criterion: two simulated devices, with cuts and disorder, end identical,
//! over at least 1 000 random scenarios; erased text is in no file at the end.

mod common;
use chrono::Duration;
use common::*;
use corpus_core::actions::{Request, Response};
use corpus_core::ids::IdGen;
use corpus_core::sync::{self, Outcome, Packet};
use corpus_core::{Author, Ctx, Kind, Store};
use loro::ExportMode;
use rand::{RngExt, SeedableRng};
use std::sync::atomic::{AtomicUsize, Ordering};

static WITH_ERASED: AtomicUsize = AtomicUsize::new(0);
static WITH_CONFLICT: AtomicUsize = AtomicUsize::new(0);
static WITH_RESTART: AtomicUsize = AtomicUsize::new(0);
static WITH_FILES: AtomicUsize = AtomicUsize::new(0);
use rand_chacha::ChaCha8Rng;
use serde_json::{Value, json};

struct Dev {
    store: Store,
    name: String,
    known_peer: Option<Vec<u8>>,
    clock: chrono::NaiveDateTime,
    dir: Option<tempfile::TempDir>,
}

impl Dev {
    fn ctx(&self) -> Ctx {
        Ctx::new(self.clock, Author::Person, &self.name)
    }
    fn packet(&self) -> Packet {
        sync::packet_for(&self.store, self.known_peer.as_deref()).unwrap()
    }
    fn receive(&mut self, p: &Packet) {
        let c = self.ctx();
        let out = sync::receive(&mut self.store, &c, p).unwrap();
        assert!(
            matches!(out, Outcome::Ok | Outcome::Resend),
            "unexpected outcome {out:?}"
        );
        self.known_peer = Some(p.version.clone());
    }
    /// Stop and start again: in-memory knowledge is lost, the file stays.
    fn restart(&mut self, seed: u64) {
        self.known_peer = None;
        match &self.dir {
            Some(d) => self.store = Store::open_with(d.path(), IdGen::seeded(seed)).unwrap(),
            None => {
                let bytes = self.store.doc.loro.export(ExportMode::Snapshot).unwrap();
                let local = self.store.local.clone();
                let doc =
                    corpus_core::PersonDoc::from_bytes(&bytes, IdGen::seeded(seed).peer()).unwrap();
                self.store = Store {
                    dir: None,
                    doc,
                    local,
                    ids: IdGen::seeded(seed),
                    checks: Box::new(corpus_core::checks::NoEngine),
                    reset_person: None,
                };
            }
        }
    }
}

fn live_ids(s: &Store, k: Kind) -> Vec<String> {
    let mut v: Vec<String> = s
        .doc
        .ids(k)
        .into_iter()
        .filter(|i| s.doc.live(k, i))
        .collect();
    v.sort();
    v
}

fn open_facts(s: &Store, rubric: &str) -> Vec<String> {
    corpus_core::actions::facts_api::open_facts(&s.doc, rubric)
        .into_iter()
        .map(|x| x.0)
        .collect()
}

fn pick<'a>(rng: &mut ChaCha8Rng, v: &'a [String]) -> Option<&'a String> {
    if v.is_empty() {
        None
    } else {
        Some(&v[rng.random_range(0..v.len())])
    }
}

/// One random action by a device. Texts carry a unique marker so erased ones can be searched.
fn random_action(
    rng: &mut ChaCha8Rng,
    d: &mut Dev,
    marker: &mut u64,
    erased_markers: &mut Vec<String>,
    texts: &mut Vec<(Kind, String, String)>,
) {
    let c = d.ctx();
    let today = c.today();
    let day = |rng: &mut ChaCha8Rng| (today + Duration::days(rng.random_range(0..20))).to_string();
    let time = |rng: &mut ChaCha8Rng| {
        format!(
            "{:02}:{:02}",
            rng.random_range(6..21),
            [0, 30][rng.random_range(0..2)]
        )
    };
    *marker += 1;
    let m = format!("mk{marker:06}x");
    let s = &mut d.store;
    let (action, args): (&str, Value) = match rng.random_range(0..17) {
        0 => (
            "goal.add",
            json!({"title": m, "deadline": day(rng), "activity": "running"}),
        ),
        1 => match pick(rng, &open_facts(s, "goal")) {
            Some(g) => (
                "goal.change",
                json!({"id": g, "deadline": day(rng), "title": m}),
            ),
            None => return,
        },
        2 => (
            "planned.add",
            json!({"day": day(rng), "time": time(rng), "activity": "cycling", "title": m, "minutes": rng.random_range(20..120)}),
        ),
        3 | 4 => match pick(rng, &live_ids(s, Kind::Planned)) {
            Some(p) => (
                "planned.change",
                json!({"id": p, "day": day(rng), "time": time(rng)}),
            ),
            None => return,
        },
        5 => (
            "done.record",
            json!({"day": today.to_string(), "activity": "running", "minutes": rng.random_range(10..90), "remark": m, "pleasure": rng.random_range(0..11)}),
        ),
        6 => ("note.add", json!({"text": m})),
        7 => match pick(rng, &open_facts(s, "note")) {
            Some(n) => ("note.change", json!({"id": n, "text": m})),
            None => return,
        },
        8 => {
            let k = [Kind::Fact, Kind::Planned, Kind::Done][rng.random_range(0..3)];
            match pick(rng, &live_ids(s, k)) {
                Some(i) => ("item.delete", json!({"kind": k.as_str(), "id": i})),
                None => return,
            }
        }
        9 => {
            let k = [Kind::Fact, Kind::Planned, Kind::Done][rng.random_range(0..3)];
            let deleted: Vec<String> = s
                .doc
                .ids(k)
                .into_iter()
                .filter(|i| !s.doc.live(k, i))
                .collect();
            match pick(rng, &deleted) {
                Some(i) => ("item.restore", json!({"kind": k.as_str(), "id": i})),
                None => return,
            }
        }
        10 | 11 => {
            let k = [Kind::Fact, Kind::Planned, Kind::Done][rng.random_range(0..3)];
            let mut all = s.doc.ids(k);
            all.sort();
            match pick(rng, &all) {
                Some(i) => {
                    // Remember every text of what is erased (the whole fact history for a fact).
                    let ids = if k == Kind::Fact {
                        corpus_core::purge::fact_chain(&s.doc, i)
                    } else {
                        vec![i.clone()]
                    };
                    for (tk, tid, t) in texts.iter() {
                        if *tk == k && ids.contains(tid) {
                            erased_markers.push(t.clone());
                        }
                    }
                    ("item.erase", json!({"kind": k.as_str(), "id": i}))
                }
                None => return,
            }
        }
        12 => (
            "setting.set",
            json!({"key": "backup.daily_copies", "value": rng.random_range(3..20)}),
        ),
        13 => (
            "availability.set",
            json!({"days": [rng.random_range(1..8)], "max_sessions": rng.random_range(1..8)}),
        ),
        14 => (
            "checkin.record",
            json!({"date": today.to_string(), "form": rng.random_range(1..6), "word": m}),
        ),
        15 => {
            let list = corpus_core::conflicts::list(&s.doc);
            match list.first() {
                Some(cf) if cf["kind"] == "fact" => {
                    ("conflict.keep_fact", json!({"keep": cf["candidates"][0]}))
                }
                Some(cf) => (
                    "conflict.choose_value",
                    json!({"planned": cf["planned"], "field": cf["field"], "value": cf["values"][0]}),
                ),
                None => return,
            }
        }
        _ => match pick(rng, &live_ids(s, Kind::Done)) {
            Some(i) => (
                "done.change",
                json!({"id": i, "remark": m, "difficulty": rng.random_range(0..11)}),
            ),
            None => return,
        },
    };
    let mut r = s.execute(&c, &Request::new(action, args.clone())).unwrap();
    if let Response::NeedsConfirmation { .. } = r {
        let keys = r.warning_keys();
        r = s
            .execute(&c, &Request::new(action, args.clone()).confirmed(&keys))
            .unwrap();
    }
    if let Response::Done { result, .. } = &r
        && let Some(id) = result["id"].as_str()
        && args.to_string().contains(&m)
    {
        let k = match action.split('.').next().unwrap() {
            "planned" => Kind::Planned,
            "done" => Kind::Done,
            "checkin" => Kind::Checkin,
            _ => Kind::Fact,
        };
        texts.push((k, id.to_string(), m.clone()));
    }
}

fn converge(a: &mut Dev, b: &mut Dev) -> usize {
    for round in 0..40 {
        let p = a.packet();
        b.receive(&p);
        let p = b.packet();
        a.receive(&p);
        let same = a.store.doc.state_json() == b.store.doc.state_json();
        if same
            && !corpus_core::purge::pending(&a.store.doc)
            && !corpus_core::purge::pending(&b.store.doc)
        {
            return round;
        }
    }
    panic!("no convergence");
}

fn scenario(seed: u64) {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let files = rng.random_range(0..10) == 0;
    let start = at("2027-03-01");
    let dir_a = files.then(|| tempfile::tempdir().unwrap());
    let ca = Ctx::new(start, Author::Person, "dev-a");
    let mut store_a = Store::create(
        dir_a.as_ref().map(|d| d.path()),
        &ca,
        "a",
        IdGen::seeded(seed * 7 + 1),
    )
    .unwrap();
    let snap = sync::invite(&mut store_a, &ca, "dev-b", "b").unwrap();
    let dir_b = files.then(|| tempfile::tempdir().unwrap());
    let cb = Ctx::new(start, Author::Person, "dev-b");
    let store_b = Store::join(
        dir_b.as_ref().map(|d| d.path()),
        &snap,
        &cb,
        "b",
        IdGen::seeded(seed * 7 + 2),
    )
    .unwrap();
    let mut devs = [
        Dev {
            store: store_a,
            name: "dev-a".into(),
            known_peer: None,
            clock: start,
            dir: dir_a,
        },
        Dev {
            store: store_b,
            name: "dev-b".into(),
            known_peer: None,
            clock: start,
            dir: dir_b,
        },
    ];
    // The network: packets in flight, delivered in any order, sometimes twice, sometimes never.
    let mut wire: Vec<(usize, Packet)> = vec![];
    let (mut marker, mut erased, mut texts) = (seed * 1_000_000, vec![], vec![]);
    let steps = rng.random_range(10..60);
    let (mut restarted, mut conflicted) = (false, false);
    for step in 0..steps {
        let who = rng.random_range(0..2);
        conflicted |= !corpus_core::conflicts::list(&devs[who].store.doc).is_empty();
        match rng.random_range(0..10) {
            0..=4 => random_action(
                &mut rng,
                &mut devs[who],
                &mut marker,
                &mut erased,
                &mut texts,
            ),
            5 | 6 => {
                let p = devs[who].packet();
                wire.push((1 - who, p));
            }
            7 | 8 if !wire.is_empty() => {
                let i = rng.random_range(0..wire.len());
                let (to, p) = if rng.random_range(0..4) == 0 {
                    wire[i].clone()
                } else {
                    wire.remove(i)
                };
                devs[to].receive(&p);
            }
            7 => {}
            8 => {
                if !wire.is_empty() {
                    wire.remove(rng.random_range(0..wire.len()));
                }
            }
            _ => {
                if rng.random_range(0..3) == 0 {
                    restarted = true;
                    devs[who].restart(seed * 100 + step);
                } else {
                    devs[who].clock += Duration::hours(rng.random_range(1..30));
                }
            }
        }
    }
    let [a, b] = &mut devs;
    converge(a, b);
    conflicted |= !corpus_core::conflicts::list(&a.store.doc).is_empty();
    for (flag, counter) in [
        (!erased.is_empty(), &WITH_ERASED),
        (conflicted, &WITH_CONFLICT),
        (restarted, &WITH_RESTART),
        (files, &WITH_FILES),
    ] {
        if flag {
            counter.fetch_add(1, Ordering::Relaxed);
        }
    }
    assert_eq!(
        a.store.doc.state_json(),
        b.store.doc.state_json(),
        "seed {seed}"
    );
    assert_eq!(
        corpus_core::conflicts::list(&a.store.doc),
        corpus_core::conflicts::list(&b.store.doc)
    );
    // Erased text: in no device's file, nor in the Loro history.
    for d in [&*a, &*b] {
        let mut blobs = vec![d.store.doc.loro.export(ExportMode::Snapshot).unwrap()];
        if let Some(dir) = &d.dir {
            blobs.extend(all_files(dir.path()).into_iter().map(|x| x.1));
        }
        for m in &erased {
            assert!(
                !blobs.iter().any(|b| contains(b, m)),
                "seed {seed}: erased text {m} still on {}",
                d.name
            );
        }
    }
}

#[test]
fn thousand_random_scenarios_converge() {
    let n: u64 = std::env::var("SYNC_SCENARIOS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1000);
    let first: u64 = std::env::var("SYNC_FIRST")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    for seed in first..first + n {
        scenario(seed);
    }
    let (e, c, r, f) = (
        WITH_ERASED.load(Ordering::Relaxed),
        WITH_CONFLICT.load(Ordering::Relaxed),
        WITH_RESTART.load(Ordering::Relaxed),
        WITH_FILES.load(Ordering::Relaxed),
    );
    println!(
        "{n} scenarios: {e} with erased text, {c} with a conflict, {r} with a restart, {f} on files"
    );
    // The scenarios must really exercise what they claim to test.
    assert!(e * 5 > n as usize && c * 10 > n as usize && r * 5 > n as usize && f * 20 > n as usize);
}

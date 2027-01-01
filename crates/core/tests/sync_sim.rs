//! Criterion: two or three simulated devices, with cuts and disorder, end
//! identical, over at least 1 000 random scenarios. Clocks may be wrong
//! (two years late, two days early); a device may delete everything (the
//! others follow when the person says yes), remove another device (which
//! starts again from a copy), restart, or do its housekeeping. At the end:
//! erased text and older generations are in no file and no history; no fact
//! that took over from an erased one survives; nothing deleted was erased
//! for good before the days had really passed.

mod common;
use chrono::{Duration, NaiveDateTime};
use common::*;
use corpus_core::actions::{Request, Response};
use corpus_core::ids::IdGen;
use corpus_core::sync::{self, Outcome, Packet};
use corpus_core::{Author, Ctx, Kind, Store};
use loro::ExportMode;
use rand::{RngExt, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};

static WITH_ERASED: AtomicUsize = AtomicUsize::new(0);
static WITH_CONFLICT: AtomicUsize = AtomicUsize::new(0);
static WITH_RESTART: AtomicUsize = AtomicUsize::new(0);
static WITH_FILES: AtomicUsize = AtomicUsize::new(0);
static WITH_THREE: AtomicUsize = AtomicUsize::new(0);
static WITH_WIPE: AtomicUsize = AtomicUsize::new(0);
static WITH_REMOVED: AtomicUsize = AtomicUsize::new(0);
static WITH_ERASE_DUE: AtomicUsize = AtomicUsize::new(0);

struct Dev {
    store: Store,
    name: String,
    /// Last version heard from each other device.
    known: BTreeMap<String, Vec<u8>>,
    /// This device's clock minus the true time.
    offset: Duration,
    dir: Option<tempfile::TempDir>,
    /// Another device said this one was removed.
    told_removed: bool,
}

/// What the world knows, to check the devices against.
struct World {
    now: NaiveDateTime,
    marker: u64,
    /// Texts written: (generation, kind, id, text).
    texts: Vec<(i64, Kind, String, String)>,
    /// Texts erased for good.
    erased: Vec<String>,
    /// First true time each record was deleted.
    deleted: BTreeMap<String, NaiveDateTime>,
    erase_due: bool,
}

impl Dev {
    fn ctx(&self, w: &World) -> Ctx {
        Ctx::new(w.now + self.offset, Author::Person, &self.name)
    }
    fn packet_for(&self, to: &str) -> Packet {
        sync::packet_for(&self.store, self.known.get(to).map(Vec::as_slice)).unwrap()
    }
    /// Receive a packet; a deletion of everything is accepted when the person says yes.
    fn receive(&mut self, w: &World, p: &Packet, yes: bool) -> Outcome {
        let c = self.ctx(w);
        let mut out = sync::receive(&mut self.store, &c, p).unwrap();
        if out == Outcome::ConfirmWipe && yes {
            out = sync::accept_wipe(&mut self.store, &c, p).unwrap();
        }
        assert!(
            matches!(
                out,
                Outcome::Ok
                    | Outcome::Resend
                    | Outcome::SenderObsolete
                    | Outcome::ConfirmWipe
                    | Outcome::Wiped
                    | Outcome::SenderMustRejoin
                    | Outcome::Removed
            ),
            "unexpected outcome {out:?}"
        );
        self.told_removed |= out == Outcome::Removed;
        if out != Outcome::ConfirmWipe {
            self.known.insert(p.from.clone(), p.version.clone());
        }
        out
    }
    /// Stop and start again: in-memory knowledge is lost, the file stays.
    fn restart(&mut self, seed: u64) {
        self.known.clear();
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
                    notices: vec![],
                };
            }
        }
    }
    fn removed(&self) -> bool {
        self.told_removed || !self.store.active_devices().contains(&self.name)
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
fn random_action(rng: &mut ChaCha8Rng, devs: &mut [Dev], who: usize, w: &mut World) {
    let names: Vec<String> = devs.iter().map(|d| d.name.clone()).collect();
    let d = &mut devs[who];
    let mut c = d.ctx(w);
    let today = c.today();
    let day = |rng: &mut ChaCha8Rng| (today + Duration::days(rng.random_range(0..20))).to_string();
    let time = |rng: &mut ChaCha8Rng| {
        format!(
            "{:02}:{:02}",
            rng.random_range(6..21),
            [0, 30][rng.random_range(0..2)]
        )
    };
    w.marker += 1;
    let m = format!("mk{:06}x", w.marker);
    let s = &mut d.store;
    let (action, args): (&str, Value) = match rng.random_range(0..21) {
        0 => (
            "goal.add",
            json!({"title": m, "deadline": day(rng), "activity": "running"}),
        ),
        1 => match pick(rng, &open_facts(s, "goal")) {
            // Sometimes only the date changes: the title is copied into the new fact.
            Some(g) if rng.random_range(0..2) == 0 => {
                ("goal.change", json!({"id": g, "deadline": day(rng)}))
            }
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
                Some(i) => {
                    let key = format!("{}/{i}", k.as_str());
                    w.deleted.entry(key).or_insert(w.now);
                    ("item.delete", json!({"kind": k.as_str(), "id": i}))
                }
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
                    for (_, tk, tid, t) in w.texts.iter() {
                        if *tk == k && ids.contains(tid) {
                            w.erased.push(t.clone());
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
        16 => {
            // The application's housekeeping.
            c.author = Author::App;
            ("data.erase_due", json!({}))
        }
        17 if rng.random_range(0..12) == 0 => ("data.wipe_all", json!({})),
        18 if rng.random_range(0..4) == 0 => {
            let others: Vec<String> = s
                .active_devices()
                .into_iter()
                .filter(|x| *x != d.name && names.contains(x))
                .collect();
            match pick(rng, &others) {
                Some(o) => ("device.remove", json!({"device": o})),
                None => return,
            }
        }
        17 | 18 => return,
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
    if std::env::var("SYNC_TRACE").is_ok() {
        eprintln!(
            "{} gen{} {action} {args} -> {r:?}",
            d.name,
            s.doc.generation()
        );
    }
    let Response::Done { result, .. } = &r else {
        return;
    };
    if action == "data.erase_due" {
        // Nothing deleted is erased for good before the days have really passed.
        let days = Duration::days(
            s.doc
                .person_settings()
                .get("data.erase_after_days")
                .and_then(Value::as_i64)
                .unwrap_or(7),
        );
        for e in result["erased"].as_array().into_iter().flatten() {
            for k in [Kind::Fact, Kind::Planned, Kind::Done] {
                if let Some(t) = w
                    .deleted
                    .get(&format!("{}/{}", k.as_str(), e.as_str().unwrap()))
                {
                    assert!(w.now - *t >= days, "erased {} after {:?}", e, w.now - *t);
                    w.erase_due = true;
                }
            }
        }
    }
    if let Some(id) = result["id"].as_str()
        && args.to_string().contains(&m)
    {
        let k = match action.split('.').next().unwrap() {
            "planned" => Kind::Planned,
            "done" => Kind::Done,
            "checkin" => Kind::Checkin,
            _ => Kind::Fact,
        };
        w.texts
            .push((s.doc.generation(), k, id.to_string(), m.clone()));
    }
    // A goal changed without a new title still carries an old text: follow it.
    if action == "goal.change"
        && let Some(id) = result["id"].as_str()
        && let Some(old) = args["id"].as_str()
    {
        let carried: Vec<String> = w
            .texts
            .iter()
            .filter(|t| t.2 == old)
            .map(|t| t.3.clone())
            .collect();
        for t in carried {
            w.texts
                .push((s.doc.generation(), Kind::Fact, id.to_string(), t));
        }
    }
}

/// A removed device that knows it starts again from a copy of an active one.
fn rejoin_removed(devs: &mut [Dev], w: &World) {
    for i in 0..devs.len() {
        if !devs[i].removed() {
            continue;
        }
        // From an active device; when every device was removed, from any other one.
        let Some(a) = (0..devs.len())
            .find(|&j| j != i && !devs[j].removed())
            .or_else(|| (0..devs.len()).find(|&j| j != i))
        else {
            continue;
        };
        let name = devs[i].name.clone();
        let ca = devs[a].ctx(w);
        let copy = sync::invite(&mut devs[a].store, &ca, &name, &name).unwrap();
        let ci = devs[i].ctx(w);
        if devs[i].store.doc.generation() <= devs[a].store.doc.generation() {
            if std::env::var("SYNC_TRACE").is_ok() {
                eprintln!("  {} starts again from {}", devs[i].name, devs[a].name);
            }
            sync::rejoin(&mut devs[i].store, &ci, &copy).unwrap();
            devs[i].known.clear();
            devs[i].told_removed = false;
        }
    }
}

fn converge(devs: &mut [Dev], w: &World) {
    for _ in 0..60 {
        rejoin_removed(devs, w);
        for i in 0..devs.len() {
            for j in 0..devs.len() {
                if i != j {
                    let to = devs[j].name.clone();
                    let p = devs[i].packet_for(&to);
                    // The person reads "the other device must start again from a copy".
                    let out = devs[j].receive(w, &p, true);
                    if std::env::var("SYNC_TRACE").is_ok() {
                        eprintln!("  {} -> {}: {out:?}", devs[i].name, devs[j].name);
                    }
                    if out == Outcome::SenderMustRejoin {
                        devs[i].told_removed = true;
                    }
                }
            }
        }
        let first = devs[0].store.doc.state_json();
        let same = devs.iter().all(|d| d.store.doc.state_json() == first);
        let settled = devs
            .iter()
            .all(|d| !corpus_core::purge::pending(&d.store.doc) && !d.removed());
        if same && settled {
            return;
        }
    }
    for d in devs.iter() {
        eprintln!(
            "{} gen{} removed={} pending={} active={:?}",
            d.name,
            d.store.doc.generation(),
            d.removed(),
            corpus_core::purge::pending(&d.store.doc),
            d.store.active_devices()
        );
    }
    panic!("no convergence");
}

fn scenario(seed: u64) {
    if std::env::var("SYNC_TRACE").is_ok() {
        eprintln!("== seed {seed}");
    }
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let files = rng.random_range(0..10) == 0;
    let n = if rng.random_range(0..3) == 0 { 3 } else { 2 };
    let start = at("2027-03-01");
    let mut offsets = [Duration::zero(), Duration::days(-730), Duration::days(2)];
    for i in (1..offsets.len()).rev() {
        offsets.swap(i, rng.random_range(0..=i));
    }
    if rng.random_range(0..2) == 0 {
        offsets = [Duration::zero(); 3];
    }
    let names = ["dev-a", "dev-b", "dev-c"];
    let mut devs: Vec<Dev> = vec![];
    let dir = files.then(|| tempfile::tempdir().unwrap());
    let ca = Ctx::new(start + offsets[0], Author::Person, names[0]);
    let first = Store::create(
        dir.as_ref().map(|d| d.path()),
        &ca,
        names[0],
        IdGen::seeded(seed * 7 + 1),
    )
    .unwrap();
    devs.push(Dev {
        store: first,
        name: names[0].into(),
        known: BTreeMap::new(),
        offset: offsets[0],
        dir,
        told_removed: false,
    });
    for i in 1..n {
        let c0 = devs[0].ctx(&World {
            now: start,
            marker: 0,
            texts: vec![],
            erased: vec![],
            deleted: BTreeMap::new(),
            erase_due: false,
        });
        let snap = sync::invite(&mut devs[0].store, &c0, names[i], names[i]).unwrap();
        let dir = files.then(|| tempfile::tempdir().unwrap());
        let c = Ctx::new(start + offsets[i], Author::Person, names[i]);
        let s = Store::join(
            dir.as_ref().map(|d| d.path()),
            &snap,
            &c,
            names[i],
            IdGen::seeded(seed * 7 + 1 + i as u64),
        )
        .unwrap();
        devs.push(Dev {
            store: s,
            name: names[i].into(),
            known: BTreeMap::new(),
            offset: offsets[i],
            dir,
            told_removed: false,
        });
    }
    let mut w = World {
        now: start,
        marker: seed * 1_000_000,
        texts: vec![],
        erased: vec![],
        deleted: BTreeMap::new(),
        erase_due: false,
    };
    // The network: packets in flight, delivered in any order, sometimes twice, sometimes never.
    let mut wire: Vec<(usize, Packet)> = vec![];
    let steps = rng.random_range(10..70);
    let (mut restarted, mut conflicted) = (false, false);
    for step in 0..steps {
        let who = rng.random_range(0..n);
        conflicted |= !corpus_core::conflicts::list(&devs[who].store.doc).is_empty();
        match rng.random_range(0..10) {
            0..=4 => random_action(&mut rng, &mut devs, who, &mut w),
            5 | 6 => {
                let to = (who + rng.random_range(1..n)) % n;
                let p = devs[who].packet_for(&devs[to].name.clone());
                wire.push((to, p));
            }
            7 | 8 if !wire.is_empty() => {
                let i = rng.random_range(0..wire.len());
                let (to, p) = if rng.random_range(0..4) == 0 {
                    wire[i].clone()
                } else {
                    wire.remove(i)
                };
                let yes = rng.random_range(0..2) == 0;
                if std::env::var("SYNC_TRACE").is_ok() {
                    eprintln!(
                        "deliver to {} gen{} from {} gen{} yes={yes}",
                        devs[to].name,
                        devs[to].store.doc.generation(),
                        p.from,
                        p.generation
                    );
                }
                if devs[to].receive(&w, &p, yes) == Outcome::SenderMustRejoin
                    && let Some(f) = devs.iter_mut().find(|d| d.name == p.from)
                {
                    f.told_removed = true;
                }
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
                    w.now += Duration::hours(rng.random_range(1..120));
                }
            }
        }
    }
    // Sometimes a device does its housekeeping, days pass, and it does it again.
    if rng.random_range(0..2) == 0 {
        let who = rng.random_range(0..n);
        let c = devs[who].ctx(&w);
        if let Some(i) = pick(&mut rng, &live_ids(&devs[who].store, Kind::Done)) {
            w.deleted.entry(format!("done/{i}")).or_insert(w.now);
            let args = json!({"kind": "done", "id": i});
            devs[who]
                .store
                .execute(&c, &Request::new("item.delete", args))
                .unwrap();
        }
        for pass in 0..2 {
            w.now += Duration::days(pass * rng.random_range(1..15));
            let mut c = devs[who].ctx(&w);
            c.author = Author::App;
            let r = devs[who]
                .store
                .execute(&c, &Request::new("data.erase_due", json!({})))
                .unwrap();
            let erased = r.result().map(|v| v["erased"].clone()).unwrap_or_default();
            for e in erased.as_array().into_iter().flatten() {
                for k in [Kind::Fact, Kind::Planned, Kind::Done] {
                    let key = format!("{}/{}", k.as_str(), e.as_str().unwrap());
                    if let Some(t) = w.deleted.get(&key) {
                        let days = Duration::days(7);
                        assert!(
                            w.now - *t >= days,
                            "seed {seed}: erased {e} after {:?}",
                            w.now - *t
                        );
                        w.erase_due = true;
                    }
                }
            }
        }
    }
    let wiped = devs.iter().any(|d| d.store.doc.generation() > 1);
    let removed = devs.iter().any(|d| d.removed());
    converge(&mut devs, &w);
    conflicted |= !corpus_core::conflicts::list(&devs[0].store.doc).is_empty();
    for (flag, counter) in [
        (!w.erased.is_empty(), &WITH_ERASED),
        (conflicted, &WITH_CONFLICT),
        (restarted, &WITH_RESTART),
        (files, &WITH_FILES),
        (n == 3, &WITH_THREE),
        (wiped, &WITH_WIPE),
        (removed, &WITH_REMOVED),
        (w.erase_due, &WITH_ERASE_DUE),
    ] {
        if flag {
            counter.fetch_add(1, Ordering::Relaxed);
        }
    }
    let state = devs[0].store.doc.state_json();
    let generation = devs[0].store.doc.generation();
    for d in &devs {
        assert_eq!(d.store.doc.state_json(), state, "seed {seed}");
        assert_eq!(
            corpus_core::conflicts::list(&d.store.doc),
            corpus_core::conflicts::list(&devs[0].store.doc)
        );
        // No fact that took over from an erased fact survives.
        let gone: Vec<String> = corpus_core::purge::erased(&d.store.doc)
            .into_iter()
            .map(|x| x.1)
            .collect();
        d.store.doc.each(Kind::Fact, |id, f| {
            let from = f["replaces"].as_str().unwrap_or_default();
            assert!(
                !gone.contains(&from.to_string()),
                "seed {seed}: {id} follows an erased fact"
            );
        });
    }
    // Erased text and older generations: in no device's file, nor in the Loro history.
    let old: Vec<&String> = w
        .texts
        .iter()
        .filter(|t| t.0 < generation)
        .map(|t| &t.3)
        .collect();
    for d in &devs {
        let mut blobs = vec![d.store.doc.loro.export(ExportMode::Snapshot).unwrap()];
        if let Some(dir) = &d.dir {
            blobs.extend(all_files(dir.path()).into_iter().map(|x| x.1));
        }
        for m in w.erased.iter().chain(old.iter().copied()) {
            if std::env::var("SYNC_TRACE").is_ok() && blobs.iter().any(|b| contains(b, m)) {
                eprintln!(
                    "{m}: erased {} old {} gen {generation} texts {:?}",
                    w.erased.contains(m),
                    old.contains(&m),
                    w.texts.iter().filter(|t| &t.3 == m).collect::<Vec<_>>()
                );
                eprintln!(
                    "{}",
                    serde_json::to_string_pretty(&d.store.doc.data_json()).unwrap()
                );
            }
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
    let count = |c: &AtomicUsize| c.load(Ordering::Relaxed);
    let (e, c, r, f) = (
        count(&WITH_ERASED),
        count(&WITH_CONFLICT),
        count(&WITH_RESTART),
        count(&WITH_FILES),
    );
    let (t, wp, rm, ed) = (
        count(&WITH_THREE),
        count(&WITH_WIPE),
        count(&WITH_REMOVED),
        count(&WITH_ERASE_DUE),
    );
    println!(
        "{n} scenarios: {e} with erased text, {c} with a conflict, {r} with a restart, {f} on files, \
         {t} with three devices, {wp} with delete everything, {rm} with a removed device, \
         {ed} with housekeeping erasing"
    );
    // The scenarios must really exercise what they claim to test.
    let share = |x: usize, one_in: usize| x * one_in > n as usize;
    assert!(share(e, 5) && share(c, 10) && share(r, 5) && share(f, 20));
    assert!(share(t, 5) && share(wp, 20) && share(rm, 20) && share(ed, 50));
}

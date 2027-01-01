#![allow(dead_code)]
//! Helpers shared by the tests.

use chrono::{NaiveDate, NaiveDateTime};
use corpus_core::actions::{Request, Response};
use corpus_core::ids::IdGen;
use corpus_core::{Author, Ctx, Store};
use serde_json::Value;

pub fn at(day: &str) -> NaiveDateTime {
    NaiveDate::parse_from_str(day, "%Y-%m-%d")
        .unwrap()
        .and_hms_opt(9, 0, 0)
        .unwrap()
}

pub fn ctx(day: &str, device: &str) -> Ctx {
    Ctx::new(at(day), Author::Person, device)
}

pub fn mem_store(seed: u64, day: &str, device: &str) -> Store {
    Store::create(None, &ctx(day, device), device, IdGen::seeded(seed)).unwrap()
}

/// Run an action; confirm its warnings once if any; panic if refused.
pub fn run(s: &mut Store, c: &Ctx, action: &str, args: Value) -> Value {
    let r = s.execute(c, &Request::new(action, args.clone())).unwrap();
    let r = match r {
        Response::NeedsConfirmation { .. } => {
            let keys = r.warning_keys();
            s.execute(c, &Request::new(action, args).confirmed(&keys))
                .unwrap()
        }
        r => r,
    };
    match r {
        Response::Done { result, .. } => result,
        other => panic!("{action}: {other:?}"),
    }
}

pub fn try_run(s: &mut Store, c: &Ctx, action: &str, args: Value) -> Response {
    s.execute(c, &Request::new(action, args)).unwrap()
}

pub fn id(v: &Value) -> String {
    v["id"].as_str().unwrap().to_string()
}

/// Does `needle` appear in these bytes, raw or in the decoded Loro history?
pub fn contains(hay: &[u8], needle: &str) -> bool {
    corpus_core::audit::contains_text(hay, needle)
}

/// Every file under a folder, with its bytes.
pub fn all_files(dir: &std::path::Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(all_files(&p));
        } else {
            out.push((p.clone(), std::fs::read(&p).unwrap()));
        }
    }
    out
}

/// The same JSON with one person id written in place of another: an import keeps the
/// importing device's own person id, everything else must be equal.
pub fn with_person(v: &Value, from: &str, to: &str) -> Value {
    serde_json::from_str(&v.to_string().replace(from, to)).unwrap()
}

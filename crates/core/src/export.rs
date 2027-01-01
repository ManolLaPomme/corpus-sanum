//! Readable export (JSON) and lossless import.
//!
//! The export holds everything the person owns: profile facts with their
//! history, sessions, answers, settings, notices already given. It is built
//! from the current state only, so deleted text is never in it. Device list
//! and deletion bookkeeping stay on the devices.

use crate::ctx::Ctx;
use crate::doc::{Kind, META, PersonDoc, SETTINGS, SHOWN};
use crate::error::{CoreError, Result};
use crate::json::{canonical, to_loro};
use serde_json::{Value, json};

pub const EXPORT_KIND: &str = "corpus-export";

pub fn export(doc: &PersonDoc, ctx: &Ctx) -> Value {
    canonical(&json!({
        "kind": EXPORT_KIND,
        "format": crate::FORMAT_VERSION,
        "exported_at": ctx.stamp(),
        "data": doc.data_json(),
    }))
}

/// Build a new document from an export. Ids, dates, authors and concurrent values are kept.
pub fn import(v: &Value, peer: u64, ctx: &Ctx) -> Result<PersonDoc> {
    if v["kind"] != EXPORT_KIND {
        return Err(CoreError::refused("refused-import-not-an-export"));
    }
    if v["format"]
        .as_i64()
        .is_none_or(|f| f > crate::FORMAT_VERSION)
    {
        return Err(CoreError::refused("refused-format-newer"));
    }
    let data = &v["data"];
    let doc = PersonDoc::empty(peer)?;
    for (root, map) in [
        (META, &data[META]),
        (SETTINGS, &data[SETTINGS]),
        (SHOWN, &data[SHOWN]),
    ] {
        for (k, x) in map.as_object().into_iter().flatten() {
            doc.loro.get_map(root).insert(k, to_loro(x))?;
        }
    }
    if doc.person().is_empty() {
        return Err(CoreError::refused("refused-import-not-an-export"));
    }
    for k in Kind::ALL {
        for (id, rec) in data[k.as_str()].as_object().into_iter().flatten() {
            let r = rec
                .as_object()
                .ok_or_else(|| CoreError::refused("refused-import-not-an-export"))?;
            doc.restore_record(k, id, r)?;
        }
    }
    doc.commit(ctx, "data.import");
    Ok(doc)
}

/// Compare two exports field by field; returns the paths that differ.
pub fn differences(a: &Value, b: &Value) -> Vec<String> {
    let mut out = vec![];
    diff("", a, b, &mut out);
    out
}

fn diff(path: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                diff(
                    &format!("{path}/{k}"),
                    x.get(k).unwrap_or(&Value::Null),
                    y.get(k).unwrap_or(&Value::Null),
                    out,
                );
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                diff(&format!("{path}/{i}"), p, q, out);
            }
        }
        _ => {
            if a != b {
                out.push(path.to_string());
            }
        }
    }
}

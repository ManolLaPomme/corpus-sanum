//! Readable export (JSON); the import is the `data.import` action.
//!
//! The export holds everything the person owns: profile facts with their
//! history, sessions, answers, settings, notices already given, records set
//! aside. It is built from the current state only, so deleted text is never
//! in it. Device list, generation and deletion bookkeeping stay on the devices.

use crate::ctx::Ctx;
use crate::doc::PersonDoc;
use crate::error::{CoreError, Result};
use crate::json::canonical;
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

/// An export this version can read: right kind, format not newer.
pub fn check_header(v: &Value) -> Result<()> {
    if v["kind"] != EXPORT_KIND || !v["data"].is_object() {
        return Err(CoreError::refused("refused-import-not-an-export"));
    }
    if v["format"]
        .as_i64()
        .is_none_or(|f| f > crate::FORMAT_VERSION)
    {
        return Err(CoreError::refused("refused-format-newer"));
    }
    Ok(())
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

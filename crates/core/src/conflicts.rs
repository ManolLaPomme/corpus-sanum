//! Values changed on two devices at the same time, kept both so the person
//! chooses (need 16): a fact replaced twice (goal, availability, period...),
//! two current facts of a single rubric, or a planned session's day or time.

use crate::actions::facts_api::single_rubrics;
use crate::doc::{Kind, MV_FIELDS, PersonDoc};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub fn list(doc: &PersonDoc) -> Vec<Value> {
    let mut out = vec![];
    let mut by_replaced: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut by_single: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let singles = single_rubrics();
    doc.each(Kind::Fact, |id, f| {
        let open = f.get("closed_at").is_none_or(Value::is_null)
            && f.get("deleted_at").is_none_or(Value::is_null);
        if !open {
            return;
        }
        if let Some(r) = f["replaces"].as_str() {
            by_replaced
                .entry(r.to_string())
                .or_default()
                .push(id.to_string());
        }
        if let Some(rb) = f["rubric"].as_str().filter(|r| singles.contains(r)) {
            by_single
                .entry(rb.to_string())
                .or_default()
                .push(id.to_string());
        }
    });
    let mut seen: Vec<Vec<String>> = vec![];
    for (replaced, mut ids) in by_replaced {
        if ids.len() > 1 {
            ids.sort();
            seen.push(ids.clone());
            out.push(json!({"kind": "fact", "replaces": replaced, "candidates": ids}));
        }
    }
    for (rubric, mut ids) in by_single {
        ids.sort();
        if ids.len() > 1 && !seen.contains(&ids) {
            out.push(json!({"kind": "fact", "rubric": rubric, "candidates": ids}));
        }
    }
    for id in doc.ids(Kind::Planned) {
        for (k, field) in MV_FIELDS {
            if *k != Kind::Planned {
                continue;
            }
            let values = doc.mv_values(Kind::Planned, &id, field);
            if values.len() > 1 {
                out.push(json!({"kind": "value", "planned": id, "field": field, "values": values}));
            }
        }
    }
    out
}

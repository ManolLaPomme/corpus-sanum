//! The person's file: a Loro document with a fixed layout (format 1).
//!
//! Roots:
//! - `meta`: format, person id, generation (see [`crate::sync`]);
//! - `devices`: devices that share this file;
//! - `purges`: deletion points waiting for every device (see [`crate::purge`]);
//! - `settings`: the person's setting values;
//! - `shown`: one-time notices already given;
//! - `set_aside`: imported or migrated records that failed the checks, with the reason;
//! - one map per record kind ([`Kind`]): id -> record.
//!
//! A record is a map of plain values, plus `<field>_edits` maps for the
//! fields that keep concurrent values (see [`MV_FIELDS`]). Every record
//! carries its person id, who created and last changed it, and when.

use crate::ctx::Ctx;
use crate::error::{CoreError, Result};
use crate::json::{from_loro, to_loro};
use loro::{Container, LoroDoc, LoroMap, LoroValue, ValueOrContainer};
use serde_json::{Map, Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// Dated facts about the person (profile, goals, availability, health, periods, notes...).
    Fact,
    /// Planned sessions.
    Planned,
    /// Done (or not done) sessions.
    Done,
    /// "How are you?" answers and other questionnaires.
    Checkin,
    /// Conditions found by the app (start and end dates).
    Condition,
    /// Plan change log.
    Revision,
    /// Training cycles and phases.
    Cycle,
    /// Conversation messages.
    Message,
}

impl Kind {
    pub const ALL: [Kind; 8] = // fixed: number of kinds listed below
        [
            Kind::Fact,
            Kind::Planned,
            Kind::Done,
            Kind::Checkin,
            Kind::Condition,
            Kind::Revision,
            Kind::Cycle,
            Kind::Message,
        ];
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Fact => "facts",
            Kind::Planned => "planned",
            Kind::Done => "done",
            Kind::Checkin => "checkins",
            Kind::Condition => "conditions",
            Kind::Revision => "revisions",
            Kind::Cycle => "cycles",
            Kind::Message => "messages",
        }
    }
    pub fn parse(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.as_str() == s)
    }
}

/// Fields whose concurrent changes are all kept, so the person chooses (need 16).
pub const MV_FIELDS: &[(Kind, &str)] = &[(Kind::Planned, "day"), (Kind::Planned, "time")];

pub fn is_mv(kind: Kind, field: &str) -> bool {
    MV_FIELDS.iter().any(|(k, f)| *k == kind && *f == field)
}

fn edits_name(field: &str) -> String {
    format!("{field}_edits")
}

pub const META: &str = "meta";
pub const DEVICES: &str = "devices";
pub const PURGES: &str = "purges";
pub const SETTINGS: &str = "settings";
pub const SHOWN: &str = "shown";
pub const SET_ASIDE: &str = "set_aside";

/// Fields written by the core on every record.
pub const META_FIELDS: &[&str] = &[
    "person",
    "created_at",
    "created_by",
    "updated_at",
    "updated_by",
    "deleted_at",
    "deleted_by",
];

pub struct PersonDoc {
    pub loro: LoroDoc,
}

fn map_child(parent: &LoroMap, key: &str) -> Option<LoroMap> {
    match parent.get(key) {
        Some(ValueOrContainer::Container(Container::Map(m))) => Some(m),
        _ => None,
    }
}

fn value_of(parent: &LoroMap, key: &str) -> Option<Value> {
    parent.get(key).map(|v| from_loro(&v.get_deep_value()))
}

impl PersonDoc {
    /// A new, empty person file.
    pub fn create(person: &str, generation: i64, peer: u64, ctx: &Ctx) -> Result<PersonDoc> {
        let d = PersonDoc::empty(peer)?;
        let m = d.loro.get_map(META);
        m.insert("format", crate::FORMAT_VERSION)?;
        m.insert("person", person)?;
        m.insert("generation", generation)?;
        m.insert("created_at", ctx.stamp())?;
        d.commit(ctx, "person.create");
        Ok(d)
    }

    pub fn empty(peer: u64) -> Result<PersonDoc> {
        let loro = LoroDoc::new();
        loro.set_peer_id(peer)?;
        Ok(PersonDoc { loro })
    }

    /// Open from bytes (snapshot or updates).
    pub fn from_bytes(bytes: &[u8], peer: u64) -> Result<PersonDoc> {
        let d = PersonDoc::empty(peer)?;
        d.loro
            .import(bytes)
            .map_err(|e| CoreError::Corrupt(e.to_string()))?;
        if d.person().is_empty() {
            return Err(CoreError::Corrupt("no person id".into()));
        }
        Ok(d)
    }

    /// A whole copy received from elsewhere: same person, the announced generation, a
    /// format this version can read. Anything else is refused before anything changes.
    pub fn check_copy(&self, person: &str, generation: i64) -> Result<()> {
        if self.format() > crate::FORMAT_VERSION {
            return Err(CoreError::refused("refused-format-newer"));
        }
        if self.person() != person || self.generation() != generation || person.is_empty() {
            return Err(CoreError::refused("refused-copy-incomplete"));
        }
        Ok(())
    }

    pub fn meta(&self, key: &str) -> Option<Value> {
        value_of(&self.loro.get_map(META), key)
    }
    pub fn person(&self) -> String {
        self.meta("person")
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default()
    }
    pub fn generation(&self) -> i64 {
        self.meta("generation")
            .and_then(|v| v.as_i64())
            .unwrap_or_default()
    }
    pub fn format(&self) -> i64 {
        self.meta("format")
            .and_then(|v| v.as_i64())
            .unwrap_or_default()
    }

    /// Write the pending changes as one commit, with author, device, action and date.
    pub fn commit(&self, ctx: &Ctx, action: &str) {
        let m = json!({"action": action, "by": ctx.author.as_str(), "device": ctx.device, "at": ctx.stamp()});
        self.loro.set_next_commit_message(&m.to_string());
        self.loro
            .set_next_commit_timestamp(ctx.now.and_utc().timestamp());
        self.loro.commit();
    }

    pub fn root(&self, kind: Kind) -> LoroMap {
        self.loro.get_map(kind.as_str())
    }

    fn record(&self, kind: Kind, id: &str) -> Option<LoroMap> {
        map_child(&self.root(kind), id)
    }

    pub fn exists(&self, kind: Kind, id: &str) -> bool {
        self.record(kind, id).is_some()
    }

    /// Exists and is not marked deleted.
    pub fn live(&self, kind: Kind, id: &str) -> bool {
        self.record(kind, id)
            .is_some_and(|r| value_of(&r, "deleted_at").is_none_or(|v| v.is_null()))
    }

    pub fn ids(&self, kind: Kind) -> Vec<String> {
        self.root(kind).keys().map(|k| k.to_string()).collect()
    }

    pub fn count(&self, kind: Kind) -> usize {
        self.root(kind).len()
    }

    /// One field of a record (plain value).
    pub fn field(&self, kind: Kind, id: &str, name: &str) -> Option<Value> {
        self.record(kind, id)
            .and_then(|r| value_of(&r, name))
            .filter(|v| !v.is_null())
    }

    /// A record as JSON, exactly as stored (edit maps included).
    pub fn get(&self, kind: Kind, id: &str) -> Option<Value> {
        self.record(kind, id)
            .map(|r| from_loro(&r.get_deep_value()))
    }

    /// A record as JSON, with concurrent-value fields shown as their current value
    /// (`null` and a `conflicts` entry when several values compete).
    pub fn view(&self, kind: Kind, id: &str) -> Option<Value> {
        let mut v = self.get(kind, id)?;
        let o = v.as_object_mut()?;
        let mut conflicts = vec![];
        for (k, f) in MV_FIELDS {
            if *k != kind {
                continue;
            }
            let values = self.mv_values(kind, id, f);
            o.remove(&edits_name(f));
            match values.len() {
                0 => {}
                1 => {
                    o.insert((*f).into(), values[0].clone());
                }
                _ => {
                    o.insert((*f).into(), Value::Null);
                    conflicts.push(json!({"field": f, "values": values}));
                }
            }
        }
        if !conflicts.is_empty() {
            o.insert("conflicts".into(), Value::Array(conflicts));
        }
        Some(v)
    }

    /// Call `f` with every record of a kind (id, stored JSON).
    pub fn each(&self, kind: Kind, mut f: impl FnMut(&str, &Value)) {
        let root = self.root(kind);
        let keys: Vec<String> = root.keys().map(|k| k.to_string()).collect();
        for k in keys {
            if let Some(r) = map_child(&root, &k) {
                f(&k, &from_loro(&r.get_deep_value()));
            }
        }
    }

    /// Call `f` with one field of every record (cheaper than [`Self::each`]).
    pub fn each_field(&self, kind: Kind, name: &str, mut f: impl FnMut(&str, Option<Value>)) {
        let root = self.root(kind);
        let keys: Vec<String> = root.keys().map(|k| k.to_string()).collect();
        for k in keys {
            if let Some(r) = map_child(&root, &k) {
                f(&k, value_of(&r, name));
            }
        }
    }

    fn stamp(&self, r: &LoroMap, ctx: &Ctx) -> Result<()> {
        r.insert("updated_at", ctx.stamp())?;
        r.insert("updated_by", ctx.author.as_str())?;
        Ok(())
    }

    /// Create a record. `fields` must not contain meta fields.
    pub fn create_record(
        &self,
        kind: Kind,
        id: &str,
        fields: &Map<String, Value>,
        ctx: &Ctx,
        edit_id: &mut dyn FnMut() -> String,
    ) -> Result<()> {
        let r = self.root(kind).insert_container(id, LoroMap::new())?;
        r.insert("person", self.person())?;
        r.insert("created_at", ctx.stamp())?;
        r.insert("created_by", ctx.author.as_str())?;
        self.stamp(&r, ctx)?;
        self.write_fields(kind, &r, fields, ctx, edit_id)
    }

    /// Change fields of a record; `null` removes a field.
    pub fn update_record(
        &self,
        kind: Kind,
        id: &str,
        fields: &Map<String, Value>,
        ctx: &Ctx,
        edit_id: &mut dyn FnMut() -> String,
    ) -> Result<()> {
        let r = self
            .record(kind, id)
            .ok_or_else(|| CoreError::refused("refused-not-found"))?;
        self.stamp(&r, ctx)?;
        self.write_fields(kind, &r, fields, ctx, edit_id)
    }

    fn write_fields(
        &self,
        kind: Kind,
        r: &LoroMap,
        fields: &Map<String, Value>,
        ctx: &Ctx,
        edit_id: &mut dyn FnMut() -> String,
    ) -> Result<()> {
        for (k, v) in fields {
            if is_mv(kind, k) {
                let edits = r.ensure_mergeable_map(&edits_name(k))?;
                let heads: Vec<Value> = mv_heads_of(&edits)
                    .into_iter()
                    .map(|(id, _)| Value::String(id))
                    .collect();
                if heads.len() == 1 && mv_heads_of(&edits)[0].1 == *v {
                    continue;
                }
                let e = json!({"value": v, "supersedes": heads, "at": ctx.stamp(), "by": ctx.author.as_str()});
                edits.insert(&edit_id(), to_loro(&e))?;
            } else if v.is_null() {
                r.delete(k)?;
            } else {
                r.insert(k, to_loro(v))?;
            }
        }
        Ok(())
    }

    /// Write raw record fields exactly (used by import and migration): edit maps included.
    pub fn restore_record(&self, kind: Kind, id: &str, rec: &Map<String, Value>) -> Result<()> {
        let r = self.root(kind).insert_container(id, LoroMap::new())?;
        for (k, v) in rec {
            if let Some(field) = k.strip_suffix("_edits").filter(|f| is_mv(kind, f)) {
                let _ = field;
                let edits = r.ensure_mergeable_map(k)?;
                for (eid, e) in v.as_object().into_iter().flatten() {
                    edits.insert(eid, to_loro(e))?;
                }
            } else {
                r.insert(k, to_loro(v))?;
            }
        }
        Ok(())
    }

    pub fn remove_record(&self, kind: Kind, id: &str) -> Result<()> {
        self.root(kind).delete(id)?;
        Ok(())
    }

    /// Current values of a concurrent-value field: (edit id, value), sorted.
    pub fn mv_heads(&self, kind: Kind, id: &str, field: &str) -> Vec<(String, Value)> {
        self.record(kind, id)
            .and_then(|r| map_child(&r, &edits_name(field)))
            .map(|e| mv_heads_of(&e))
            .unwrap_or_default()
    }

    /// The distinct current values of a concurrent-value field (the same value chosen twice is one value).
    pub fn mv_values(&self, kind: Kind, id: &str, field: &str) -> Vec<Value> {
        let mut v: Vec<Value> = vec![];
        for (_, x) in self.mv_heads(kind, id, field) {
            if !v.contains(&x) {
                v.push(x);
            }
        }
        v
    }

    /// Replace all current values by one (the person chose).
    pub fn mv_resolve(
        &self,
        kind: Kind,
        id: &str,
        field: &str,
        value: &Value,
        ctx: &Ctx,
        edit_id: String,
    ) -> Result<()> {
        let r = self
            .record(kind, id)
            .ok_or_else(|| CoreError::refused("refused-not-found"))?;
        let edits = r.ensure_mergeable_map(&edits_name(field))?;
        let heads: Vec<Value> = mv_heads_of(&edits)
            .into_iter()
            .map(|(id, _)| Value::String(id))
            .collect();
        let e = json!({"value": value, "supersedes": heads, "at": ctx.stamp(), "by": ctx.author.as_str()});
        edits.insert(&edit_id, to_loro(&e))?;
        self.stamp(&r, ctx)
    }

    /// A simple root map (settings, shown...) as JSON.
    pub fn simple_root(&self, name: &str) -> Map<String, Value> {
        match from_loro(&self.loro.get_map(name).get_deep_value()) {
            Value::Object(o) => o,
            _ => Map::new(),
        }
    }

    pub fn set_simple(&self, root: &str, key: &str, v: &Value) -> Result<()> {
        let m = self.loro.get_map(root);
        if v.is_null() {
            m.delete(key)?;
        } else {
            m.insert(key, to_loro(v))?;
        }
        Ok(())
    }

    /// The person's setting values (layer 3).
    pub fn person_settings(&self) -> std::collections::BTreeMap<String, Value> {
        self.simple_root(SETTINGS)
            .into_iter()
            .filter_map(|(k, v)| v.get("value").cloned().map(|x| (k, x)))
            .collect()
    }

    /// Everything the person owns, as JSON (no device list, no deletion bookkeeping).
    pub fn data_json(&self) -> Value {
        let mut o = Map::new();
        o.insert(META.into(), Value::Object(self.simple_root(META)));
        o.insert(SETTINGS.into(), Value::Object(self.simple_root(SETTINGS)));
        o.insert(SHOWN.into(), Value::Object(self.simple_root(SHOWN)));
        o.insert(SET_ASIDE.into(), Value::Object(self.simple_root(SET_ASIDE)));
        for k in Kind::ALL {
            o.insert(k.as_str().into(), from_loro(&self.root(k).get_deep_value()));
        }
        Value::Object(o)
    }

    /// Full state, including sync bookkeeping (used to compare devices).
    pub fn state_json(&self) -> Value {
        let mut v = self.data_json();
        v[DEVICES] = Value::Object(self.simple_root(DEVICES));
        v[PURGES] = from_loro(&self.loro.get_map(PURGES).get_deep_value());
        v[crate::purge::REQUESTS] = Value::Object(self.simple_root(crate::purge::REQUESTS));
        v
    }

    pub fn deep_value(&self) -> LoroValue {
        self.loro.get_deep_value()
    }
}

fn mv_heads_of(edits: &LoroMap) -> Vec<(String, Value)> {
    let all: Vec<(String, Value)> = match from_loro(&edits.get_deep_value()) {
        Value::Object(o) => o.into_iter().collect(),
        _ => vec![],
    };
    let superseded: std::collections::BTreeSet<String> = all
        .iter()
        .flat_map(|(_, e)| e["supersedes"].as_array().cloned().unwrap_or_default())
        .filter_map(|v| v.as_str().map(String::from))
        .collect();
    let mut heads: Vec<(String, Value)> = all
        .into_iter()
        .filter(|(id, _)| !superseded.contains(id))
        .map(|(id, e)| (id, e["value"].clone()))
        .collect();
    heads.sort_by(|a, b| a.0.cmp(&b.0));
    heads
}

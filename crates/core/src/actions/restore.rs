//! Records that arrive whole (an import, the migration) go through the same
//! checks as the actions: types, limits, closed lists, references, and what
//! is impossible (an end before its start, two slots at once...).
//!
//! A field that fails is moved to `extra`, with its reason (a message) in
//! `extra_reasons` under the same name; a record that cannot stand without
//! it is set aside whole, with its reason ([`set_aside`]). Nothing is lost in
//! silence.

use super::*;
use crate::schema::{Lim, TITLE, Ty, opt, req};

const STAMP: Ty = Ty::Text(Lim::No);
const AUTHOR: Ty = Ty::Enum(
    "author",
    &["person", "ai_approved", "connector", "migration", "app"],
);
const SAID_BY: Ty = Ty::Enum(
    "said-by",
    &[
        "person",
        "coach",
        "ai_approved",
        "connector",
        "migration",
        "app",
    ],
);
const CLOSE_REASON: Ty = Ty::Enum("close-reason", &["replaced", "closed", "conflict"]);
const ROLE_RANK: Ty = Ty::Int(Lim::Fixed(1.0), Lim::Set("limits.sessions_per_week_max"));

/// Fields every record carries (written by the core).
fn stored() -> Vec<Field> {
    vec![
        opt("person", Ty::Id),
        opt("created_at", STAMP),
        opt("created_by", AUTHOR),
        opt("updated_at", STAMP),
        opt("updated_by", AUTHOR),
        opt("deleted_at", STAMP),
        opt("deleted_by", AUTHOR),
        opt("extra", Ty::Json),
        opt("extra_reasons", Ty::Json),
    ]
}

fn fields_of(action: &str) -> Vec<Field> {
    find(action).map(|a| a.fields.clone()).unwrap_or_default()
}

/// The fields a stored record of this kind may have.
fn spec(kind: Kind, rec: &Map<String, Value>) -> Result<Vec<Field>, Msg> {
    let mut f = stored();
    match kind {
        Kind::Fact => {
            let id = rec
                .get("rubric")
                .and_then(Value::as_str)
                .unwrap_or_default();
            facts::rubric(id).ok_or_else(|| Msg::new("refused-field-value").text("value", id))?;
            f.extend(facts::common());
            f.extend([
                req("rubric", Ty::Id),
                opt("content", Ty::Json),
                opt("said_by", SAID_BY),
                opt("replaces", Ty::Id),
                opt("closed_at", STAMP),
                opt("close_reason", CLOSE_REASON),
            ]);
        }
        Kind::Planned => {
            f.extend(
                sessions::planned_fields(true)
                    .into_iter()
                    .filter(|x| !["day", "time"].contains(&x.name)),
            );
            f.extend([
                req("day_edits", Ty::Json),
                opt("time_edits", Ty::Json),
                opt(
                    "state",
                    Ty::Enum("planned-state", &["planned", "cancelled"]),
                ),
                opt("frozen", Ty::Bool),
                opt("on_demand", Ty::Bool),
                opt("settings_version", TITLE),
                opt("role_rank", ROLE_RANK),
            ]);
        }
        Kind::Done => f.extend(sessions::done_fields(false)),
        Kind::Checkin => f.extend(fields_of("checkin.record")),
        Kind::Condition => {
            f.extend(fields_of("condition.open"));
            f.push(opt("end", Ty::Date));
        }
        Kind::Revision => f.extend(fields_of("revision.add")),
        Kind::Cycle => f.extend(fields_of("cycle.add")),
        Kind::Message => f.extend(fields_of("message.add")),
    }
    Ok(f)
}

/// The result of the checks: the record to write, or why it is set aside.
pub enum Checked {
    Keep(Map<String, Value>),
    SetAside(Msg),
}

struct Moved<'a> {
    rec: &'a mut Map<String, Value>,
}

impl Moved<'_> {
    fn field(&mut self, name: &str, value: Value, why: Msg) {
        for (k, v) in [
            ("extra", value),
            (
                "extra_reasons",
                serde_json::to_value(why).unwrap_or_default(),
            ),
        ] {
            let slot = self.rec.entry(k).or_insert_with(|| json!({}));
            if !slot.is_object() {
                *slot = json!({});
            }
            slot[name] = v;
        }
    }
}

/// Check one record. `refs` says which records a reference may point to
/// (by default: the records already here).
pub fn check(
    x: &Exec,
    kind: Kind,
    id: &str,
    rec: &Map<String, Value>,
    refs: Option<&dyn Lookup>,
) -> Checked {
    let here = DocLookup(x.doc());
    let refs = refs.unwrap_or(&here);
    let fields = match spec(kind, rec) {
        Ok(f) => f,
        Err(m) => return Checked::SetAside(m),
    };
    let mut out = Map::new();
    let mut moved = vec![];
    for (k, v) in rec {
        if v.is_null() {
            continue;
        }
        match fields.iter().find(|f| f.name == k) {
            None => moved.push((
                k.clone(),
                v.clone(),
                Msg::new("refused-field-unknown").text("name", k),
            )),
            Some(f) => match schema::check(k, &f.ty, v, &x.settings, refs) {
                Ok(clean) => {
                    out.insert(k.clone(), clean);
                }
                Err(m) => moved.push((k.clone(), v.clone(), m)),
            },
        }
    }
    let mut m = Moved { rec: &mut out };
    for (k, v, why) in moved {
        m.field(&k, v, why);
    }
    let result = match kind {
        Kind::Fact => fact(x, &mut out),
        Kind::Planned => planned(x, &mut out),
        Kind::Done => {
            let r = sessions::done_impossible(x.doc(), x.today(), Some(id), &out);
            move_if(&mut out, r)
        }
        Kind::Checkin if date(&out, "date").is_some_and(|d| d > x.today()) => {
            Err(Msg::new("refused-checkin-in-future"))
        }
        Kind::Condition | Kind::Cycle => {
            let r = match (date(&out, "start"), date(&out, "end")) {
                (Some(s), Some(e)) if e < s => Err(("end", Msg::new("refused-end-before-start"))),
                _ => Ok(()),
            };
            move_if(&mut out, r)
        }
        _ => Ok(()),
    };
    if let Err(m) = result {
        return Checked::SetAside(m);
    }
    for f in fields.iter().filter(|f| f.required) {
        if !out.contains_key(f.name) {
            let why = out
                .get("extra_reasons")
                .and_then(|r| r.get(f.name))
                .and_then(|w| serde_json::from_value::<Msg>(w.clone()).ok())
                .unwrap_or_else(|| {
                    Msg::new("refused-field-missing")
                        .with_ref("field", &schema::field_label(f.name))
                });
            return Checked::SetAside(why);
        }
    }
    Checked::Keep(out)
}

/// Move the field an impossibility names; a required field cannot move: set aside.
fn move_if(out: &mut Map<String, Value>, r: Result<(), (&'static str, Msg)>) -> Result<(), Msg> {
    if let Err((field, why)) = r {
        if field == "day" || field == "date" {
            return Err(why);
        }
        if let Some(v) = out.remove(field) {
            Moved { rec: out }.field(field, v, why);
        }
    }
    Ok(())
}

fn fact(x: &Exec, out: &mut Map<String, Value>) -> Result<(), Msg> {
    let r = facts::rubric(out["rubric"].as_str().unwrap_or_default())
        .ok_or_else(|| Msg::new("refused-field-missing"))?;
    let content = out
        .remove("content")
        .and_then(|c| c.as_object().cloned())
        .unwrap_or_default();
    if facts::free(r) {
        out.insert("content".into(), Value::Object(content));
        return Ok(());
    }
    let mut clean = Map::new();
    let mut moved = vec![];
    for (k, v) in content {
        let name = format!("content.{k}");
        match r.fields.iter().find(|f| f.name == k) {
            None => moved.push((name, v, Msg::new("refused-field-unknown").text("name", &k))),
            Some(f) => match schema::check(&k, &f.ty, &v, &x.settings, &DocLookup(x.doc())) {
                Ok(c) => {
                    clean.insert(k, c);
                }
                Err(m) => moved.push((name, v, m)),
            },
        }
    }
    if let Err((field, why)) = facts::impossible(r, &clean, x.today())
        && let Some(v) = clean.remove(field)
    {
        moved.push((format!("content.{field}"), v, why));
    }
    for f in r.fields.iter().filter(|f| f.required) {
        if !clean.contains_key(f.name) {
            return Err(
                Msg::new("refused-field-missing").with_ref("field", &schema::field_label(f.name))
            );
        }
    }
    out.insert("content".into(), Value::Object(clean));
    let mut m = Moved { rec: out };
    for (k, v, why) in moved {
        m.field(&k, v, why);
    }
    Ok(())
}

/// A planned session: its day and time are kept as competing values; each must be valid.
fn planned(x: &Exec, out: &mut Map<String, Value>) -> Result<(), Msg> {
    for (field, ty) in [("day", Ty::Date), ("time", Ty::Time)] {
        let name = format!("{field}_edits");
        let Some(edits) = out.remove(&name).and_then(|e| e.as_object().cloned()) else {
            continue;
        };
        let mut good = Map::new();
        for (eid, e) in edits {
            if schema::check(field, &ty, &e["value"], &x.settings, &DocLookup(x.doc())).is_ok() {
                good.insert(eid, e);
            } else {
                let why =
                    Msg::new("refused-field-type").with_ref("field", &schema::field_label(field));
                Moved { rec: out }.field(&format!("{name}.{eid}"), e, why);
            }
        }
        if !good.is_empty() {
            out.insert(name, Value::Object(good));
        }
    }
    if let Some(c) = out.get("content").cloned()
        && let Err(why) = sessions::content_ok(&x.settings, &c)
    {
        out.remove("content");
        Moved { rec: out }.field("content", c, why);
    }
    Ok(())
}

/// Keep a record (or a setting) that failed the checks, with its reason.
pub fn set_aside(x: &mut Exec, kind: &str, id: &str, record: &Value, why: Msg) -> Result<(), Stop> {
    let key = x.new_id();
    let v = json!({"kind": kind, "id": id, "record": record, "reason": why, "at": x.ctx.stamp()});
    x.store.doc.set_simple(crate::doc::SET_ASIDE, &key, &v)?;
    Ok(())
}

/// Check and write one record; returns the reason when it was set aside.
pub fn write(
    x: &mut Exec,
    kind: Kind,
    id: &str,
    rec: &Map<String, Value>,
    refs: Option<&dyn Lookup>,
) -> Result<Option<Msg>, Stop> {
    if x.doc().exists(kind, id) {
        return Err(refuse("refused-id-exists"));
    }
    match check(x, kind, id, rec, refs) {
        Checked::Keep(mut r) => {
            r.insert("person".into(), json!(x.doc().person()));
            x.store.doc.restore_record(kind, id, &r)?;
            Ok(None)
        }
        Checked::SetAside(why) => {
            set_aside(
                x,
                kind.as_str(),
                id,
                &Value::Object(rec.clone()),
                why.clone(),
            )?;
            Ok(Some(why))
        }
    }
}

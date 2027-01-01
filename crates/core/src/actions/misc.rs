//! Questionnaires, conditions, plan log, cycles, messages, settings,
//! conflicts, deletion, devices.

use super::*;
use crate::schema::{CHECKIN, LONG_TEXT, Lim, SCORE, TITLE, Ty, opt, req};
use crate::settings::SettingsCatalog;

const KIND: Ty = Ty::Enum(
    "kind",
    &[
        "facts",
        "planned",
        "done",
        "checkins",
        "conditions",
        "revisions",
        "cycles",
        "messages",
    ],
);
const WORDING: Ty = Ty::Wording(Lim::Set("limits.title_chars"));
static ZONE_SCORE: &[Field] = &[
    opt("health", Ty::Ref(Kind::Fact)),
    opt("zone", Ty::Zone),
    req("score", SCORE),
];
static ZONE_SCORE_TY: Ty = Ty::Obj(ZONE_SCORE);
const APP: &[Author] = &[Author::App, Author::Migration];
/// Erasing for good, pairing and removing devices: the person only (an assistant
/// or the AI deletes, and what it deletes can be restored for some days).
const PERSON: &[Author] = &[Author::Person];
const HOUSEKEEPING: &[Author] = &[Author::Person, Author::App];
const DEVICES: &[Author] = &[Author::Person, Author::App, Author::Migration];

pub fn register(v: &mut Vec<ActionSpec>) {
    v.push(spec(
        "person.welcome",
        ActionKind::Write,
        vec![],
        &[],
        welcome,
    ));
    v.push(spec(
        "checkin.record",
        ActionKind::Write,
        vec![
            req("date", Ty::Date),
            opt(
                "kind",
                Ty::Enum(
                    "checkin-kind",
                    &[
                        "how_are_you",
                        "first_conversation",
                        "discovery",
                        "session_review",
                        "question",
                        "milestone",
                    ],
                ),
            ),
            opt("form", CHECKIN),
            opt("sleep", CHECKIN),
            opt("mood", CHECKIN),
            opt("fatigue", CHECKIN),
            opt("general_pain", SCORE),
            opt("word", LONG_TEXT),
            opt(
                "zones",
                Ty::List(&ZONE_SCORE_TY, Lim::Set("limits.list_items_max")),
            ),
            opt("title", WORDING),
            opt("questions", Ty::Json),
            opt("answers", Ty::Json),
            opt(
                "state",
                Ty::Enum("checkin-state", &["pending", "answered", "cancelled"]),
            ),
            opt("done", Ty::Ref(Kind::Done)),
            opt("extra", Ty::Json),
        ],
        &[],
        checkin_record,
    ));
    v.push(spec(
        "condition.open",
        ActionKind::Write,
        vec![
            req("name", TITLE),
            req("start", Ty::Date),
            opt("detail", LONG_TEXT),
        ],
        APP,
        condition_open,
    ));
    v.push(spec(
        "condition.close",
        ActionKind::Write,
        vec![req("id", Ty::Ref(Kind::Condition)), req("end", Ty::Date)],
        APP,
        condition_close,
    ));
    v.push(spec(
        "revision.add",
        ActionKind::Write,
        vec![
            req("reason", Ty::Wording(Lim::Set("limits.text_chars"))),
            opt("changes", Ty::Json),
            opt("raised", Ty::Bool),
            opt("by", TITLE),
        ],
        APP,
        simple_add_revision,
    ));
    v.push(spec(
        "cycle.add",
        ActionKind::Write,
        vec![
            req("kind", Ty::Enum("cycle-kind", &["cycle", "phase"])),
            req("title", WORDING),
            req("start", Ty::Date),
            req("end", Ty::Date),
            opt("text", Ty::Wording(Lim::Set("limits.text_chars"))),
            opt(
                "sort",
                Ty::Enum(
                    "cycle-sort",
                    &["warm_up", "progression", "taper", "recovery"],
                ),
            ),
        ],
        APP,
        simple_add_cycle,
    ));
    v.push(spec(
        "message.add",
        ActionKind::Write,
        vec![
            req("from", Ty::Enum("message-from", &["person", "coach"])),
            opt(
                "kind",
                Ty::Enum(
                    "message-kind",
                    &["message", "word", "analysis", "review", "proposal"],
                ),
            ),
            req("text", Ty::Wording(Lim::Set("limits.text_chars"))),
            opt("data", Ty::Json),
            opt("done", Ty::Ref(Kind::Done)),
            opt(
                "proposal_state",
                Ty::Enum(
                    "proposal-state",
                    &["pending", "accepted", "refused", "expired"],
                ),
            ),
            opt("answer", LONG_TEXT),
            opt("answered_at", TITLE),
        ],
        &[],
        simple_add_message,
    ));
    v.push(spec(
        "setting.set",
        ActionKind::Write,
        vec![req("key", Ty::Id), req("value", Ty::Json)],
        &[],
        setting_set,
    ));
    v.push(spec(
        "setting.reset",
        ActionKind::Write,
        vec![req("key", Ty::Id)],
        &[],
        setting_reset,
    ));
    v.push(spec(
        "conflict.keep_fact",
        ActionKind::Write,
        vec![req("keep", Ty::Ref(Kind::Fact))],
        &[],
        keep_fact,
    ));
    v.push(spec(
        "conflict.choose_value",
        ActionKind::Write,
        vec![
            req("planned", Ty::Ref(Kind::Planned)),
            req("field", Ty::Enum("mv-field", &["day", "time"])),
            req("value", Ty::Json),
        ],
        &[],
        choose_value,
    ));
    v.push(spec(
        "item.delete",
        ActionKind::Write,
        vec![req("kind", KIND), req("id", Ty::Id)],
        &[],
        item_delete,
    ));
    v.push(spec(
        "item.restore",
        ActionKind::Write,
        vec![req("kind", KIND), req("id", Ty::Id)],
        &[],
        item_restore,
    ));
    v.push(spec(
        "item.erase",
        ActionKind::Write,
        vec![req("kind", KIND), req("id", Ty::Id)],
        PERSON,
        item_erase,
    ));
    v.push(spec(
        "data.erase_due",
        ActionKind::Write,
        vec![],
        HOUSEKEEPING,
        erase_due,
    ));
    v.push(spec(
        "device.register",
        ActionKind::Write,
        vec![req("device", TITLE), opt("name", TITLE)],
        DEVICES,
        device_register,
    ));
    v.push(spec(
        "device.remove",
        ActionKind::Write,
        vec![req("device", TITLE)],
        PERSON,
        device_remove,
    ));
}

fn welcome(x: &mut Exec, _: &Map<String, Value>) -> Result<Value, Stop> {
    x.notice_once("notice-not-medical", Msg::new("notice-not-medical"))?;
    x.notice_once("notice-noting-optional", Msg::new("notice-noting-optional"))?;
    Ok(Value::Null)
}

fn checkin_record(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    if date(a, "date").is_some_and(|d| d > x.today()) {
        return Err(refuse("refused-checkin-in-future"));
    }
    let alert = x.settings.f64("checkin.pain_alert_from");
    let high = a
        .get("general_pain")
        .and_then(Value::as_f64)
        .is_some_and(|p| p >= alert)
        || a.get("zones")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .any(|z| z["score"].as_f64().is_some_and(|p| p >= alert));
    x.gate()?;
    if high {
        x.notice_once("notice-consult", Msg::new("notice-consult"))?;
    }
    let mut f = a.clone();
    f.entry("kind").or_insert(json!("how_are_you"));
    let id = x.new_id();
    x.create(Kind::Checkin, &id, &f)?;
    Ok(json!({ "id": id }))
}

fn add(x: &mut Exec, kind: Kind, a: &Map<String, Value>) -> Result<Value, Stop> {
    x.gate()?;
    let id = x.new_id();
    x.create(kind, &id, a)?;
    Ok(json!({ "id": id }))
}

fn condition_open(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    add(x, Kind::Condition, a)
}

fn condition_close(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let id = s(a, "id").unwrap_or_default().to_string();
    let c = x.need(Kind::Condition, &id)?;
    if let (Some(st), Some(en)) = (c.get("start").and_then(date_of), date(a, "end"))
        && en < st
    {
        return Err(refuse("refused-end-before-start"));
    }
    x.gate()?;
    x.update(Kind::Condition, &id, &without(a, &["id"]))?;
    Ok(json!({ "id": id }))
}

fn simple_add_revision(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    add(x, Kind::Revision, a)
}

fn simple_add_cycle(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    if let (Some(st), Some(en)) = (date(a, "start"), date(a, "end"))
        && en < st
    {
        return Err(refuse("refused-end-before-start"));
    }
    add(x, Kind::Cycle, a)
}

fn simple_add_message(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    add(x, Kind::Message, a)
}

/// A setting only the person may change (see the catalogue).
fn person_only(x: &Exec, key: &str) -> Result<(), Stop> {
    let only = SettingsCatalog::shipped()
        .find(key)
        .is_some_and(|s| s.person_only);
    if only && x.ctx.author != Author::Person {
        return Err(Stop::Refused(
            Msg::new("refused-author").with_ref("action", "action-setting-set"),
        ));
    }
    Ok(())
}

fn setting_set(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let key = s(a, "key").unwrap_or_default().to_string();
    let v = a.get("value").cloned().unwrap_or_default();
    person_only(x, &key)?;
    let warnings = SettingsCatalog::shipped()
        .check(&key, &v)
        .map_err(Stop::Refused)?;
    for (i, w) in warnings.into_iter().enumerate() {
        let k = if w.id == "warn-setting-safety" {
            "setting-safety".to_string()
        } else {
            format!("setting-outside-advised-{i}")
        };
        x.warn(&k, w);
    }
    x.gate()?;
    x.store.doc.set_simple(
        crate::doc::SETTINGS,
        &key,
        &json!({"value": v, "at": x.ctx.stamp(), "by": x.ctx.author.as_str()}),
    )?;
    Ok(json!({ "key": key, "value": v }))
}

fn setting_reset(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let key = s(a, "key").unwrap_or_default().to_string();
    person_only(x, &key)?;
    if SettingsCatalog::shipped().find(&key).is_none() {
        return Err(Stop::Refused(
            Msg::new("refused-setting-unknown").text("key", &key),
        ));
    }
    x.gate()?;
    x.store
        .doc
        .set_simple(crate::doc::SETTINGS, &key, &Value::Null)?;
    Ok(json!({ "key": key }))
}

fn keep_fact(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let keep = s(a, "keep").unwrap_or_default().to_string();
    let list = crate::conflicts::list(x.doc());
    let Some(c) = list.iter().find(|c| {
        c["kind"] == "fact"
            && c["candidates"]
                .as_array()
                .is_some_and(|v| v.iter().any(|i| i == keep.as_str()))
    }) else {
        return Err(refuse("refused-no-conflict"));
    };
    let others: Vec<String> = c["candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| i.as_str())
        .filter(|i| *i != keep)
        .map(String::from)
        .collect();
    x.gate()?;
    for o in &others {
        let mut f = Map::new();
        f.insert("closed_at".into(), json!(x.ctx.stamp()));
        f.insert("close_reason".into(), json!("conflict"));
        x.update(Kind::Fact, o, &f)?;
    }
    Ok(json!({ "kept": keep, "closed": others }))
}

fn choose_value(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let id = s(a, "planned").unwrap_or_default().to_string();
    let field = s(a, "field").unwrap_or_default().to_string();
    let v = a.get("value").cloned().unwrap_or_default();
    let ty = if field == "day" { Ty::Date } else { Ty::Time };
    if !v.is_null() {
        schema::check(&field, &ty, &v, &x.settings, &DocLookup(x.doc())).map_err(Stop::Refused)?;
    }
    if field == "day" && date_of(&v).is_some_and(|d| d < x.today()) {
        let heads = x.doc().mv_heads(Kind::Planned, &id, &field);
        // Keeping one of the competing values is always possible; a new past day is not.
        if !heads.iter().any(|h| h.1 == v) {
            return Err(refuse("refused-day-in-past"));
        }
    }
    x.gate()?;
    let eid = x.new_id();
    let Store { doc, .. } = &mut *x.store;
    doc.mv_resolve(Kind::Planned, &id, &field, &v, x.ctx, eid)?;
    Ok(json!({ "planned": id, field: v }))
}

fn kind_of(a: &Map<String, Value>) -> Kind {
    s(a, "kind").and_then(Kind::parse).unwrap_or(Kind::Fact)
}

fn item_delete(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let (k, id) = (kind_of(a), s(a, "id").unwrap_or_default().to_string());
    x.need(k, &id)?;
    x.gate()?;
    let mut f = Map::new();
    f.insert("deleted_at".into(), json!(x.ctx.stamp()));
    f.insert("deleted_by".into(), json!(x.ctx.author.as_str()));
    x.update(k, &id, &f)?;
    Ok(json!({ "id": id, "erase_after_days": x.settings.i64("data.erase_after_days") }))
}

fn item_restore(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let (k, id) = (kind_of(a), s(a, "id").unwrap_or_default().to_string());
    if !x.doc().exists(k, &id) {
        return Err(Stop::Refused(Msg::new("refused-not-found").text("id", &id)));
    }
    if x.doc().live(k, &id) {
        return Err(refuse("refused-not-deleted"));
    }
    x.gate()?;
    let mut f = Map::new();
    f.insert("deleted_at".into(), Value::Null);
    f.insert("deleted_by".into(), Value::Null);
    x.update(k, &id, &f)?;
    Ok(json!({ "id": id }))
}

/// Remove records for real and ask every device to drop them from history.
pub(crate) fn erase_now(x: &mut Exec, k: Kind, id: &str) -> Result<Vec<String>, Stop> {
    let ids = if k == Kind::Fact {
        crate::purge::fact_chain(x.doc(), id)
    } else {
        vec![id.to_string()]
    };
    crate::purge::erase(x.store, x.ctx, k, &ids)?;
    Ok(ids)
}

fn item_erase(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let (k, id) = (kind_of(a), s(a, "id").unwrap_or_default().to_string());
    if !x.doc().exists(k, &id) {
        return Err(Stop::Refused(Msg::new("refused-not-found").text("id", &id)));
    }
    x.warn("erase-final", Msg::new("warn-erase-final"));
    x.gate()?;
    x.notice_once("notice-given-copies", Msg::new("notice-given-copies"))?;
    let ids = erase_now(x, k, &id)?;
    Ok(json!({ "erased": ids }))
}

/// Erase for good what was deleted long enough ago. The days count from when THIS
/// device first saw the deletion (its housekeeping), so a clock that is wrong on
/// some device never shortens them; a date in the future is never due.
fn erase_due(x: &mut Exec, _: &Map<String, Value>) -> Result<Value, Stop> {
    let now = x.ctx.now;
    let limit = now - chrono::Duration::days(x.settings.i64("data.erase_after_days"));
    let parse = |t: &str| chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M:%S").ok();
    let mut deleted: Vec<(Kind, String, Option<chrono::NaiveDateTime>)> = vec![];
    for k in Kind::ALL {
        x.doc().each_field(k, "deleted_at", |id, v| {
            if let Some(t) = v.as_ref().and_then(Value::as_str) {
                deleted.push((k, id.to_string(), parse(t)));
            }
        });
    }
    let seen = &mut x.store.local.deleted_seen;
    let key = |k: Kind, id: &str| format!("{}/{id}", k.as_str());
    let keys: Vec<String> = deleted.iter().map(|(k, id, _)| key(*k, id)).collect();
    seen.retain(|k, _| keys.contains(k));
    let mut due: Vec<(Kind, String)> = vec![];
    for (k, id, at) in deleted {
        let first = seen.entry(key(k, &id)).or_insert_with(|| x.ctx.stamp());
        let first = parse(first);
        let ok = |t: Option<chrono::NaiveDateTime>| t.is_some_and(|t| t <= limit && t <= now);
        if ok(first) && ok(at) {
            due.push((k, id));
        }
    }
    x.store.save_local()?;
    x.gate()?;
    let mut erased = vec![];
    for (k, id) in due {
        if x.doc().exists(k, &id) {
            erased.extend(erase_now(x, k, &id)?);
        }
    }
    Ok(json!({ "erased": erased }))
}

fn device_register(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let d = s(a, "device").unwrap_or_default().to_string();
    x.gate()?;
    let v =
        json!({"name": a.get("name").cloned().unwrap_or(Value::Null), "added_at": x.ctx.stamp()});
    x.store.doc.set_simple(crate::doc::DEVICES, &d, &v)?;
    Ok(json!({ "device": d }))
}

fn device_remove(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let d = s(a, "device").unwrap_or_default().to_string();
    let active = x.store.active_devices();
    if !active.contains(&d) {
        return Err(Stop::Refused(Msg::new("refused-not-found").text("id", &d)));
    }
    if active.len() == 1 {
        return Err(refuse("refused-last-device"));
    }
    x.gate()?;
    let mut v = x
        .store
        .doc
        .simple_root(crate::doc::DEVICES)
        .get(&d)
        .cloned()
        .unwrap_or(json!({}));
    v["removed_at"] = json!(x.ctx.stamp());
    x.store.doc.set_simple(crate::doc::DEVICES, &d, &v)?;
    Ok(json!({ "device": d }))
}

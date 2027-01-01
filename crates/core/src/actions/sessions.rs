//! Planned sessions and done sessions.

use super::*;
use crate::checks::SessionChange;
use crate::schema::{LONG_TEXT, Lim, MINUTES, SCORE, TITLE, Ty, opt, req};
use crate::settings::Resolved;

pub const PLACE: Ty = Ty::Enum("place", &["outdoor", "indoor"]);
pub const ROLE: Ty = Ty::Enum(
    "role",
    &[
        "long",
        "key",
        "easy",
        "alternating",
        "race",
        "strength",
        "recovery",
        "other",
    ],
);
pub const KEY_KIND: Ty = Ty::Enum("key-kind", &["short", "hills", "long", "specific"]);
pub const CAUSE: Ty = Ty::Enum("cause", &["fatigue", "time", "health", "unexpected"]);
const WORDING: Ty = Ty::Wording(Lim::Set("limits.title_chars"));
const REASON: Ty = Ty::Wording(Lim::Set("limits.text_chars"));
const TEMP: Ty = Ty::Num(
    Lim::Set("limits.weather_temp_min_c"),
    Lim::Set("limits.weather_temp_max_c"),
);
const SPEED: Ty = Ty::Num(Lim::Fixed(0.0), Lim::Set("limits.weather_wind_max_kmh"));

static WEATHER: &[Field] = &[
    opt("temperature_c", TEMP),
    opt("feels_like_c", TEMP),
    opt("feels_like_end_c", TEMP),
    opt(
        "rain_mm",
        Ty::Num(Lim::Fixed(0.0), Lim::Set("limits.weather_rain_max_mm")),
    ),
    opt("wind_kmh", SPEED),
    opt("gusts_kmh", SPEED),
    opt("sky", TITLE),
    opt("night", Ty::Bool),
    opt("at", Ty::Time),
    opt("place", TITLE),
];

pub fn planned_fields(all_optional: bool) -> Vec<Field> {
    let mut f = vec![
        req("day", Ty::Date),
        opt("time", Ty::Time),
        opt(
            "position",
            Ty::Int(Lim::Fixed(0.0), Lim::Set("limits.sessions_per_day_max")),
        ),
        opt("activity", Ty::Activity),
        opt("title", WORDING),
        opt("reason", REASON),
        opt("minutes", MINUTES),
        opt("difficulty", SCORE),
        opt("place", PLACE),
        opt("content", Ty::Json),
        opt("optional", Ty::Bool),
        opt("role", ROLE),
        opt(
            "role_rank",
            Ty::Int(Lim::Fixed(1.0), Lim::Set("limits.sessions_per_week_max")),
        ),
        opt("key_kind", KEY_KIND),
        opt("extra", Ty::Json),
    ];
    if all_optional {
        for x in f.iter_mut() {
            x.required = false;
        }
    }
    f
}

pub fn done_fields(all_optional: bool) -> Vec<Field> {
    let mut f = vec![
        opt("planned", Ty::Ref(Kind::Planned)),
        req("day", Ty::Date),
        opt("done", Ty::Bool),
        opt("activity", Ty::Activity),
        opt("title", WORDING),
        opt("minutes", MINUTES),
        opt("difficulty", SCORE),
        opt("pleasure", SCORE),
        opt("not_representative", Ty::Bool),
        opt("cause", CAUSE),
        opt("remark", LONG_TEXT),
        opt("measures", Ty::Json),
        opt("detail", Ty::Json),
        opt("watch_activity", TITLE),
        opt("weather", Ty::Obj(WEATHER)),
        opt("extra", Ty::Json),
    ];
    if all_optional {
        for x in f.iter_mut() {
            x.required = false;
        }
    }
    f
}

pub fn register(v: &mut Vec<ActionSpec>) {
    v.push(spec(
        "planned.add",
        ActionKind::Write,
        planned_fields(false),
        &[],
        planned_add,
    ));
    let mut edit = vec![req("id", Ty::Ref(Kind::Planned))];
    edit.extend(planned_fields(true));
    v.push(spec(
        "planned.change",
        ActionKind::Write,
        edit,
        &[],
        planned_change,
    ));
    v.push(spec(
        "planned.cancel",
        ActionKind::Write,
        vec![req("id", Ty::Ref(Kind::Planned))],
        &[],
        planned_cancel,
    ));
    v.push(spec(
        "planned.uncancel",
        ActionKind::Write,
        vec![req("id", Ty::Ref(Kind::Planned))],
        &[],
        planned_uncancel,
    ));
    v.push(spec(
        "done.record",
        ActionKind::Write,
        done_fields(false),
        &[],
        done_record,
    ));
    let mut edit = vec![req("id", Ty::Ref(Kind::Done))];
    edit.extend(done_fields(true));
    v.push(spec(
        "done.change",
        ActionKind::Write,
        edit,
        &[],
        done_change,
    ));
}

/// Check a session tree: at most N elements, at most D levels.
pub fn content_ok(settings: &Resolved, c: &Value) -> Result<(), Msg> {
    fn walk(v: &Value, depth: usize, count: &mut usize, max_depth: usize) -> Result<(), Msg> {
        let steps = match v.get("steps") {
            None | Some(Value::Null) => return Ok(()),
            Some(Value::Array(a)) => a,
            Some(_) => return Err(Msg::new("refused-content-shape")),
        };
        if depth > max_depth {
            return Err(Msg::new("refused-content-too-deep"));
        }
        for st in steps {
            if !st.is_object() {
                return Err(Msg::new("refused-content-shape"));
            }
            *count += 1;
            walk(st, depth + 1, count, max_depth)?;
        }
        Ok(())
    }
    if c.is_null() {
        return Ok(());
    }
    if !c.is_object() {
        return Err(Msg::new("refused-content-shape"));
    }
    let mut n = 0;
    walk(c, 1, &mut n, settings.usize("limits.content_depth_max"))?;
    if n > settings.usize("limits.content_items_max") {
        return Err(Msg::new("refused-content-too-long")
            .num("max", settings.f64("limits.content_items_max")));
    }
    Ok(())
}

fn check_content(x: &Exec, c: &Value) -> Result<(), Stop> {
    content_ok(&x.settings, c).map_err(Stop::Refused)
}

/// Impossible: a past day; two sessions at the same time on the same day.
fn check_slot(
    x: &Exec,
    id: Option<&str>,
    day: &str,
    time: Option<&str>,
    day_changed: bool,
) -> Result<(), Stop> {
    if day_changed && date_of(&json!(day)).is_some_and(|d| d < x.today()) {
        return Err(refuse("refused-day-in-past"));
    }
    let Some(time) = time else { return Ok(()) };
    let doc = x.doc();
    let (day, time) = (json!(day), json!(time));
    let mut clash = false;
    doc.each_field(Kind::Planned, "state", |other, state| {
        if clash
            || Some(other) == id
            || state.as_ref().is_some_and(|s| s == "cancelled")
            || !doc.live(Kind::Planned, other)
        {
            return;
        }
        let same = |f: &str, v: &Value| {
            doc.mv_heads(Kind::Planned, other, f)
                .iter()
                .any(|h| h.1 == *v)
        };
        clash = same("time", &time) && same("day", &day);
    });
    if clash {
        return Err(refuse("refused-same-time"));
    }
    Ok(())
}

fn planned_add(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let day = s(a, "day").unwrap_or_default().to_string();
    check_slot(x, None, &day, s(a, "time"), true)?;
    check_content(x, a.get("content").unwrap_or(&Value::Null))?;
    let mut f = a.clone();
    f.insert("state".into(), json!("planned"));
    // A session added by someone (not the plan) is the person's decision: frozen, on demand.
    let by_plan = x.ctx.author == Author::App;
    f.insert("frozen".into(), json!(!by_plan));
    f.insert("on_demand".into(), json!(!by_plan));
    f.insert("settings_version".into(), json!(x.settings.version()));
    let w = x.checks().session_change(
        x.doc(),
        &SessionChange {
            id: None,
            session: &Value::Object(f.clone()),
        },
    );
    x.warn_all(w);
    x.gate()?;
    let id = x.new_id();
    x.create(Kind::Planned, &id, &f)?;
    Ok(json!({ "id": id }))
}

fn planned_change(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let id = s(a, "id").unwrap_or_default().to_string();
    let old = x.need(Kind::Planned, &id)?;
    let changes = without(a, &["id"]);
    let mut after = old.clone();
    for (k, v) in &changes {
        after[k] = v.clone();
    }
    let day = after["day"].as_str().map(String::from).unwrap_or_default();
    let day_changed = changes.contains_key("day") && old["day"] != after["day"];
    if day.is_empty() {
        // Two different days are still competing: choose one first.
        return Err(refuse("refused-resolve-conflict-first"));
    }
    check_slot(x, Some(&id), &day, after["time"].as_str(), day_changed)?;
    if let Some(c) = changes.get("content") {
        check_content(x, c)?;
    }
    let w = x.checks().session_change(
        x.doc(),
        &SessionChange {
            id: Some(&id),
            session: &after,
        },
    );
    x.warn_all(w);
    x.gate()?;
    let mut f = changes;
    if x.ctx.author != Author::App {
        f.insert("frozen".into(), json!(true));
    }
    x.update(Kind::Planned, &id, &f)?;
    Ok(json!({ "id": id }))
}

fn set_state(x: &mut Exec, a: &Map<String, Value>, state: &str) -> Result<Value, Stop> {
    let id = s(a, "id").unwrap_or_default().to_string();
    x.need(Kind::Planned, &id)?;
    x.gate()?;
    let mut f = Map::new();
    f.insert("state".into(), json!(state));
    if x.ctx.author != Author::App {
        f.insert("frozen".into(), json!(true));
    }
    x.update(Kind::Planned, &id, &f)?;
    Ok(json!({ "id": id }))
}

fn planned_cancel(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    set_state(x, a, "cancelled")
}

fn planned_uncancel(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    set_state(x, a, "planned")
}

/// What a done session cannot be: the field concerned and why. The same check
/// guards the actions and the records that arrive whole (import, migration).
pub fn done_impossible(
    doc: &PersonDoc,
    today: chrono::NaiveDate,
    id: Option<&str>,
    r: &Map<String, Value>,
) -> Result<(), (&'static str, Msg)> {
    if r.get("day").and_then(date_of).is_some_and(|d| d > today) {
        return Err(("day", Msg::new("refused-done-in-future")));
    }
    if r.get("cause").is_some_and(|c| !c.is_null())
        && r.get("done").and_then(Value::as_bool) != Some(false)
    {
        return Err(("cause", Msg::new("refused-cause-when-done")));
    }
    // Only the two fields that must stay unique are read.
    for (field, msg) in [
        ("planned", "refused-planned-already-noted"),
        ("watch_activity", "refused-watch-activity-already-noted"),
    ] {
        let Some(value) = r.get(field).and_then(Value::as_str) else {
            continue;
        };
        let mut clash = false;
        doc.each_field(Kind::Done, field, |other, v| {
            clash |= Some(other) != id
                && v.as_ref().and_then(Value::as_str) == Some(value)
                && doc.live(Kind::Done, other);
        });
        if clash {
            return Err((field, Msg::new(msg)));
        }
    }
    Ok(())
}

/// Checks shared by record and change.
fn check_done(x: &mut Exec, id: Option<&str>, r: &Map<String, Value>) -> Result<(), Stop> {
    let today = x.today();
    done_impossible(x.doc(), today, id, r).map_err(|(_, m)| Stop::Refused(m))?;
    // Noting is offered for this week and the previous ones in the window; older: one warning.
    if let Some(d) = r.get("day").and_then(date_of) {
        use chrono::Datelike;
        let monday = today - chrono::Duration::days(today.weekday().num_days_from_monday() as i64);
        let first = monday - chrono::Duration::weeks(x.settings.i64("done.notable_previous_weeks"));
        if d < first {
            x.warn("done-old", Msg::new("warn-done-old").date("day", d));
        }
    }
    Ok(())
}

fn done_record(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let mut f = a.clone();
    f.entry("done").or_insert(json!(true));
    if let Some(p) = s(a, "planned") {
        let pl = x.need(Kind::Planned, p)?;
        if !f.contains_key("activity")
            && let Some(act) = pl.get("activity").filter(|v| !v.is_null())
        {
            f.insert("activity".into(), act.clone());
        }
    }
    check_done(x, None, &f)?;
    x.gate()?;
    let id = x.new_id();
    x.create(Kind::Done, &id, &f)?;
    Ok(json!({ "id": id }))
}

fn done_change(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let id = s(a, "id").unwrap_or_default().to_string();
    let old = x.need(Kind::Done, &id)?;
    let changes = without(a, &["id"]);
    let mut after = old.as_object().cloned().unwrap_or_default();
    for (k, v) in &changes {
        if v.is_null() {
            after.remove(k);
        } else {
            after.insert(k.clone(), v.clone());
        }
    }
    check_done(x, Some(&id), &after)?;
    x.gate()?;
    x.update(Kind::Done, &id, &changes)?;
    Ok(json!({ "id": id }))
}

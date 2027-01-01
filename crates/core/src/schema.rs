//! Field descriptions. Every action declares its fields with these types;
//! the same description validates requests and tells screens, the AI and
//! the connector what an action accepts.

use crate::catalog::Catalog;
use crate::doc::Kind;
use crate::msg::Msg;
use crate::settings::Resolved;
use chrono::{NaiveDate, NaiveTime};
use serde_json::{Map, Value, json};

/// Scales fixed by the data format (not settings: changing them would change the meaning of stored data).
pub const SCORE_MAX: f64 = 10.0; // fixed: difficulty, pleasure and pain are noted 0-10
pub const CHECKIN_MIN: f64 = 1.0;
pub const CHECKIN_MAX: f64 = 5.0; // fixed: form, sleep and mood are noted 1-5
pub const DAYS_IN_WEEK: f64 = 7.0; // fixed: calendar
pub const LATITUDE_MAX: f64 = 90.0; // fixed: geography
pub const LONGITUDE_MAX: f64 = 180.0; // fixed: geography
/// Bytes of the settings fingerprint (12 hex characters).
pub const VERSION_BYTES: usize = 6; // fixed: length of an identifier, not a setting

/// A bound: none, a setting, or a fixed scale of the data format.
#[derive(Clone, Copy, Debug)]
pub enum Lim {
    No,
    Set(&'static str),
    Fixed(f64),
}

impl Lim {
    pub fn value(&self, s: &Resolved) -> Option<f64> {
        match self {
            Lim::No => None,
            Lim::Set(k) => Some(s.f64(k)),
            Lim::Fixed(x) => Some(*x),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Ty {
    Int(Lim, Lim),
    Num(Lim, Lim),
    /// Text written by a person, with a maximal length in characters.
    Text(Lim),
    Bool,
    /// `YYYY-MM-DD`
    Date,
    /// `HH:MM`
    Time,
    /// One identifier among a closed list; words come from `enum-<name>-<value>`.
    Enum(&'static str, &'static [&'static str]),
    Activity,
    Zone,
    /// Identifier of an existing record.
    Ref(Kind),
    /// Identifier of a record of any kind, or of a setting.
    Id,
    List(&'static Ty, Lim),
    Obj(&'static [Field]),
    /// Free structured value, checked by the action itself.
    Json,
    /// Either text written by a person, or a message `{"msg": {"id": .., "args": ..}}` written by the plan.
    Wording(Lim),
}

#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub name: &'static str,
    pub ty: Ty,
    pub required: bool,
}

pub const fn opt(name: &'static str, ty: Ty) -> Field {
    Field {
        name,
        ty,
        required: false,
    }
}
pub const fn req(name: &'static str, ty: Ty) -> Field {
    Field {
        name,
        ty,
        required: true,
    }
}

pub const SCORE: Ty = Ty::Int(Lim::Fixed(0.0), Lim::Fixed(SCORE_MAX));
pub const CHECKIN: Ty = Ty::Int(Lim::Fixed(CHECKIN_MIN), Lim::Fixed(CHECKIN_MAX));
pub const WEEKDAY: Ty = Ty::Int(Lim::Fixed(1.0), Lim::Fixed(DAYS_IN_WEEK));
pub const TITLE: Ty = Ty::Text(Lim::Set("limits.title_chars"));
pub const LONG_TEXT: Ty = Ty::Text(Lim::Set("limits.text_chars"));
pub const MINUTES: Ty = Ty::Int(Lim::Fixed(1.0), Lim::Set("limits.session_minutes_max"));

/// Context needed to check references.
pub trait Lookup {
    fn exists(&self, kind: Kind, id: &str) -> bool;
}

fn refuse(id: &str, field: &str) -> Msg {
    Msg::new(id).with_ref("field", &field_label(field))
}

pub fn field_label(name: &str) -> String {
    format!("field-{}", name.replace('_', "-"))
}

/// Validate request fields. Unknown fields, wrong types and values outside
/// the possible range are impossible: refused with a message.
pub fn validate(
    fields: &[Field],
    args: &Map<String, Value>,
    s: &Resolved,
    l: &dyn Lookup,
) -> Result<Map<String, Value>, Msg> {
    for k in args.keys() {
        if !fields.iter().any(|f| f.name == k) {
            return Err(Msg::new("refused-field-unknown").text("name", k));
        }
    }
    let mut out = Map::new();
    for f in fields {
        match args.get(f.name) {
            None | Some(Value::Null) => {
                if f.required {
                    return Err(refuse("refused-field-missing", f.name));
                }
                if args.contains_key(f.name) {
                    // Explicit null: clear the field.
                    out.insert(f.name.into(), Value::Null);
                }
            }
            Some(v) => {
                out.insert(f.name.into(), check(f.name, &f.ty, v, s, l)?);
            }
        }
    }
    Ok(out)
}

fn range(name: &str, x: f64, lo: &Lim, hi: &Lim, s: &Resolved) -> Result<(), Msg> {
    let (lo, hi) = (lo.value(s), hi.value(s));
    if lo.is_some_and(|m| x < m) || hi.is_some_and(|m| x > m) {
        let mut m = refuse("refused-field-range", name);
        if let Some(lo) = lo {
            m = m.num("min", lo);
        }
        if let Some(hi) = hi {
            m = m.num("max", hi);
        }
        return Err(m);
    }
    Ok(())
}

fn text_len(name: &str, t: &str, max: &Lim, s: &Resolved) -> Result<(), Msg> {
    if let Some(m) = max.value(s)
        && t.chars().count() as f64 > m
    {
        return Err(refuse("refused-field-too-long", name).num("max", m));
    }
    Ok(())
}

pub fn check(name: &str, ty: &Ty, v: &Value, s: &Resolved, l: &dyn Lookup) -> Result<Value, Msg> {
    let bad = || refuse("refused-field-type", name);
    match ty {
        Ty::Int(lo, hi) => {
            let x = v
                .as_i64()
                .or_else(|| v.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64))
                .ok_or_else(bad)?;
            range(name, x as f64, lo, hi, s)?;
            Ok(json!(x))
        }
        Ty::Num(lo, hi) => {
            let x = v.as_f64().ok_or_else(bad)?;
            range(name, x, lo, hi, s)?;
            Ok(v.clone())
        }
        Ty::Text(max) => {
            let t = v.as_str().ok_or_else(bad)?;
            text_len(name, t, max, s)?;
            Ok(v.clone())
        }
        Ty::Bool => v.as_bool().map(Value::Bool).ok_or_else(bad),
        Ty::Date => {
            let t = v.as_str().ok_or_else(bad)?;
            NaiveDate::parse_from_str(t, "%Y-%m-%d").map_err(|_| bad())?;
            Ok(v.clone())
        }
        Ty::Time => {
            let t = v.as_str().ok_or_else(bad)?;
            NaiveTime::parse_from_str(t, "%H:%M").map_err(|_| bad())?;
            Ok(v.clone())
        }
        Ty::Enum(_, values) => {
            let t = v.as_str().ok_or_else(bad)?;
            if values.contains(&t) {
                Ok(v.clone())
            } else {
                Err(refuse("refused-field-value", name).text("value", t))
            }
        }
        Ty::Activity => {
            let t = v.as_str().ok_or_else(bad)?;
            if Catalog::get().is_activity(t) {
                Ok(v.clone())
            } else {
                Err(refuse("refused-field-value", name).text("value", t))
            }
        }
        Ty::Zone => {
            let t = v.as_str().ok_or_else(bad)?;
            if Catalog::get().is_zone(t) {
                Ok(v.clone())
            } else {
                Err(refuse("refused-field-value", name).text("value", t))
            }
        }
        Ty::Ref(kind) => {
            let t = v.as_str().ok_or_else(bad)?;
            if l.exists(*kind, t) {
                Ok(v.clone())
            } else {
                Err(refuse("refused-not-found", name).text("id", t))
            }
        }
        Ty::Id => v.as_str().map(|_| v.clone()).ok_or_else(bad),
        Ty::List(inner, max) => {
            let a = v.as_array().ok_or_else(bad)?;
            if let Some(m) = max.value(s)
                && a.len() as f64 > m
            {
                return Err(refuse("refused-field-too-many", name).num("max", m));
            }
            a.iter()
                .map(|x| check(name, inner, x, s, l))
                .collect::<Result<Vec<_>, _>>()
                .map(Value::Array)
        }
        Ty::Obj(fields) => {
            let o = v.as_object().ok_or_else(bad)?;
            validate(fields, o, s, l).map(Value::Object)
        }
        Ty::Json => Ok(v.clone()),
        Ty::Wording(max) => match v {
            Value::String(t) => {
                text_len(name, t, max, s)?;
                Ok(json!({ "text": t }))
            }
            Value::Object(o) if o.len() == 1 && o.get("text").is_some_and(Value::is_string) => {
                text_len(name, o["text"].as_str().unwrap_or_default(), max, s)?;
                Ok(v.clone())
            }
            Value::Object(o)
                if o.len() == 1
                    && o.get("msg")
                        .is_some_and(|m| serde_json::from_value::<Msg>(m.clone()).is_ok()) =>
            {
                Ok(v.clone())
            }
            _ => Err(bad()),
        },
    }
}

/// Self-description of a field, with bounds resolved from the settings.
pub fn describe(f: &Field, s: &Resolved) -> Value {
    let mut d = describe_ty(&f.ty, s);
    d["name"] = json!(f.name);
    d["label"] = json!(field_label(f.name));
    d["required"] = json!(f.required);
    d
}

fn bounds(d: &mut Value, lo: &Lim, hi: &Lim, s: &Resolved) {
    if let Some(x) = lo.value(s) {
        d["min"] = json!(x);
    }
    if let Some(x) = hi.value(s) {
        d["max"] = json!(x);
    }
}

fn describe_ty(ty: &Ty, s: &Resolved) -> Value {
    match ty {
        Ty::Int(lo, hi) => {
            let mut d = json!({"type": "integer"});
            bounds(&mut d, lo, hi, s);
            d
        }
        Ty::Num(lo, hi) => {
            let mut d = json!({"type": "number"});
            bounds(&mut d, lo, hi, s);
            d
        }
        Ty::Text(max) => {
            let mut d = json!({"type": "text"});
            if let Some(m) = max.value(s) {
                d["max_chars"] = json!(m);
            }
            d
        }
        Ty::Wording(max) => {
            let mut d = json!({"type": "wording"});
            if let Some(m) = max.value(s) {
                d["max_chars"] = json!(m);
            }
            d
        }
        Ty::Bool => json!({"type": "bool"}),
        Ty::Date => json!({"type": "date", "format": "YYYY-MM-DD"}),
        Ty::Time => json!({"type": "time", "format": "HH:MM"}),
        Ty::Enum(name, values) => json!({"type": "enum", "values": values,
            "value_labels": values.iter().map(|v| format!("enum-{name}-{}", v.replace('_', "-"))).collect::<Vec<_>>()}),
        Ty::Activity => {
            let ids: Vec<&Value> = Catalog::get().activities.iter().map(|a| &a["id"]).collect();
            json!({"type": "enum", "values": ids, "value_labels": ids.iter().map(|i| format!("activity-{}", i.as_str().unwrap_or_default())).collect::<Vec<_>>()})
        }
        Ty::Zone => {
            let z = &Catalog::get().zones;
            json!({"type": "enum", "values": z, "value_labels": z.iter().map(|i| format!("zone-{i}")).collect::<Vec<_>>()})
        }
        Ty::Ref(k) => json!({"type": "id", "of": k.as_str()}),
        Ty::Id => json!({"type": "id"}),
        Ty::List(inner, max) => {
            let mut d = json!({"type": "list", "items": describe_ty(inner, s)});
            if let Some(m) = max.value(s) {
                d["max_items"] = json!(m);
            }
            d
        }
        Ty::Obj(fields) => {
            json!({"type": "object", "fields": fields.iter().map(|f| describe(f, s)).collect::<Vec<_>>()})
        }
        Ty::Json => json!({"type": "json"}),
    }
}

/// Every enum used by fields, for the language completeness check.
pub fn enum_labels(fields: &[Field], out: &mut Vec<String>) {
    fn walk(ty: &Ty, out: &mut Vec<String>) {
        match ty {
            Ty::Enum(name, values) => {
                for v in *values {
                    out.push(format!("enum-{name}-{}", v.replace('_', "-")));
                }
            }
            Ty::List(inner, _) => walk(inner, out),
            Ty::Obj(fields) => enum_labels(fields, out),
            _ => {}
        }
    }
    for f in fields {
        out.push(field_label(f.name));
        walk(&f.ty, out);
    }
}

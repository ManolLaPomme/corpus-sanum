//! Profile facts: dated facts, never modified but replaced or closed.
//! One rubric = three generated actions (`<rubric>.add`, `.change`, `.close`),
//! or `<rubric>.set` for rubrics with a single current fact.

use super::*;
use crate::schema::{CHECKIN, LONG_TEXT, Lim, MINUTES, TITLE, Ty, WEEKDAY, opt, req};
use chrono::Datelike;

const SESSIONS_WEEK: Ty = Ty::Num(Lim::Fixed(0.0), Lim::Set("limits.sessions_per_week_max"));

pub const INTENTION: Ty = Ty::Enum("intention", &["progress", "maintain", "pleasure"]);
pub const LEVEL: Ty = Ty::Enum("level", &["beginner", "regular", "confirmed"]);

static START: &[Field] = &[
    opt("as_of", Ty::Date),
    opt("sessions_per_week", SESSIONS_WEEK),
    opt("usual_minutes", MINUTES),
    opt("hard_per_week", SESSIONS_WEEK),
    opt("stopped_since", Ty::Date),
    opt("longest_minutes", MINUTES),
    opt("continuous_minutes", MINUTES),
    opt(
        "continuous_m",
        Ty::Int(Lim::Fixed(0.0), Lim::Set("limits.distance_m_max")),
    ),
    opt(
        "since",
        Ty::Enum(
            "practice-since",
            &[
                "not_yet",
                "under_2_months",
                "months_2_to_6",
                "months_6_to_12",
                "over_1_year",
            ],
        ),
    ),
    opt("sensitive_fingers", Ty::Bool),
];

static SLOT: &[Field] = &[
    req("day", WEEKDAY),
    req("start", Ty::Time),
    req("end", Ty::Time),
    opt(
        "taste",
        Ty::Enum("taste", &["like", "possible", "last_resort"]),
    ),
];
static WEEKDAY_TY: Ty = WEEKDAY;
static ZONE_TY: Ty = Ty::Zone;
static SLOT_TY: Ty = Ty::Obj(SLOT);
static TEXT_TY: Ty = TITLE;

/// A rubric of the profile.
pub struct Rubric {
    pub id: &'static str,
    /// Only one current fact (identity, availability, location).
    pub single: bool,
    pub fields: &'static [Field],
}

pub static RUBRICS: &[Rubric] = &[
    Rubric {
        id: "identity",
        single: true,
        fields: &[
            opt("first_name", TITLE),
            opt("birth_date", Ty::Date),
            opt(
                "birth_year",
                Ty::Int(
                    Lim::Set("limits.birth_year_min"),
                    Lim::Set("limits.birth_year_max"),
                ),
            ),
            opt("sex", Ty::Enum("sex", &["female", "male", "other"])),
        ],
    },
    Rubric {
        id: "activity",
        single: false,
        fields: &[
            req("activity", Ty::Activity),
            opt("intention", INTENTION),
            opt(
                "rank",
                Ty::Int(Lim::Fixed(1.0), Lim::Set("limits.rank_max")),
            ),
            opt("level", LEVEL),
            opt("grade", TITLE),
            opt(
                "useful_minutes",
                Ty::Int(
                    Lim::Set("limits.useful_minutes_min"),
                    Lim::Set("limits.useful_minutes_max"),
                ),
            ),
            opt("color", TITLE),
            opt(
                "practices",
                Ty::List(&TEXT_TY, Lim::Set("limits.list_items_max")),
            ),
            opt("start", Ty::Obj(START)),
        ],
    },
    Rubric {
        id: "goal",
        single: false,
        fields: &[
            req("title", TITLE),
            opt("deadline", Ty::Date),
            opt(
                "precision",
                Ty::Enum("precision", &["day", "month", "year", "none"]),
            ),
            opt("activity", Ty::Activity),
            opt("importance", Ty::Enum("importance", &["main", "secondary"])),
            opt(
                "status",
                Ty::Enum("goal-status", &["ongoing", "achieved", "abandoned"]),
            ),
            opt("is_race", Ty::Bool),
            opt(
                "distance_km",
                Ty::Num(Lim::Fixed(0.0), Lim::Set("limits.goal_distance_km_max")),
            ),
            opt(
                "elevation_m",
                Ty::Int(Lim::Fixed(0.0), Lim::Set("limits.goal_elevation_m_max")),
            ),
            opt(
                "target_minutes",
                Ty::Int(Lim::Fixed(1.0), Lim::Set("limits.goal_time_minutes_max")),
            ),
            opt(
                "deadline_set_by",
                Ty::Enum("set-by", &["person", "coach", "app"]),
            ),
            opt("target", TITLE),
            opt("grade", TITLE),
        ],
    },
    Rubric {
        id: "availability",
        single: true,
        fields: &[
            opt(
                "days",
                Ty::List(&WEEKDAY_TY, Lim::Fixed(crate::schema::DAYS_IN_WEEK)),
            ),
            opt("slots", Ty::List(&SLOT_TY, Lim::Set("limits.slots_max"))),
            opt(
                "max_sessions",
                Ty::Int(Lim::Fixed(0.0), Lim::Set("limits.sessions_per_week_max")),
            ),
        ],
    },
    Rubric {
        id: "commute",
        single: false,
        fields: &[
            req("activity", Ty::Activity),
            opt(
                "days",
                Ty::List(&WEEKDAY_TY, Lim::Fixed(crate::schema::DAYS_IN_WEEK)),
            ),
            opt("minutes", MINUTES),
            opt("title", TITLE),
            opt("feeling", CHECKIN),
        ],
    },
    Rubric {
        id: "health",
        single: false,
        fields: &[
            opt(
                "kind",
                Ty::Enum("health-kind", &["discomfort", "injury", "condition"]),
            ),
            opt("zone", Ty::Zone),
            opt(
                "other_zones",
                Ty::List(&ZONE_TY, Lim::Set("limits.list_items_max")),
            ),
            opt("zone_text", TITLE),
            opt("side", Ty::Enum("side", &["left", "right", "both"])),
            opt("state", Ty::Enum("health-state", &["active", "watched"])),
            opt(
                "lasting",
                Ty::Enum(
                    "lasting",
                    &["warning_signs", "heart", "diabetes", "kidney", "pregnancy"],
                ),
            ),
            opt("title", TITLE),
            opt("instructions", LONG_TEXT),
        ],
    },
    Rubric {
        id: "means",
        single: false,
        fields: &[
            opt(
                "kind",
                Ty::Enum("means-kind", &["equipment", "watch", "place"]),
            ),
            opt("title", TITLE),
            opt("brand", TITLE),
            opt(
                "load_kg",
                Ty::Num(Lim::Fixed(0.0), Lim::Set("limits.load_kg_max")),
            ),
            opt("linked", Ty::Bool),
        ],
    },
    Rubric {
        id: "period",
        single: false,
        fields: &[
            req("name", TITLE),
            opt("activity", Ty::Activity),
            req("from", Ty::Date),
            opt("to", Ty::Date),
        ],
    },
    Rubric {
        id: "note",
        single: false,
        fields: &[],
    },
    Rubric {
        id: "location",
        single: true,
        fields: &[
            opt("city", TITLE),
            opt("postal_code", TITLE),
            opt(
                "latitude",
                Ty::Num(
                    Lim::Fixed(-crate::schema::LATITUDE_MAX),
                    Lim::Fixed(crate::schema::LATITUDE_MAX),
                ),
            ),
            opt(
                "longitude",
                Ty::Num(
                    Lim::Fixed(-crate::schema::LONGITUDE_MAX),
                    Lim::Fixed(crate::schema::LONGITUDE_MAX),
                ),
            ),
            opt("timezone", TITLE),
        ],
    },
    // Rubrics kept from earlier data: free content, no screen yet.
    Rubric {
        id: "lifestyle",
        single: false,
        fields: &[],
    },
    Rubric {
        id: "preference",
        single: false,
        fields: &[],
    },
    Rubric {
        id: "instruction",
        single: false,
        fields: &[],
    },
    Rubric {
        id: "followup",
        single: false,
        fields: &[],
    },
    Rubric {
        id: "questionnaire",
        single: false,
        fields: &[],
    },
];

/// Rubrics without typed fields: content is free JSON.
pub fn free(r: &Rubric) -> bool {
    r.fields.is_empty() && r.id != "note"
}

pub fn rubric(id: &str) -> Option<&'static Rubric> {
    RUBRICS.iter().find(|r| r.id == id)
}

pub const NATURE: Ty = Ty::Enum(
    "nature",
    &["declared", "measured", "observed", "decided", "agreed"],
);

pub fn common() -> Vec<Field> {
    vec![
        opt("text", LONG_TEXT),
        opt("since", Ty::Date),
        opt("nature", NATURE),
        opt("basis", LONG_TEXT),
        opt("extra", Ty::Json),
    ]
}
const COMMON: &[&str] = &["text", "since", "nature", "basis", "extra"];

pub fn register(v: &mut Vec<ActionSpec>) {
    for r in RUBRICS {
        let mut content: Vec<Field> = if free(r) {
            vec![opt("content", Ty::Json)]
        } else {
            r.fields.to_vec()
        };
        if r.id == "note" {
            content.clear();
        }
        let mut add = content.clone();
        add.extend(common());
        if r.id == "note" {
            for f in add.iter_mut() {
                if f.name == "text" {
                    f.required = true;
                }
            }
        }
        if r.single {
            v.push(ActionSpec {
                id: format!("{}.set", r.id),
                kind: ActionKind::Write,
                fields: add,
                authors: &[],
                run: run_set,
                rubric: Some(r.id),
            });
        } else {
            v.push(ActionSpec {
                id: format!("{}.add", r.id),
                kind: ActionKind::Write,
                fields: add,
                authors: &[],
                run: run_add,
                rubric: Some(r.id),
            });
            let mut change = vec![req("id", Ty::Ref(Kind::Fact))];
            change.extend(content.into_iter().map(|mut f| {
                f.required = false;
                f
            }));
            change.extend(common());
            v.push(ActionSpec {
                id: format!("{}.change", r.id),
                kind: ActionKind::Write,
                fields: change,
                authors: &[],
                run: run_change,
                rubric: Some(r.id),
            });
        }
        v.push(ActionSpec {
            id: format!("{}.close", r.id),
            kind: ActionKind::Write,
            fields: vec![req("id", Ty::Ref(Kind::Fact))],
            authors: &[],
            run: run_close,
            rubric: Some(r.id),
        });
    }
}

fn this_rubric(x: &Exec) -> &'static Rubric {
    let id = x
        .action
        .rsplit_once('.')
        .map(|(r, _)| r)
        .unwrap_or_default();
    rubric(id).expect("generated fact action has a rubric")
}

/// Content object of a fact from the request fields.
fn content_of(r: &Rubric, a: &Map<String, Value>) -> Map<String, Value> {
    if free(r) {
        return a
            .get("content")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
    }
    without(a, &[&["id"][..], COMMON].concat())
        .into_iter()
        .filter(|(_, v)| !v.is_null())
        .collect()
}

/// Open facts of a rubric.
pub fn open_facts(doc: &PersonDoc, rubric: &str) -> Vec<(String, Value)> {
    let mut out = vec![];
    doc.each(Kind::Fact, |id, f| {
        if f["rubric"] == rubric
            && f.get("closed_at").is_none_or(Value::is_null)
            && f.get("deleted_at").is_none_or(Value::is_null)
        {
            out.push((id.to_string(), f.clone()));
        }
    });
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// What the content of a fact cannot be: the field concerned and why. The same
/// check guards the actions and the records that arrive whole (import, migration).
pub fn impossible(
    r: &Rubric,
    c: &Map<String, Value>,
    today: chrono::NaiveDate,
) -> Result<(), (&'static str, Msg)> {
    match r.id {
        "identity" if date(c, "birth_date").is_some_and(|d| d > today) => {
            Err(("birth_date", Msg::new("refused-birth-in-future")))
        }
        "availability" => {
            let mut slots: Vec<(i64, String, String)> = vec![];
            for sl in c
                .get("slots")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let (st, en) = (
                    sl["start"].as_str().unwrap_or_default(),
                    sl["end"].as_str().unwrap_or_default(),
                );
                if en <= st {
                    return Err(("slots", Msg::new("refused-slot-end-before-start")));
                }
                slots.push((sl["day"].as_i64().unwrap_or_default(), st.into(), en.into()));
            }
            slots.sort();
            if slots
                .iter()
                .zip(slots.iter().skip(1))
                .any(|(a, b)| a.0 == b.0 && b.1 < a.2)
            {
                return Err(("slots", Msg::new("refused-slots-overlap")));
            }
            Ok(())
        }
        "period"
            if date(c, "from")
                .zip(date(c, "to"))
                .is_some_and(|(f, t)| t < f) =>
        {
            Err(("to", Msg::new("refused-period-end-before-start")))
        }
        _ => Ok(()),
    }
}

/// Checks on the content of a fact; warnings and one-time notices.
fn check_content(
    x: &mut Exec,
    r: &Rubric,
    c: &Map<String, Value>,
    replacing: Option<&str>,
) -> Result<(), Stop> {
    let today = x.today();
    impossible(r, c, today).map_err(|(_, m)| Stop::Refused(m))?;
    match r.id {
        "identity" => {
            let birth_year = date(c, "birth_date")
                .map(|d| d.year() as i64)
                .or_else(|| c.get("birth_year").and_then(Value::as_i64));
            if let Some(y) = birth_year {
                let age = date(c, "birth_date")
                    .map(|d| age_on(d, today))
                    .unwrap_or(today.year() as i64 - y);
                if age < x.settings.i64("notice.minor_below_years") {
                    x.notice_once("notice-minor", Msg::new("notice-minor"))?;
                } else if age >= x.settings.i64("notice.senior_from_years") {
                    x.notice_once("notice-senior", Msg::new("notice-senior"))?;
                }
            }
        }
        "activity" => {
            let act = s(c, "activity").unwrap_or_default().to_string();
            if open_facts(x.doc(), "activity").iter().any(|(id, f)| {
                f["content"]["activity"] == act.as_str() && Some(id.as_str()) != replacing
            }) {
                x.warn(
                    "activity-already-listed",
                    Msg::new("warn-activity-already-listed")
                        .with_ref("activity", &format!("activity-{act}")),
                );
            }
        }
        "goal" => {
            if let Some(d) = date(c, "deadline")
                && d < today
            {
                x.warn(
                    "goal-deadline-past",
                    Msg::new("warn-goal-deadline-past").date("deadline", d),
                );
            }
            let w = x.checks().goal_change(x.doc(), &Value::Object(c.clone()));
            x.warn_all(w);
        }
        "health" => {
            x.notice_once("notice-consult", Msg::new("notice-consult"))?;
            if c.contains_key("lasting") {
                x.notice_once(
                    "notice-lasting-condition",
                    Msg::new("notice-lasting-condition"),
                )?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn age_on(birth: chrono::NaiveDate, day: chrono::NaiveDate) -> i64 {
    let mut age = day.year() as i64 - birth.year() as i64;
    if (day.month(), day.day()) < (birth.month(), birth.day()) {
        age -= 1;
    }
    age
}

fn fact_fields(
    x: &Exec,
    r: &Rubric,
    content: Map<String, Value>,
    a: &Map<String, Value>,
    replaces: Option<&str>,
) -> Map<String, Value> {
    let mut f = Map::new();
    f.insert("rubric".into(), json!(r.id));
    f.insert("content".into(), Value::Object(content));
    f.insert("said_by".into(), json!(x.ctx.author.as_str()));
    f.insert(
        "since".into(),
        a.get("since")
            .filter(|v| !v.is_null())
            .cloned()
            .unwrap_or_else(|| json!(x.today().to_string())),
    );
    for k in ["text", "nature", "basis", "extra"] {
        if let Some(v) = a.get(k).filter(|v| !v.is_null()) {
            f.insert(k.into(), v.clone());
        }
    }
    if let Some(id) = replaces {
        f.insert("replaces".into(), json!(id));
    }
    f
}

fn close_fields(x: &Exec, reason: &str) -> Map<String, Value> {
    let mut f = Map::new();
    f.insert("closed_at".into(), json!(x.ctx.stamp()));
    f.insert("close_reason".into(), json!(reason));
    f
}

fn run_add(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let r = this_rubric(x);
    let c = content_of(r, a);
    check_content(x, r, &c, None)?;
    x.gate()?;
    let id = x.new_id();
    let f = fact_fields(x, r, c, a, None);
    x.create(Kind::Fact, &id, &f)?;
    Ok(json!({ "id": id }))
}

fn run_set(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let r = this_rubric(x);
    let current = open_facts(x.doc(), r.id);
    let c = content_of(r, a);
    check_content(x, r, &c, current.first().map(|(id, _)| id.as_str()))?;
    x.gate()?;
    let id = x.new_id();
    // Replace every current fact (normally one; more after a conflict).
    let replaces = current.first().map(|(i, _)| i.clone());
    for (old, _) in &current {
        let cf = close_fields(x, "replaced");
        x.update(Kind::Fact, old, &cf)?;
    }
    let f = fact_fields(x, r, c, a, replaces.as_deref());
    x.create(Kind::Fact, &id, &f)?;
    Ok(json!({ "id": id }))
}

fn need_open(x: &Exec, id: &str, rubric: &str) -> Result<Value, Stop> {
    let f = x.need(Kind::Fact, id)?;
    if f["rubric"] != rubric {
        return Err(Stop::Refused(
            Msg::new("refused-wrong-rubric").text("id", id),
        ));
    }
    if f.get("closed_at").is_some_and(|v| !v.is_null()) {
        return Err(Stop::Refused(
            Msg::new("refused-fact-closed").text("id", id),
        ));
    }
    Ok(f)
}

fn run_change(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let r = this_rubric(x);
    let old_id = s(a, "id").unwrap_or_default().to_string();
    let old = need_open(x, &old_id, r.id)?;
    // New content = old content, changed by the given fields (null removes).
    let mut c = old["content"].as_object().cloned().unwrap_or_default();
    if free(r) {
        if let Some(n) = a.get("content").and_then(Value::as_object) {
            c = n.clone();
        }
    } else {
        for (k, v) in without(a, &[&["id"][..], COMMON].concat()) {
            if v.is_null() {
                c.remove(&k);
            } else {
                c.insert(k, v);
            }
        }
    }
    // A required field cannot be removed.
    for f in r.fields.iter().filter(|f| f.required) {
        if !c.contains_key(f.name) {
            return Err(Stop::Refused(
                Msg::new("refused-field-missing").with_ref("field", &schema::field_label(f.name)),
            ));
        }
    }
    check_content(x, r, &c, Some(&old_id))?;
    x.gate()?;
    let mut merged = a.clone();
    for k in ["text", "nature", "basis", "extra"] {
        if !merged.contains_key(k)
            && let Some(v) = old.get(k).filter(|v| !v.is_null())
        {
            merged.insert(k.into(), v.clone());
        }
    }
    if !merged.contains_key("since") {
        merged.insert("since".into(), json!(x.today().to_string()));
    }
    let id = x.new_id();
    let cf = close_fields(x, "replaced");
    x.update(Kind::Fact, &old_id, &cf)?;
    let f = fact_fields(x, r, c, &merged, Some(&old_id));
    x.create(Kind::Fact, &id, &f)?;
    Ok(json!({ "id": id }))
}

fn run_close(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let r = this_rubric(x);
    let id = s(a, "id").unwrap_or_default().to_string();
    need_open(x, &id, r.id)?;
    x.gate()?;
    let cf = close_fields(x, "closed");
    x.update(Kind::Fact, &id, &cf)?;
    Ok(json!({ "id": id }))
}

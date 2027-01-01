//! From the previous application's tables to one person file each.
//!
//! The migration translates what the new application knows how to use, with
//! the vocabulary of the previous database (identifiers, lists, days 1 to 7,
//! instants in universal time). Anything it cannot translate is passed on
//! under a plain name, and every record goes through the checks of the
//! actions (`record.restore`, author "migration"): what has no place or is
//! refused lands in `extra` with its reason, a record that cannot stand is
//! set aside with its reason. Both sides are counted; the report lists, per
//! field, what went to `extra` and why.

use crate::dump::{Row, Table};
use crate::tz::Zone;
use chrono::NaiveDateTime;
use corpus_core::actions::{Request, Response};
use corpus_core::ids::IdGen;
use corpus_core::msg::Msg;
use corpus_core::{Author, Ctx, Kind, Store};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

// ---- vocabulary of the previous application -> identifiers of the new one

const ACTIVITY: &[(&str, &str)] = &[
    ("renforcement", "strength"),
    ("escalade", "climbing"),
    ("natation", "swimming"),
    ("trail", "trail"),
    ("ski-alpin", "alpine_skiing"),
    ("course", "running"),
    ("velo", "cycling"),
    ("marche", "walking"),
];
/// Body zones, as the previous application named them (its questionnaire options).
const ZONE: &[(&str, &str)] = &[
    ("cou", "neck"),
    ("épaule", "shoulder"),
    ("coude", "elbow"),
    ("poignet", "wrist"),
    ("doigts", "fingers"),
    ("haut du dos", "upper_back"),
    ("bas du dos", "lower_back"),
    ("hanche", "hip"),
    ("avant de la cuisse", "front_thigh"),
    ("arrière de la cuisse", "back_thigh"),
    ("genou", "knee"),
    ("mollet", "calf"),
    ("tendon d'achille", "achilles"),
    ("cheville", "ankle"),
    ("pied", "foot"),
    ("ailleurs", "elsewhere"),
];
/// The zone of a discomfort whose place names no known zone.
pub const ZONE_NOT_SAID: &str = "unspecified";
const SIDE: &[(&str, &str)] = &[
    ("gauche", "left"),
    ("droite", "right"),
    ("droit", "right"),
    ("deux", "both"),
    ("les-deux", "both"),
];
const QUANTITY: &[(&str, &str)] = &[
    ("denivele", "elevation"),
    ("intensite", "intensity"),
    ("ressenti", "perceived_effort"),
    ("frequence-cardiaque", "heart_rate"),
    ("allure", "pace"),
    ("vitesse", "speed"),
    ("puissance", "power"),
    ("cadence", "cadence"),
    ("repos", "rest"),
    ("charge", "load"),
    ("cotation", "grade"),
    ("duree", "duration"),
    ("distance", "distance"),
    ("repetitions", "repetitions"),
    ("tenue", "hold"),
    ("repos-suite", "rest_before_next"),
];
const INTENSITY: &[(&str, &str)] = &[
    ("Léger", "light"),
    ("Appuyé", "firm"),
    ("Dur", "hard"),
    ("Maximal", "max"),
    ("Facile", "easy"),
    ("Appliqué", "steady"),
    ("À la limite", "limit"),
    ("Modéré", "moderate"),
    ("Soutenu", "sustained"),
];
const RUBRIC: &[(&str, &str)] = &[
    ("identite", "identity"),
    ("activite", "activity"),
    ("objectif", "goal"),
    ("disponibilite", "availability"),
    ("fond", "commute"),
    ("sante", "health"),
    ("moyen", "means"),
    ("a-la-demande", "period"),
    ("note", "note"),
    ("vie", "lifestyle"),
    ("preference", "preference"),
    ("consigne", "instruction"),
    ("suivi", "followup"),
    ("questionnaire", "questionnaire"),
];
const NATURE: &[(&str, &str)] = &[
    ("declare", "declared"),
    ("mesure", "measured"),
    ("observe", "observed"),
    ("decide", "decided"),
    ("convenu", "agreed"),
];
const WHO: &[(&str, &str)] = &[("personne", "person"), ("coach", "coach"), ("appli", "app")];
/// Roles of a planned session; a final number is a rank in the week, `cle:` is followed by the key kind.
const ROLE: &[(&str, &str)] = &[
    ("longue", "long"),
    ("facile", "easy"),
    ("footing", "easy"),
    ("force", "strength"),
    ("renforcement", "strength"),
    ("alternance", "alternating"),
    ("epreuve", "race"),
    ("cle", "key"),
    ("recuperation", "recovery"),
];
const KEY_KIND: &[(&str, &str)] = &[
    ("courts", "short"),
    ("cotes", "hills"),
    ("longs", "long"),
    ("specifique", "specific"),
];
const CHECKIN_KIND: &[(&str, &str)] = &[
    ("premiere-conversation", "first_conversation"),
    ("decouverte", "discovery"),
    ("bilan-seance", "session_review"),
    ("nouvelles", "how_are_you"),
    ("question", "question"),
    ("point-etape", "milestone"),
];
/// Questions of the "How are you?" questionnaire (`nouvelles`) -> fields of `checkin.record`.
/// `fatigue` is a question the coach added, from 0 to 10.
const HOW_ARE_YOU: &[(&str, &str)] = &[
    ("forme", "form"),
    ("fatigue", "fatigue"),
    ("sommeil", "sleep"),
    ("moral", "mood"),
    ("douleur", "general_pain"),
    ("mot", "word"),
];
const WELLBEING_TOP: f64 = 5.0; // fixed: top of the 1 to 5 scale
const SCORE_TOP: f64 = 10.0; // fixed: top of the 0 to 10 scale
/// Top of the scale of each of these fields.
const SCALE_TOP: &[(&str, f64)] = &[
    ("form", WELLBEING_TOP),
    ("sleep", WELLBEING_TOP),
    ("mood", WELLBEING_TOP),
    ("fatigue", SCORE_TOP),
    ("general_pain", SCORE_TOP),
];
const HOW_ARE_YOU_KIND: &str = "nouvelles";

/// A known old value becomes its new identifier; an unknown one is kept as it is
/// (the checks then keep it apart, with the reason).
fn tr(table: &[(&str, &'static str)], v: &str) -> Value {
    table
        .iter()
        .find(|(a, _)| *a == v)
        .map(|(_, b)| json!(b))
        .unwrap_or_else(|| json!(v))
}

fn find(table: &[(&str, &'static str)], v: &str) -> Option<&'static str> {
    table.iter().find(|(a, _)| *a == v).map(|(_, b)| *b)
}

/// How to convert one value.
#[derive(Clone, Copy)]
enum Conv {
    Same,
    Table(&'static [(&'static str, &'static str)]),
    Obj(&'static [(&'static str, &'static str, Conv)]),
    List(&'static Conv),
}

/// Rename known keys and translate their values; unknown keys keep their name.
fn convert(src: &Map<String, Value>, spec: &[(&str, &str, Conv)]) -> Map<String, Value> {
    let mut out = Map::new();
    for (k, v) in src {
        if v.is_null() {
            continue;
        }
        match spec.iter().find(|(old, _, _)| old == k) {
            Some((_, new, conv)) => {
                out.insert((*new).into(), value(v, conv));
            }
            None => {
                out.insert(k.clone(), v.clone());
            }
        }
    }
    out
}

fn value(v: &Value, c: &Conv) -> Value {
    match (c, v) {
        (Conv::Table(t), Value::String(s)) => tr(t, s),
        (Conv::Obj(spec), Value::Object(o)) => Value::Object(convert(o, spec)),
        (Conv::List(inner), Value::Array(a)) => a.iter().map(|x| value(x, inner)).collect(),
        _ => v.clone(),
    }
}

const S: Conv = Conv::Same;
const SLOT: Conv = Conv::Obj(&[
    ("jour", "day", S),
    ("debut", "start", S),
    ("fin", "end", S),
    (
        "gout",
        "taste",
        Conv::Table(&[
            ("aime", "like"),
            ("possible", "possible"),
            ("dernier-recours", "last_resort"),
        ]),
    ),
]);

fn rubric_spec(rubric: &str) -> &'static [(&'static str, &'static str, Conv)] {
    match rubric {
        "identity" => &[
            ("annee_naissance", "birth_year", S),
            ("naissance", "birth_date", S),
            (
                "sexe",
                "sex",
                Conv::Table(&[
                    ("femme", "female"),
                    ("F", "female"),
                    ("homme", "male"),
                    ("H", "male"),
                    ("autre", "other"),
                ]),
            ),
            ("prenom", "first_name", S),
        ],
        "activity" => &[
            ("activite", "activity", Conv::Table(ACTIVITY)),
            (
                "intention",
                "intention",
                Conv::Table(&[
                    ("progresser", "progress"),
                    ("entretenir", "maintain"),
                    ("garder", "maintain"),
                    ("plaisir", "pleasure"),
                ]),
            ),
            ("priorite", "rank", S),
            (
                "niveau",
                "level",
                Conv::Table(&[
                    ("Débutant", "beginner"),
                    ("Régulier", "regular"),
                    ("Confirmé", "confirmed"),
                ]),
            ),
            ("cotation", "grade", S),
            ("duree_utile_min", "useful_minutes", S),
            ("couleur", "color", S),
            ("pratiques", "practices", S),
            (
                "depart",
                "start",
                Conv::Obj(&[
                    ("au", "as_of", S),
                    ("seances", "sessions_per_week", S),
                    ("duree_habituelle", "usual_minutes", S),
                    ("seances_dures", "hard_per_week", S),
                    ("arret", "stopped_since", S),
                    ("plus_longue", "longest_minutes", S),
                    ("sans_marcher", "continuous_minutes", S),
                    ("continu_m", "continuous_m", S),
                    ("doigts_sensibles", "sensitive_fingers", S),
                ]),
            ),
        ],
        "goal" => &[
            ("intitule", "title", S),
            ("echeance", "deadline", S),
            (
                "precision",
                "precision",
                Conv::Table(&[
                    ("jour", "day"),
                    ("mois", "month"),
                    ("annee", "year"),
                    ("aucune", "none"),
                ]),
            ),
            ("activite", "activity", Conv::Table(ACTIVITY)),
            (
                "importance",
                "importance",
                Conv::Table(&[("principal", "main"), ("secondaire", "secondary")]),
            ),
            (
                "statut",
                "status",
                Conv::Table(&[
                    ("en-cours", "ongoing"),
                    ("atteint", "achieved"),
                    ("abandonne", "abandoned"),
                ]),
            ),
            ("epreuve", "is_race", S),
            ("distance_km", "distance_km", S),
            ("denivele_m", "elevation_m", S),
            ("temps_min", "target_minutes", S),
            ("echeance_fixee_par", "deadline_set_by", Conv::Table(WHO)),
            ("cible", "target", S),
            ("cotation", "grade", S),
        ],
        "availability" => &[
            ("jours", "days", S),
            ("creneaux", "slots", Conv::List(&SLOT)),
            ("seances_max", "max_sessions", S),
        ],
        "commute" => &[
            ("activite", "activity", Conv::Table(ACTIVITY)),
            ("jours", "days", S),
            ("duree_min", "minutes", S),
            ("intitule", "title", S),
            ("ressenti", "feeling", S),
        ],
        "health" => &[
            (
                "genre",
                "kind",
                Conv::Table(&[
                    ("gene", "discomfort"),
                    ("blessure", "injury"),
                    ("etat", "condition"),
                ]),
            ),
            ("cote", "side", Conv::Table(SIDE)),
            (
                "etat",
                "state",
                Conv::Table(&[("active", "active"), ("surveillee", "watched")]),
            ),
            ("intitule", "title", S),
            ("consignes", "instructions", S),
        ],
        "means" => &[
            (
                "genre",
                "kind",
                Conv::Table(&[
                    ("materiel", "equipment"),
                    ("montre", "watch"),
                    ("lieu", "place"),
                ]),
            ),
            ("intitule", "title", S),
            ("marque", "brand", S),
            ("charge_kg", "load_kg", S),
            ("reliee", "linked", S),
        ],
        "period" => &[
            ("nom", "name", S),
            ("activite", "activity", Conv::Table(ACTIVITY)),
            ("du", "from", S),
            ("au", "to", S),
        ],
        _ => &[],
    }
}

/// Words of a text, lower case, without accents or punctuation.
fn words(t: &str) -> Vec<String> {
    let plain: String = t
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect();
    plain.split_whitespace().map(String::from).collect()
}

/// A word and its plural are the same word (genou / genoux, cheville / chevilles).
fn same_word(a: &str, b: &str) -> bool {
    let stem = |w: &str| w.strip_suffix(['s', 'x']).unwrap_or(w).to_string();
    a == b || stem(a) == stem(b)
}

/// The body zones a free text names, longest name first, whole words only
/// ("cou" is not in "coude"), plurals allowed; and the side it says.
pub fn zones_of(text: &str) -> (Vec<&'static str>, Option<&'static str>) {
    let mut w = words(text);
    let mut names: Vec<(Vec<String>, &'static str)> =
        ZONE.iter().map(|(n, id)| (words(n), *id)).collect();
    names.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
    let mut found = vec![];
    for (name, id) in &names {
        let n = name.len();
        let mut i = 0;
        while i + n <= w.len() {
            if w[i..i + n].iter().zip(name).all(|(a, b)| same_word(a, b)) {
                if !found.contains(id) {
                    found.push(*id);
                }
                // Words used by a longer name are not used again.
                w.splice(i..i + n, std::iter::empty());
            } else {
                i += 1;
            }
        }
    }
    let side = if w.iter().any(|x| x == "deux") {
        Some("both")
    } else {
        w.iter().find_map(|x| find(SIDE, x))
    };
    (found, side)
}

/// `facile1` -> easy, second of the week; `cle:cotes` -> key session, hills.
fn role_of(role: &str) -> (Value, Option<i64>, Option<Value>) {
    let base = role.trim_end_matches(|c: char| c.is_ascii_digit());
    let rank = role[base.len()..].parse::<i64>().ok().map(|n| n + 1);
    let rank = rank.or(Some(1));
    match base.split_once(':') {
        Some((k, kind)) => (tr(ROLE, k), rank, Some(tr(KEY_KIND, kind))),
        None => (tr(ROLE, base), rank, None),
    }
}

/// A session tree: French keys and quantity ids -> new ones. An intensity the new
/// application does not name is kept as text written by someone.
fn content(v: &Value) -> Value {
    match v {
        Value::Object(o) => {
            let mut out = Map::new();
            for (k, x) in o {
                let nk = match k.as_str() {
                    "etapes" => "steps",
                    "consigne" => "instruction",
                    "exercice" => "exercise",
                    "fois" => "times",
                    "grandeurs" => "quantities",
                    other => other,
                };
                let nx = if k == "grandeurs" {
                    let mut q = Map::new();
                    for (qk, qv) in x.as_object().into_iter().flatten() {
                        let id = find(QUANTITY, qk).unwrap_or(qk.as_str()).to_string();
                        let val = match (qk.as_str(), qv.as_str()) {
                            ("intensite", Some(i)) => find(INTENSITY, i)
                                .map(|n| json!(n))
                                .unwrap_or_else(|| json!({ "text": i })),
                            _ => qv.clone(),
                        };
                        q.insert(id, val);
                    }
                    Value::Object(q)
                } else {
                    content(x)
                };
                out.insert(nk.into(), nx);
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(content).collect()),
        x => x.clone(),
    }
}

// ---- the report

#[derive(Default, Serialize, Clone, Debug)]
pub struct PersonReport {
    pub legacy_id: String,
    pub person: String,
    pub folder: String,
    /// Rows read per table.
    pub read: BTreeMap<String, usize>,
    /// Rows written as records per table (the others are set aside, with their reason).
    pub taken: BTreeMap<String, usize>,
    /// Records written per kind, counted by reopening the written file.
    pub written: BTreeMap<String, usize>,
    pub watch_files: usize,
    /// Old row (`table:id`) -> new record id.
    pub ids: BTreeMap<String, String>,
    /// Health facts whose place names no known zone (old ids): zone "not said".
    pub zones_not_recognised: Vec<String>,
}

#[derive(Serialize, Debug, Clone)]
pub struct SetAside {
    pub table: String,
    pub id: String,
    /// Old person id (the one the row names, even when no such person exists).
    pub person: String,
    pub reason: Msg,
    /// The row itself, when it is in no person's file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<Map<String, Value>>,
}

/// How many values of a field went to `extra` for one reason (with one full message).
#[derive(Serialize, Debug, Clone)]
pub struct Kept {
    pub count: usize,
    pub reason: Msg,
}

#[derive(Default, Serialize, Debug)]
pub struct Report {
    pub people: Vec<PersonReport>,
    /// Per table: rows read, rows taken, and why the others are not.
    pub tables: BTreeMap<String, TableReport>,
    /// Shared knowledge in the database that the shipped data lacks (table -> ids).
    pub knowledge_missing: BTreeMap<String, Vec<String>>,
    /// Per field (`table.field`): values kept under `extra`, per reason (message id).
    pub extra: BTreeMap<String, BTreeMap<String, Kept>>,
    /// Rows kept aside whole, with their reason.
    pub set_aside: Vec<SetAside>,
    /// Columns read but not taken (`table.column` -> message id of the reason).
    pub not_taken: BTreeMap<String, String>,
}

#[derive(Default, Serialize, Debug, Clone)]
pub struct TableReport {
    pub read: usize,
    pub taken: usize,
    /// Message id saying why rows are not taken (empty when all are).
    pub not_taken_reason: String,
}

/// Tables and why they are not (or not fully) taken. Message ids of `migrate.ftl`.
pub const NOT_TAKEN: &[(&str, &str)] = &[
    ("a_faire", "migrate-why-a-faire"),
    ("reglages_montre", "migrate-why-watch-setting"),
    ("rappels_seance", "migrate-why-reminders"),
    ("plans_montre", "migrate-why-recomputed"),
    ("previsions", "migrate-why-recomputed"),
    ("ias", "migrate-why-ai-keys"),
    ("liaisons", "migrate-why-tokens"),
    ("liaisons_clients", "migrate-why-tokens"),
    ("ia_file", "migrate-why-technical"),
    ("ia_journal", "migrate-why-technical"),
    ("activites", "migrate-why-knowledge"),
    ("exercices", "migrate-why-knowledge"),
    ("grandeurs", "migrate-why-knowledge"),
    ("modeles_questions", "migrate-why-knowledge-shipped"),
    ("regles", "migrate-why-knowledge-shipped"),
    ("biblio_references", "migrate-why-knowledge-shipped"),
    ("biblio_recommendations", "migrate-why-knowledge-shipped"),
    ("biblio_revisions", "migrate-why-knowledge-shipped"),
    ("exercice_revisions", "migrate-why-knowledge-shipped"),
    ("auth_sessions", "migrate-why-technical"),
    ("auth_tokens", "migrate-why-technical"),
    ("login_failures", "migrate-why-technical"),
    ("cles_acces", "migrate-why-technical"),
    ("defis_cles", "migrate-why-technical"),
    ("abonnements", "migrate-why-technical"),
    ("oauth_clients", "migrate-why-technical"),
    ("oauth_demandes", "migrate-why-technical"),
    ("oauth_jetons", "migrate-why-technical"),
    ("socle_horloge", "migrate-why-technical"),
    ("assistants", "migrate-why-technical"),
    ("alembic_version", "migrate-why-technical"),
];

/// Columns of taken tables that are read but not taken, and why.
const NOT_TAKEN_COLUMNS: &[(&str, &str, &str)] = &[
    ("users", "email", "migrate-why-account"),
    ("users", "password_hash", "migrate-why-account"),
    ("users", "is_admin", "migrate-why-account"),
    ("users", "testeur", "migrate-why-account"),
    ("users", "verrou_minutes", "migrate-why-account"),
    ("users", "icone_dessin", "migrate-why-account"),
    ("users", "icone_fond", "migrate-why-account"),
    ("users", "icone_silhouette", "migrate-why-account"),
    ("users", "barre_fond", "migrate-why-account"),
    ("users", "barre_silhouette", "migrate-why-account"),
    ("users", "barre_dessin", "migrate-why-account"),
    ("fichiers_montre", "sport", "migrate-why-in-recording"),
    ("fichiers_montre", "recu_le", "migrate-why-in-recording"),
    ("meteo_reglages", "position", "migrate-why-position-off"),
    ("meteo_reglages", "position_lat", "migrate-why-position-off"),
    ("meteo_reglages", "position_lon", "migrate-why-position-off"),
    ("meteo_reglages", "position_le", "migrate-why-position-off"),
    ("a_faire", "evenement", "migrate-why-a-faire"),
    ("a_faire", "ref", "migrate-why-a-faire"),
    ("a_faire", "traite_le", "migrate-why-a-faire"),
    ("a_faire", "annonce", "migrate-why-a-faire"),
];

/// Tables whose rows become records (one row -> one record).
pub const TAKEN: &[(&str, Kind)] = &[
    ("faits", Kind::Fact),
    ("realises", Kind::Done),
    ("seances", Kind::Planned),
    ("demandes", Kind::Checkin),
    ("conditions", Kind::Condition),
    ("revisions", Kind::Revision),
    ("periodes", Kind::Cycle),
    ("fil", Kind::Message),
];

/// How the tool runs.
pub struct Options {
    pub now: NaiveDateTime,
    pub device: String,
    /// Seed of the identifiers (tests); `None`: random.
    pub seed: Option<u64>,
    /// The people's time zone (a day drawn from an instant is a day there).
    pub zone: Zone,
}

struct Writer<'a> {
    store: Store,
    ctx: &'a Ctx,
    zone: &'a Zone,
    report: PersonReport,
    extra: BTreeMap<String, BTreeMap<String, Kept>>,
    set_aside: Vec<SetAside>,
}

impl Writer<'_> {
    /// Write one record through the checks; count what went to `extra`, and why.
    fn restore(
        &mut self,
        kind: Kind,
        table: &str,
        old: &str,
        id: &str,
        rec: Map<String, Value>,
    ) -> Result<(), String> {
        let r = self
            .store
            .execute(
                self.ctx,
                &Request::new(
                    "record.restore",
                    json!({"kind": kind.as_str(), "id": id, "record": rec}),
                ),
            )
            .map_err(|e| e.to_string())?;
        let result = match r {
            Response::Done { result, .. } => result,
            other => return Err(format!("{table} {old}: {other:?}")),
        };
        if let Ok(why) = serde_json::from_value::<Msg>(result["set_aside"].clone()) {
            self.set_aside.push(SetAside {
                table: table.into(),
                id: old.into(),
                person: self.report.legacy_id.clone(),
                reason: why,
                row: None,
            });
            return Ok(());
        }
        *self.report.taken.entry(table.into()).or_default() += 1;
        self.report.ids.insert(format!("{table}:{old}"), id.into());
        let stored = self.store.doc.get(kind, id).unwrap_or_default();
        for (field, why) in stored["extra_reasons"].as_object().into_iter().flatten() {
            let Ok(reason) = serde_json::from_value::<Msg>(why.clone()) else {
                continue;
            };
            let per_field = self.extra.entry(format!("{table}.{field}")).or_default();
            per_field
                .entry(reason.id.clone())
                .or_insert(Kept { count: 0, reason })
                .count += 1;
        }
        Ok(())
    }

    /// An instant of the dump as a local time stamp of the person.
    fn stamp(&self, r: &Row, col: &str) -> Option<String> {
        r.get(col)
            .and_then(|v| self.zone.local(v))
            .map(|t| t.format("%Y-%m-%dT%H:%M:%S").to_string())
    }

    /// The day of an instant, in the person's zone.
    fn day(&self, r: &Row, col: &str) -> Option<String> {
        r.get(col)
            .and_then(|v| self.zone.local(v))
            .map(|t| t.date().to_string())
    }
}

fn user_rows<'a>(t: Option<&'a Table>, user: &'a str) -> Vec<Row<'a>> {
    t.map(|t| {
        t.rows()
            .filter(|r| r.get("user_id") == Some(user))
            .collect()
    })
    .unwrap_or_default()
}

fn text_of(v: Option<&str>) -> Option<Value> {
    v.map(|t| json!({ "text": t }))
}

fn meta(rec: &mut Map<String, Value>, created: Option<String>, updated: Option<String>) {
    let c = created.unwrap_or_default();
    rec.insert("created_at".into(), json!(c));
    rec.insert("created_by".into(), json!("migration"));
    rec.insert("updated_at".into(), json!(updated.unwrap_or(c)));
    rec.insert("updated_by".into(), json!("migration"));
}

fn put(rec: &mut Map<String, Value>, k: &str, v: Option<Value>) {
    if let Some(v) = v.filter(|v| !v.is_null()) {
        rec.insert(k.into(), v);
    }
}

/// Migrate every person of the dump into `out/<legacy id>/`.
pub fn migrate(
    tables: &BTreeMap<String, Table>,
    out: &Path,
    opts: &Options,
) -> Result<Report, String> {
    let mut report = Report::default();
    for (name, t) in tables {
        let why = NOT_TAKEN
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, w)| w.to_string())
            .unwrap_or_default();
        report.tables.insert(
            name.clone(),
            TableReport {
                read: t.rows.len(),
                taken: 0,
                not_taken_reason: why,
            },
        );
    }
    for (table, col, why) in NOT_TAKEN_COLUMNS {
        if tables.get(*table).is_some_and(|t| t.col(col).is_some()) {
            report
                .not_taken
                .insert(format!("{table}.{col}"), why.to_string());
        }
    }
    // Shared knowledge: compared with the shipped data, never copied into a person's file.
    let cat = corpus_core::catalog::Catalog::get();
    for (table, conv, known) in [
        (
            "exercices",
            None,
            &(|id: &str| cat.is_exercise(id)) as &dyn Fn(&str) -> bool,
        ),
        ("grandeurs", Some(QUANTITY), &|id: &str| cat.is_quantity(id)),
        ("activites", Some(ACTIVITY), &|id: &str| cat.is_activity(id)),
    ] {
        let missing: Vec<String> = tables
            .get(table)
            .map(|t| {
                t.rows()
                    .filter_map(|r| r.get("id").map(String::from))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
            .into_iter()
            .filter(|id| !known(conv.and_then(|c| find(c, id)).unwrap_or(id)))
            .collect();
        if !missing.is_empty() {
            report.knowledge_missing.insert(table.into(), missing);
        }
    }
    let users: Vec<Row> = tables
        .get("users")
        .map(|t| t.rows().collect())
        .unwrap_or_default();
    // Rows that name no known person: kept aside in the report, never dropped in silence.
    let known: Vec<&str> = users.iter().filter_map(|u| u.get("id")).collect();
    for (table, t) in tables {
        if t.col("user_id").is_none() || !report.tables[table].not_taken_reason.is_empty() {
            continue;
        }
        for r in t.rows() {
            let user = r.get("user_id").unwrap_or_default();
            if !known.contains(&user) {
                report.set_aside.push(SetAside {
                    table: table.clone(),
                    id: r.get("id").unwrap_or_default().into(),
                    person: user.into(),
                    reason: Msg::new("migrate-why-no-person"),
                    row: Some(r.to_map()),
                });
            }
        }
    }
    for (i, u) in users.iter().enumerate() {
        let legacy = u.get("id").unwrap_or_default().to_string();
        let ctx = Ctx::new(opts.now, Author::Migration, &opts.device);
        let ids = opts
            .seed
            .map(|s| IdGen::seeded(s + i as u64))
            .unwrap_or_else(IdGen::from_os);
        let store = Store::create(None, &ctx, "", ids).map_err(|e| e.to_string())?;
        let mut w = Writer {
            store,
            ctx: &ctx,
            zone: &opts.zone,
            report: PersonReport {
                legacy_id: legacy.clone(),
                ..Default::default()
            },
            extra: BTreeMap::new(),
            set_aside: vec![],
        };
        migrate_person(tables, u, &mut w)?;
        // Write the file, then reopen it and count what is really there.
        let folder = out.join(&legacy);
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        w.store.dir = Some(folder.clone());
        w.store.save_local().map_err(|e| e.to_string())?;
        w.store.save().map_err(|e| e.to_string())?;
        for f in user_rows(tables.get("fichiers_montre"), &legacy) {
            w.store
                .put_watch_file(
                    f.get("ref_externe").unwrap_or_default(),
                    &f.bytea("contenu"),
                )
                .map_err(|e| e.to_string())?;
            w.report.watch_files += 1;
        }
        let back = Store::open(&folder).map_err(|e| e.to_string())?;
        for k in Kind::ALL {
            w.report
                .written
                .insert(k.as_str().into(), back.doc.count(k));
        }
        w.report.person = back.doc.person();
        w.report.folder = folder.display().to_string();
        for (t, n) in &w.report.taken {
            if let Some(tr) = report.tables.get_mut(t) {
                tr.taken += n;
            }
        }
        for (f, reasons) in w.extra {
            for (why, kept) in reasons {
                let per_field = report.extra.entry(f.clone()).or_default();
                per_field
                    .entry(why)
                    .or_insert(Kept {
                        count: 0,
                        reason: kept.reason,
                    })
                    .count += kept.count;
            }
        }
        report.set_aside.extend(w.set_aside);
        report.people.push(w.report);
    }
    if let Some(t) = report.tables.get_mut("users") {
        t.taken = users.len();
        t.not_taken_reason = "migrate-why-users".into();
    }
    if let Some(t) = report.tables.get_mut("fichiers_montre") {
        t.taken = report.people.iter().map(|p| p.watch_files).sum();
    }
    for t in report.tables.values_mut() {
        if t.read != t.taken && t.not_taken_reason.is_empty() {
            t.not_taken_reason = "migrate-why-set-aside".into();
        }
    }
    Ok(report)
}

fn migrate_person(tables: &BTreeMap<String, Table>, u: &Row, w: &mut Writer) -> Result<(), String> {
    let user = u.get("id").unwrap_or_default().to_string();
    let rows = |t: &str| user_rows(tables.get(t), &user);
    for (t, _) in TAKEN.iter().chain(
        [
            ("a_faire", Kind::Fact),
            ("meteo_reglages", Kind::Fact),
            ("fichiers_montre", Kind::Fact),
        ]
        .iter(),
    ) {
        w.report.read.insert(t.to_string(), rows(t).len());
    }
    // New ids for every old row, decided first: rows point to each other.
    let mut new_ids: HashMap<(&str, String), String> = HashMap::new();
    for (t, _) in TAKEN {
        for r in rows(t) {
            let id = w.store.ids.id();
            new_ids.insert((t, r.get("id").unwrap_or_default().to_string()), id);
        }
    }
    let nid = |t: &'static str, old: Option<&str>| {
        old.and_then(|o| new_ids.get(&(t, o.to_string())).cloned())
    };
    let facts = rows("faits");
    let replaced = |id: Option<&str>| id.is_some() && facts.iter().any(|o| o.get("remplace") == id);
    // The current identity fact (not closed, not replaced) receives the first name.
    let current_identity = facts
        .iter()
        .filter(|r| {
            r.get("rubrique") == Some("identite")
                && r.get("clos_le").is_none()
                && !replaced(r.get("id"))
        })
        .max_by_key(|r| w.stamp(r, "created_at"))
        .and_then(|r| r.get("id"));
    // The zone of each health fact, for the zone answers of the questionnaires.
    let mut zone_of: HashMap<String, Value> = HashMap::new();

    for r in &facts {
        let old_rubric = r.get("rubrique").unwrap_or_default();
        let known = find(RUBRIC, old_rubric);
        let rubric = known.unwrap_or("note");
        let src = r
            .json("contenu")
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        let mut rec = Map::new();
        let mut content = convert(&src, rubric_spec(rubric));
        if known.is_none() {
            content = Map::new();
            rec.insert("old_rubric".into(), json!(old_rubric));
            rec.insert("old_content".into(), Value::Object(src.clone()));
        }
        if rubric == "health" {
            let text = src.get("zone").and_then(Value::as_str);
            content.remove("zone");
            let (zones, side) = zones_of(text.unwrap_or_default());
            let first = zones.first().copied().unwrap_or(ZONE_NOT_SAID);
            if zones.is_empty() {
                w.report
                    .zones_not_recognised
                    .push(r.get("id").unwrap_or_default().into());
            }
            content.insert("zone".into(), json!(first));
            if zones.len() > 1 {
                content.insert("other_zones".into(), json!(zones[1..]));
            }
            if let Some(t) = text {
                content.insert("zone_text".into(), json!(t));
            }
            if let (false, Some(s)) = (content.contains_key("side"), side) {
                content.insert("side".into(), json!(s));
            }
            zone_of.insert(r.get("id").unwrap_or_default().into(), json!(first));
        }
        if rubric == "goal"
            && let Some(m) = content.remove("jalon_de")
        {
            let old = m
                .as_i64()
                .map(|i| i.to_string())
                .or(m.as_str().map(String::from));
            content.insert(
                "milestone_of".into(),
                nid("faits", old.as_deref()).map(Value::from).unwrap_or(m),
            );
        }
        if rubric == "identity"
            && r.get("id") == current_identity
            && let Some(n) = u.get("display_name")
        {
            content.entry("first_name").or_insert(json!(n));
        }
        rec.insert("rubric".into(), json!(rubric));
        rec.insert("content".into(), Value::Object(content));
        put(&mut rec, "text", r.get("texte").map(|t| json!(t)));
        put(&mut rec, "basis", r.get("appui").map(|t| json!(t)));
        put(&mut rec, "said_by", r.get("auteur").map(|a| tr(WHO, a)));
        put(&mut rec, "nature", r.get("nature").map(|n| tr(NATURE, n)));
        put(&mut rec, "since", w.day(r, "created_at").map(|d| json!(d)));
        put(
            &mut rec,
            "replaces",
            nid("faits", r.get("remplace")).map(|i| json!(i)),
        );
        if let Some(c) = w.stamp(r, "clos_le") {
            rec.insert("closed_at".into(), json!(c));
            let why = if replaced(r.get("id")) {
                "replaced"
            } else {
                "closed"
            };
            rec.insert("close_reason".into(), json!(why));
        }
        put(
            &mut rec,
            "close_note",
            r.get("clos_raison").map(|t| json!(t)),
        );
        meta(
            &mut rec,
            w.stamp(r, "created_at"),
            w.stamp(r, "clos_le").or(w.stamp(r, "created_at")),
        );
        let old = r.get("id").unwrap_or_default();
        let id = nid("faits", Some(old)).unwrap_or_default();
        w.restore(Kind::Fact, "faits", old, &id, rec)?;
    }
    // The first name, when no identity fact is current.
    if current_identity.is_none()
        && let Some(n) = u.get("display_name")
    {
        let mut rec = Map::new();
        rec.insert("rubric".into(), json!("identity"));
        rec.insert("content".into(), json!({ "first_name": n }));
        rec.insert("said_by".into(), json!("person"));
        put(&mut rec, "since", w.day(u, "created_at").map(|d| json!(d)));
        meta(&mut rec, w.stamp(u, "created_at"), None);
        let id = w.store.ids.id();
        w.restore(Kind::Fact, "users", &user, &id, rec)?;
    }

    // Planned sessions.
    for r in rows("seances") {
        let mut rec = Map::new();
        let at = w.stamp(&r, "updated_at");
        let edit =
            |v: Value| json!({ "m0": {"value": v, "supersedes": [], "at": at, "by": "migration"} });
        rec.insert("day_edits".into(), edit(json!(r.date("jour"))));
        if let Some(h) = r.get("heure") {
            let hm: String = h.chars().take(5).collect(); // fixed: "HH:MM"
            rec.insert("time_edits".into(), edit(json!(hm)));
        }
        put(&mut rec, "position", r.int("position").map(|v| json!(v)));
        put(
            &mut rec,
            "activity",
            r.get("activite_id").map(|a| tr(ACTIVITY, a)),
        );
        put(&mut rec, "title", text_of(r.get("titre")));
        put(&mut rec, "reason", text_of(r.get("raison")));
        put(
            &mut rec,
            "minutes",
            r.int("duree_prevue_min").map(|v| json!(v)),
        );
        put(
            &mut rec,
            "difficulty",
            r.int("difficulte_attendue").map(|v| json!(v)),
        );
        put(&mut rec, "content", r.json("contenu").map(|c| content(&c)));
        put(
            &mut rec,
            "state",
            r.get("etat")
                .map(|e| tr(&[("prevue", "planned"), ("annulee", "cancelled")], e)),
        );
        put(
            &mut rec,
            "place",
            r.get("lieu")
                .map(|l| tr(&[("dehors", "outdoor"), ("dedans", "indoor")], l)),
        );
        put(
            &mut rec,
            "on_demand",
            r.bool("a_la_demande").map(Value::from),
        );
        put(&mut rec, "frozen", r.bool("fixe").map(Value::from));
        put(&mut rec, "optional", r.bool("optionnelle").map(Value::from));
        if let Some(role) = r.get("role") {
            let (role, rank, key) = role_of(role);
            rec.insert("role".into(), role);
            put(&mut rec, "role_rank", rank.map(Value::from));
            put(&mut rec, "key_kind", key);
        }
        put(&mut rec, "before", r.json("avant"));
        meta(
            &mut rec,
            w.stamp(&r, "created_at"),
            w.stamp(&r, "updated_at"),
        );
        let old = r.get("id").unwrap_or_default();
        let id = nid("seances", Some(old)).unwrap_or_default();
        w.restore(Kind::Planned, "seances", old, &id, rec)?;
    }

    // Done sessions.
    for r in rows("realises") {
        let mut rec = Map::new();
        put(&mut rec, "day", r.date("jour").map(|d| json!(d)));
        put(
            &mut rec,
            "planned",
            nid("seances", r.get("seance_id")).map(|v| json!(v)),
        );
        put(
            &mut rec,
            "activity",
            r.get("activite_id").map(|a| tr(ACTIVITY, a)),
        );
        put(&mut rec, "title", text_of(r.get("titre")));
        put(&mut rec, "done", r.bool("fait").map(Value::from));
        put(&mut rec, "minutes", r.int("duree_min").map(|v| json!(v)));
        put(&mut rec, "difficulty", r.int("ressenti").map(|v| json!(v)));
        put(&mut rec, "pleasure", r.int("plaisir").map(|v| json!(v)));
        put(&mut rec, "remark", r.get("remarque").map(|v| json!(v)));
        put(&mut rec, "measures", r.json("mesures"));
        put(&mut rec, "detail", r.json("detail"));
        put(
            &mut rec,
            "watch_activity",
            r.get("ref_externe").map(|v| json!(v)),
        );
        put(
            &mut rec,
            "cause",
            r.get("cause").map(|c| {
                tr(
                    &[
                        ("fatigue", "fatigue"),
                        ("temps", "time"),
                        ("sante", "health"),
                        ("imprevu", "unexpected"),
                    ],
                    c,
                )
            }),
        );
        if let Some(m) = r.json("meteo").and_then(|m| m.as_object().cloned()) {
            let mut wv = convert(
                &m,
                &[
                    ("ciel", "sky", S),
                    ("heure", "at", S),
                    ("lieu", "place", S),
                    ("nuit", "night", S),
                    ("pluie_mm", "rain_mm", S),
                    ("rafales", "gusts_kmh", S),
                    ("vent", "wind_kmh", S),
                ],
            );
            // Felt temperature: one number, or two (start, end).
            match wv.remove("ressenti") {
                Some(Value::Array(a)) if matches!(a.as_slice(), [_] | [_, _]) => {
                    wv.insert("feels_like_c".into(), a[0].clone());
                    if let Some(end) = a.get(1) {
                        wv.insert("feels_like_end_c".into(), end.clone());
                    }
                }
                Some(Value::Number(n)) => {
                    wv.insert("feels_like_c".into(), Value::Number(n));
                }
                Some(other) => {
                    rec.insert("weather_feels_like".into(), other);
                }
                None => {}
            }
            let known = [
                "sky",
                "at",
                "place",
                "night",
                "rain_mm",
                "gusts_kmh",
                "wind_kmh",
                "feels_like_c",
                "feels_like_end_c",
            ];
            let others: Map<String, Value> = wv
                .iter()
                .filter(|(k, _)| !known.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            wv.retain(|k, _| known.contains(&k.as_str()));
            if !others.is_empty() {
                rec.insert("weather_other".into(), Value::Object(others));
            }
            rec.insert("weather".into(), Value::Object(wv));
        }
        meta(
            &mut rec,
            w.stamp(&r, "created_at"),
            w.stamp(&r, "updated_at"),
        );
        let old = r.get("id").unwrap_or_default();
        let id = nid("realises", Some(old)).unwrap_or_default();
        w.restore(Kind::Done, "realises", old, &id, rec)?;
    }

    // Questionnaires and their answers. "How are you?" answers become the fields
    // the new application reads; a zone answer is the pain score of that discomfort.
    let zone_answer = |k: &str, v: &Value| -> Option<Value> {
        let old = k.strip_prefix("zone-")?;
        Some(json!({"health": nid("faits", Some(old))?, "zone": zone_of.get(old)?, "score": v}))
    };
    let renumber = |m: &Map<String, Value>| -> Map<String, Value> {
        m.iter()
            .map(|(k, v)| {
                let nk = k
                    .strip_prefix("zone-")
                    .and_then(|old| nid("faits", Some(old)))
                    .map(|n| format!("zone-{n}"))
                    .unwrap_or_else(|| k.clone());
                (nk, v.clone())
            })
            .collect()
    };
    for r in rows("demandes") {
        let mut rec = Map::new();
        put(&mut rec, "date", r.date("pour_le").map(|d| json!(d)));
        put(
            &mut rec,
            "kind",
            r.get("genre").map(|g| tr(CHECKIN_KIND, g)),
        );
        put(&mut rec, "title", text_of(r.get("titre")));
        put(&mut rec, "questions", r.json("questions"));
        if let Some(a) = r.json("reponses").and_then(|v| v.as_object().cloned()) {
            let how = r.get("genre") == Some(HOW_ARE_YOU_KIND);
            // A question asked on another scale than the field's stays a plain answer:
            // its question, kept with it, says how to read it.
            let same_scale = |question: &str, field: &str| {
                let asked = rec
                    .get("questions")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .find(|q| q["id"] == question)
                    .and_then(|q| q["max"].as_f64());
                let field_top = SCALE_TOP.iter().find(|(f, _)| *f == field).map(|(_, t)| *t);
                asked.is_none() || asked == field_top
            };
            let (mut rest, mut zones, mut fields) = (Map::new(), vec![], Map::new());
            for (k, v) in a {
                if let Some(z) = zone_answer(&k, &v) {
                    zones.push(z);
                } else if let (true, Some(f)) =
                    (how, find(HOW_ARE_YOU, &k).filter(|f| same_scale(&k, f)))
                {
                    fields.insert(f.into(), v);
                } else {
                    rest.insert(k, v);
                }
            }
            rec.extend(fields);
            if !zones.is_empty() {
                rec.insert("zones".into(), Value::Array(zones));
            }
            if !rest.is_empty() {
                rec.insert("answers".into(), Value::Object(renumber(&rest)));
            }
        }
        put(
            &mut rec,
            "state",
            r.get("etat").map(|e| {
                tr(
                    &[
                        ("en-attente", "pending"),
                        ("repondue", "answered"),
                        ("annulee", "cancelled"),
                    ],
                    e,
                )
            }),
        );
        put(
            &mut rec,
            "done",
            nid("realises", r.get("realise_id")).map(|v| json!(v)),
        );
        put(&mut rec, "reason", r.get("raison").map(|v| json!(v)));
        put(&mut rec, "author", r.get("auteur").map(|v| json!(v)));
        put(
            &mut rec,
            "draft",
            r.json("brouillon")
                .and_then(|d| d.as_object().map(|o| Value::Object(renumber(o)))),
        );
        put(
            &mut rec,
            "details",
            r.json("precisions")
                .filter(|v| v.as_object().is_some_and(|o| !o.is_empty())),
        );
        if r.bool("remise") == Some(true) {
            rec.insert("postponed".into(), json!(true));
        }
        meta(
            &mut rec,
            w.stamp(&r, "created_at"),
            w.stamp(&r, "repondu_le"),
        );
        let old = r.get("id").unwrap_or_default();
        let id = nid("demandes", Some(old)).unwrap_or_default();
        w.restore(Kind::Checkin, "demandes", old, &id, rec)?;
    }

    for r in rows("conditions") {
        let mut rec = Map::new();
        put(&mut rec, "name", r.get("condition").map(|v| json!(v)));
        put(&mut rec, "start", r.date("debut").map(|v| json!(v)));
        put(&mut rec, "end", r.date("fin").map(|v| json!(v)));
        put(&mut rec, "detail", r.get("detail").map(|v| json!(v)));
        meta(
            &mut rec,
            r.date("debut").map(|d| format!("{d}T00:00:00")),
            None,
        );
        let old = r.get("id").unwrap_or_default();
        let id = nid("conditions", Some(old)).unwrap_or_default();
        w.restore(Kind::Condition, "conditions", old, &id, rec)?;
    }

    for r in rows("revisions") {
        let mut rec = Map::new();
        put(&mut rec, "by", r.get("auteur").map(|v| json!(v)));
        put(&mut rec, "reason", text_of(r.get("raison")));
        let mut changes = r.json("changements").unwrap_or(json!([]));
        for c in changes.as_array_mut().into_iter().flatten() {
            let old = c["seance"].as_i64().map(|i| i.to_string());
            if let Some(n) = nid("seances", old.as_deref()) {
                c["planned"] = json!(n);
            }
        }
        rec.insert("changes".into(), changes);
        put(&mut rec, "raised", r.bool("hausse").map(Value::from));
        meta(&mut rec, w.stamp(&r, "created_at"), None);
        let old = r.get("id").unwrap_or_default();
        let id = nid("revisions", Some(old)).unwrap_or_default();
        w.restore(Kind::Revision, "revisions", old, &id, rec)?;
    }

    for r in rows("periodes") {
        let mut rec = Map::new();
        put(&mut rec, "kind", r.get("genre").map(|v| json!(v)));
        put(&mut rec, "title", text_of(r.get("titre")));
        put(&mut rec, "start", r.date("debut").map(|v| json!(v)));
        put(&mut rec, "end", r.date("fin").map(|v| json!(v)));
        put(&mut rec, "text", text_of(r.get("texte")));
        put(
            &mut rec,
            "sort",
            r.get("sorte").map(|s| {
                tr(
                    &[
                        ("mise-en-route", "warm_up"),
                        ("progression", "progression"),
                        ("affutage", "taper"),
                        ("recuperation", "recovery"),
                    ],
                    s,
                )
            }),
        );
        meta(
            &mut rec,
            w.stamp(&r, "created_at"),
            w.stamp(&r, "updated_at"),
        );
        let old = r.get("id").unwrap_or_default();
        let id = nid("periodes", Some(old)).unwrap_or_default();
        w.restore(Kind::Cycle, "periodes", old, &id, rec)?;
    }

    for r in rows("fil") {
        let mut rec = Map::new();
        put(&mut rec, "from", r.get("auteur").map(|a| tr(WHO, a)));
        put(
            &mut rec,
            "kind",
            r.get("genre").map(|g| {
                tr(
                    &[
                        ("message", "message"),
                        ("mot", "word"),
                        ("analyse", "analysis"),
                        ("bilan-etape", "review"),
                        ("proposition", "proposal"),
                    ],
                    g,
                )
            }),
        );
        put(&mut rec, "text", text_of(r.get("texte")));
        put(
            &mut rec,
            "data",
            r.json("donnees")
                .filter(|v| v.as_object().is_some_and(|o| !o.is_empty())),
        );
        put(
            &mut rec,
            "done",
            nid("realises", r.get("realise_id")).map(|v| json!(v)),
        );
        put(
            &mut rec,
            "proposal_state",
            r.get("etat").map(|e| {
                tr(
                    &[
                        ("en-attente", "pending"),
                        ("acceptee", "accepted"),
                        ("refusee", "refused"),
                        ("perimee", "expired"),
                    ],
                    e,
                )
            }),
        );
        put(&mut rec, "answer", r.get("reponse").map(|v| json!(v)));
        put(
            &mut rec,
            "answered_at",
            w.stamp(&r, "repondu_le").map(|v| json!(v)),
        );
        meta(&mut rec, w.stamp(&r, "created_at"), None);
        let old = r.get("id").unwrap_or_default();
        let id = nid("fil", Some(old)).unwrap_or_default();
        w.restore(Kind::Message, "fil", old, &id, rec)?;
    }

    // Home place: a location fact; announcements already made are not made again.
    for r in rows("meteo_reglages") {
        let num = |c: &str| {
            r.get(c)
                .and_then(|v| v.parse::<f64>().ok())
                .map(|v| json!(v))
        };
        let mut content = Map::new();
        put(&mut content, "city", r.get("ville").map(|v| json!(v)));
        put(
            &mut content,
            "postal_code",
            r.get("ville_cp").map(|v| json!(v)),
        );
        put(&mut content, "latitude", num("ville_lat"));
        put(&mut content, "longitude", num("ville_lon"));
        if !w.zone.name.is_empty() {
            content.insert("timezone".into(), json!(w.zone.name));
        }
        put(
            &mut content,
            "thresholds",
            r.json("seuils")
                .filter(|v| v.as_object().is_some_and(|o| !o.is_empty())),
        );
        for (col, key) in [("ecartes", "dismissed"), ("annonces", "announced")] {
            let a = r.array(col);
            if !a.is_empty() {
                content.insert(key.into(), json!(a));
            }
        }
        // The rounded position is kept only if the person had turned it on.
        if r.bool("position") == Some(true) {
            put(&mut content, "position_latitude", num("position_lat"));
            put(&mut content, "position_longitude", num("position_lon"));
            put(
                &mut content,
                "position_at",
                w.stamp(&r, "position_le").map(|v| json!(v)),
            );
        }
        let mut rec = Map::new();
        rec.insert("rubric".into(), json!("location"));
        rec.insert("content".into(), Value::Object(content));
        rec.insert("said_by".into(), json!("person"));
        rec.insert("since".into(), json!(w.ctx.today().to_string()));
        meta(&mut rec, Some(w.ctx.stamp()), None);
        let id = w.store.ids.id();
        w.restore(Kind::Fact, "meteo_reglages", &user, &id, rec)?;
    }

    // The date the follow-up started (first event) is kept in the file's meta data.
    if let Some(first) = rows("a_faire")
        .iter()
        .filter_map(|r| w.stamp(r, "quand"))
        .min()
    {
        w.store
            .doc
            .loro
            .get_map(corpus_core::doc::META)
            .insert("followup_since", first.as_str())
            .map_err(|e| e.to_string())?;
        w.store.doc.commit(w.ctx, "migration.followup_since");
    }
    Ok(())
}

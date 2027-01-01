//! From the previous application's tables to one person file each.
//! Everything goes through the action catalogue (`record.restore`, author
//! "migration"). Values that do not fit the new fields are kept under
//! `extra`, so nothing is lost. Both sides are counted.

use crate::dump::{Row, Table};
use chrono::NaiveDateTime;
use corpus_core::actions::{Request, Response};
use corpus_core::ids::IdGen;
use corpus_core::{Author, Ctx, Kind, Store};
use serde::Serialize;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

// ---- identifiers of the previous application -> new identifiers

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
    ("tendon d'Achille", "achilles"),
    ("cheville", "ankle"),
    ("pied", "foot"),
    ("ailleurs", "elsewhere"),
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

fn map(table: &'static [(&'static str, &'static str)], v: &str) -> Option<&'static str> {
    table.iter().find(|(a, _)| *a == v).map(|(_, b)| *b)
}

/// How to convert one value.
#[derive(Clone, Copy)]
enum Conv {
    Same,
    Table(&'static [(&'static str, &'static str)]),
    Obj(&'static [(&'static str, &'static str, Conv)]),
    /// A list whose items are converted.
    List(&'static Conv),
}

/// Convert an object: known keys are renamed and converted; anything that does not fit goes to `extra`.
fn convert(
    src: &Map<String, Value>,
    spec: &[(&str, &str, Conv)],
) -> (Map<String, Value>, Map<String, Value>) {
    let (mut out, mut extra) = (Map::new(), Map::new());
    for (k, v) in src {
        if v.is_null() {
            continue;
        }
        match spec.iter().find(|(old, _, _)| old == k) {
            Some((_, new, conv)) => match value(v, conv) {
                Some(x) => {
                    out.insert((*new).into(), x);
                }
                None => {
                    extra.insert(k.clone(), v.clone());
                }
            },
            None => {
                extra.insert(k.clone(), v.clone());
            }
        }
    }
    (out, extra)
}

fn value(v: &Value, c: &Conv) -> Option<Value> {
    match c {
        Conv::Same => Some(v.clone()),
        Conv::Table(t) => v.as_str().and_then(|s| map(t, s)).map(|s| json!(s)),
        Conv::Obj(spec) => {
            let (o, extra) = convert(v.as_object()?, spec);
            let mut o = o;
            if !extra.is_empty() {
                o.insert("extra".into(), Value::Object(extra));
            }
            Some(Value::Object(o))
        }
        Conv::List(inner) => v
            .as_array()?
            .iter()
            .map(|x| value(x, inner))
            .collect::<Option<Vec<_>>>()
            .map(Value::Array),
    }
}

const S: Conv = Conv::Same;
const INTENTION: Conv = Conv::Table(&[
    ("progresser", "progress"),
    ("garder", "maintain"),
    ("entretenir", "maintain"),
    ("plaisir", "pleasure"),
]);
const LEVEL: Conv = Conv::Table(&[
    ("Débutant", "beginner"),
    ("Régulier", "regular"),
    ("Confirmé", "confirmed"),
]);
const SET_BY: Conv = Conv::Table(&[("personne", "person"), ("coach", "coach"), ("appli", "app")]);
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

fn rubric_spec(rubric: &str) -> Option<&'static [(&'static str, &'static str, Conv)]> {
    Some(match rubric {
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
            ("intention", "intention", INTENTION),
            ("priorite", "rank", S),
            ("niveau", "level", LEVEL),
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
            ("echeance_fixee_par", "deadline_set_by", SET_BY),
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
            ("zone", "zone", Conv::Table(ZONE)),
            (
                "cote",
                "side",
                Conv::Table(&[
                    ("gauche", "left"),
                    ("droite", "right"),
                    ("les-deux", "both"),
                    ("deux", "both"),
                ]),
            ),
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
        _ => return None,
    })
}

/// A session tree: French keys and quantity ids -> new ones.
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
                        let id = map(QUANTITY, qk).unwrap_or(qk.as_str()).to_string();
                        let val = match (qk.as_str(), qv.as_str().and_then(|s| map(INTENSITY, s))) {
                            ("intensite", Some(i)) => json!(i),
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
    /// Rows taken per table.
    pub taken: BTreeMap<String, usize>,
    /// Records written per kind, counted by reopening the written file.
    pub written: BTreeMap<String, usize>,
    pub watch_files: usize,
    /// Values kept under `extra` because they did not fit a new field.
    pub kept_as_extra: usize,
}

#[derive(Default, Serialize, Debug)]
pub struct Report {
    pub people: Vec<PersonReport>,
    /// Per table: rows read, rows taken, and why the others are not.
    pub tables: BTreeMap<String, TableReport>,
    /// Shared knowledge in the database that the shipped data lacks (table -> ids).
    pub knowledge_missing: BTreeMap<String, Vec<String>>,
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
    ("modeles_questions", "migrate-why-knowledge"),
    ("regles", "migrate-why-knowledge"),
    ("biblio_references", "migrate-why-knowledge"),
    ("biblio_recommendations", "migrate-why-knowledge"),
    ("biblio_revisions", "migrate-why-knowledge"),
    ("exercice_revisions", "migrate-why-knowledge"),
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

struct Writer<'a> {
    store: Store,
    ctx: &'a Ctx,
    report: PersonReport,
}

impl Writer<'_> {
    fn restore(&mut self, kind: Kind, id: &str, rec: Map<String, Value>) -> Result<(), String> {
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
        match r {
            Response::Done { .. } => Ok(()),
            other => Err(format!("{other:?}")),
        }
    }
    fn extra(&mut self, rec: &mut Map<String, Value>, extra: Map<String, Value>) {
        if !extra.is_empty() {
            self.report.kept_as_extra += extra.len();
            rec.insert("extra".into(), Value::Object(extra));
        }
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
    now: NaiveDateTime,
    device: &str,
    seed: Option<u64>,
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
            .filter(|id| !known(conv.and_then(|c| map(c, id)).unwrap_or(id)))
            .collect();
        if !missing.is_empty() {
            report.knowledge_missing.insert(table.into(), missing);
        }
    }
    let users: Vec<Row> = tables
        .get("users")
        .map(|t| t.rows().collect())
        .unwrap_or_default();
    for (i, u) in users.iter().enumerate() {
        let legacy = u.get("id").unwrap_or_default().to_string();
        let ctx = Ctx::new(now, Author::Migration, device);
        let ids = seed
            .map(|s| IdGen::seeded(s + i as u64))
            .unwrap_or_else(IdGen::from_os);
        let store = Store::create(None, &ctx, "", ids).map_err(|e| e.to_string())?;
        let mut w = Writer {
            store,
            ctx: &ctx,
            report: PersonReport {
                legacy_id: legacy.clone(),
                ..Default::default()
            },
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
        report.people.push(w.report);
    }
    if let Some(t) = report.tables.get_mut("users") {
        t.taken = users.len();
        t.not_taken_reason = "migrate-why-users".into();
    }
    if let Some(t) = report.tables.get_mut("fichiers_montre") {
        t.taken = report.people.iter().map(|p| p.watch_files).sum();
    }
    if let Some(t) = report.tables.get_mut("meteo_reglages") {
        t.taken = report
            .people
            .iter()
            .map(|p| p.taken.get("meteo_reglages").copied().unwrap_or_default())
            .sum();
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
    // New ids for every old row that others point to.
    let mut new_ids: HashMap<(&str, String), String> = HashMap::new();
    for t in ["faits", "seances", "realises", "demandes"] {
        for r in rows(t) {
            let id = w.store.ids.id();
            new_ids.insert((t, r.get("id").unwrap_or_default().to_string()), id);
        }
    }
    let nid = |t: &'static str, old: Option<&str>| {
        old.and_then(|o| new_ids.get(&(t, o.to_string())).cloned())
    };

    // Profile facts, with their history.
    let mut first_name_done = false;
    for r in rows("faits") {
        let old_rubric = r.get("rubrique").unwrap_or_default();
        let rubric = map(RUBRIC, old_rubric).unwrap_or("note");
        let src = r
            .json("contenu")
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        let mut rec = Map::new();
        let (mut content, mut extra) = match rubric_spec(rubric) {
            Some(spec) => convert(&src, spec),
            None => (src.clone(), Map::new()),
        };
        if map(RUBRIC, old_rubric).is_none() {
            extra.insert("rubric".into(), json!(old_rubric));
            content = Map::new();
            extra.insert("content".into(), Value::Object(src));
        }
        if rubric == "identity"
            && !first_name_done
            && let Some(n) = u.get("display_name")
        {
            content.insert("first_name".into(), json!(n));
            first_name_done = true;
        }
        rec.insert("rubric".into(), json!(rubric));
        rec.insert("content".into(), Value::Object(content));
        put(&mut rec, "text", r.get("texte").map(|t| json!(t)));
        put(&mut rec, "basis", r.get("appui").map(|t| json!(t)));
        put(
            &mut rec,
            "said_by",
            r.get("auteur")
                .map(|a| json!(if a == "personne" { "person" } else { a })),
        );
        put(
            &mut rec,
            "nature",
            r.get("nature")
                .and_then(|n| {
                    map(
                        &[
                            ("declare", "declared"),
                            ("mesure", "measured"),
                            ("observe", "observed"),
                            ("decide", "decided"),
                            ("convenu", "agreed"),
                        ],
                        n,
                    )
                })
                .map(|n| json!(n)),
        );
        put(&mut rec, "since", r.date("created_at").map(|d| json!(d)));
        put(
            &mut rec,
            "replaces",
            nid("faits", r.get("remplace")).map(|i| json!(i)),
        );
        if let Some(c) = r.stamp("clos_le") {
            rec.insert("closed_at".into(), json!(c));
            rec.insert(
                "close_reason".into(),
                json!(if r.get("remplace").is_some()
                    || rows("faits")
                        .iter()
                        .any(|o| o.get("remplace") == r.get("id"))
                {
                    "replaced"
                } else {
                    "closed"
                }),
            );
        }
        put(
            &mut rec,
            "close_note",
            r.get("clos_raison").map(|t| json!(t)),
        );
        meta(
            &mut rec,
            r.stamp("created_at"),
            r.stamp("clos_le").or(r.stamp("created_at")),
        );
        w.extra(&mut rec, extra);
        let id = nid("faits", r.get("id")).unwrap_or_default();
        w.restore(Kind::Fact, &id, rec)?;
        *w.report.taken.entry("faits".into()).or_default() += 1;
    }
    // The first name, when no identity fact exists.
    if !first_name_done && let Some(n) = u.get("display_name") {
        let mut rec = Map::new();
        rec.insert("rubric".into(), json!("identity"));
        rec.insert("content".into(), json!({ "first_name": n }));
        rec.insert("said_by".into(), json!("person"));
        put(&mut rec, "since", u.date("created_at").map(|d| json!(d)));
        meta(&mut rec, u.stamp("created_at"), None);
        let id = w.store.ids.id();
        w.restore(Kind::Fact, &id, rec)?;
    }

    // Planned sessions.
    for r in rows("seances") {
        let mut rec = Map::new();
        let mut extra = Map::new();
        let edit = |v: Value, at: &Option<String>| json!({ "m0": {"value": v, "supersedes": [], "at": at, "by": "migration"} });
        let at = r.stamp("updated_at");
        rec.insert("day_edits".into(), edit(json!(r.date("jour")), &at));
        if let Some(h) = r.get("heure") {
            rec.insert(
                "time_edits".into(),
                edit(json!(h.chars().take(5).collect::<String>()), &at),
            ); // fixed: "HH:MM"
        }
        put(&mut rec, "position", r.int("position").map(|v| json!(v)));
        if let Some(a) = r.get("activite_id") {
            match map(ACTIVITY, a) {
                Some(n) => put(&mut rec, "activity", Some(json!(n))),
                None => put(&mut extra, "activity", Some(json!(a))),
            }
        }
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
        rec.insert(
            "state".into(),
            json!(if r.get("etat") == Some("annulee") {
                "cancelled"
            } else {
                "planned"
            }),
        );
        put(
            &mut rec,
            "place",
            r.get("lieu")
                .and_then(|l| map(&[("dehors", "outdoor"), ("dedans", "indoor")], l))
                .map(|v| json!(v)),
        );
        rec.insert(
            "on_demand".into(),
            json!(r.bool("a_la_demande").unwrap_or(false)),
        );
        rec.insert("frozen".into(), json!(r.bool("fixe").unwrap_or(false)));
        rec.insert(
            "optional".into(),
            json!(r.bool("optionnelle").unwrap_or(false)),
        );
        if let Some(role) = r.get("role") {
            match map(
                &[
                    ("longue", "long"),
                    ("cle", "key"),
                    ("clé", "key"),
                    ("facile", "easy"),
                    ("alternance", "alternating"),
                    ("epreuve", "race"),
                    ("épreuve", "race"),
                    ("renforcement", "strength"),
                    ("recuperation", "recovery"),
                ],
                role,
            ) {
                Some(n) => put(&mut rec, "role", Some(json!(n))),
                None => {
                    rec.insert("role".into(), json!("other"));
                    extra.insert("role".into(), json!(role));
                }
            }
        }
        put(&mut extra, "before", r.json("avant"));
        meta(&mut rec, r.stamp("created_at"), r.stamp("updated_at"));
        w.extra(&mut rec, extra);
        w.restore(
            Kind::Planned,
            &nid("seances", r.get("id")).unwrap_or_default(),
            rec,
        )?;
        *w.report.taken.entry("seances".into()).or_default() += 1;
    }

    // Done sessions.
    for r in rows("realises") {
        let mut rec = Map::new();
        let mut extra = Map::new();
        put(&mut rec, "day", r.date("jour").map(|d| json!(d)));
        put(
            &mut rec,
            "planned",
            nid("seances", r.get("seance_id")).map(|v| json!(v)),
        );
        if let Some(a) = r.get("activite_id") {
            match map(ACTIVITY, a) {
                Some(n) => put(&mut rec, "activity", Some(json!(n))),
                None => put(&mut extra, "activity", Some(json!(a))),
            }
        }
        put(&mut rec, "title", text_of(r.get("titre")));
        rec.insert("done".into(), json!(r.bool("fait").unwrap_or(true)));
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
            r.get("cause")
                .and_then(|c| {
                    map(
                        &[
                            ("fatigue", "fatigue"),
                            ("temps", "time"),
                            ("sante", "health"),
                            ("santé", "health"),
                            ("imprevu", "unexpected"),
                            ("imprévu", "unexpected"),
                        ],
                        c,
                    )
                })
                .map(|v| json!(v)),
        );
        if let (Some(c), None) = (r.get("cause"), rec.get("cause")) {
            extra.insert("cause".into(), json!(c));
        }
        if let Some(m) = r.json("meteo").and_then(|m| m.as_object().cloned()) {
            let (wv, wx) = convert(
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
            let mut wv = wv;
            if !wx.is_empty() {
                wv.insert("extra".into(), Value::Object(wx));
            }
            rec.insert("weather".into(), Value::Object(wv));
        }
        meta(&mut rec, r.stamp("created_at"), r.stamp("updated_at"));
        w.extra(&mut rec, extra);
        w.restore(
            Kind::Done,
            &nid("realises", r.get("id")).unwrap_or_default(),
            rec,
        )?;
        *w.report.taken.entry("realises".into()).or_default() += 1;
    }

    // Questionnaires and answers; zone answers point to the new fact ids.
    for r in rows("demandes") {
        let mut rec = Map::new();
        let mut extra = Map::new();
        put(&mut rec, "date", r.date("pour_le").map(|d| json!(d)));
        put(
            &mut rec,
            "kind",
            r.get("genre")
                .and_then(|g| {
                    map(
                        &[
                            ("premiere-conversation", "first_conversation"),
                            ("decouverte", "discovery"),
                            ("bilan-seance", "session_review"),
                            ("nouvelles", "how_are_you"),
                            ("question", "question"),
                            ("point-etape", "milestone"),
                        ],
                        g,
                    )
                })
                .map(|v| json!(v)),
        );
        put(&mut rec, "title", text_of(r.get("titre")));
        put(&mut rec, "questions", r.json("questions"));
        if let Some(a) = r.json("reponses").and_then(|v| v.as_object().cloned()) {
            let mut ans = Map::new();
            for (k, v) in a {
                let nk = match k
                    .strip_prefix("zone-")
                    .and_then(|old| nid("faits", Some(old)))
                {
                    Some(n) => format!("zone-{n}"),
                    None => k,
                };
                ans.insert(nk, v);
            }
            rec.insert("answers".into(), Value::Object(ans));
        }
        put(
            &mut rec,
            "state",
            r.get("etat")
                .and_then(|e| {
                    map(
                        &[
                            ("en-attente", "pending"),
                            ("repondue", "answered"),
                            ("annulee", "cancelled"),
                        ],
                        e,
                    )
                })
                .map(|v| json!(v)),
        );
        put(
            &mut rec,
            "done",
            nid("realises", r.get("realise_id")).map(|v| json!(v)),
        );
        put(&mut extra, "reason", r.get("raison").map(|v| json!(v)));
        put(&mut extra, "author", r.get("auteur").map(|v| json!(v)));
        put(
            &mut extra,
            "answered_at",
            r.stamp("repondu_le").map(|v| json!(v)),
        );
        put(&mut extra, "draft", r.json("brouillon"));
        put(
            &mut extra,
            "details",
            r.json("precisions")
                .filter(|v| v.as_object().is_some_and(|o| !o.is_empty())),
        );
        if r.bool("remise") == Some(true) {
            extra.insert("postponed".into(), json!(true));
        }
        meta(&mut rec, r.stamp("created_at"), r.stamp("repondu_le"));
        w.extra(&mut rec, extra);
        w.restore(
            Kind::Checkin,
            &nid("demandes", r.get("id")).unwrap_or_default(),
            rec,
        )?;
        *w.report.taken.entry("demandes".into()).or_default() += 1;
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
        let id = w.store.ids.id();
        w.restore(Kind::Condition, &id, rec)?;
        *w.report.taken.entry("conditions".into()).or_default() += 1;
    }

    for r in rows("revisions") {
        let mut rec = Map::new();
        put(&mut rec, "by", r.get("auteur").map(|v| json!(v)));
        put(&mut rec, "reason", text_of(r.get("raison")));
        let mut changes = r.json("changements").unwrap_or(json!([]));
        for c in changes.as_array_mut().into_iter().flatten() {
            if let Some(n) = nid(
                "seances",
                c["seance"].as_i64().map(|i| i.to_string()).as_deref(),
            ) {
                c["planned"] = json!(n);
            }
        }
        rec.insert("changes".into(), changes);
        rec.insert("raised".into(), json!(r.bool("hausse").unwrap_or(false)));
        meta(&mut rec, r.stamp("created_at"), None);
        let id = w.store.ids.id();
        w.restore(Kind::Revision, &id, rec)?;
        *w.report.taken.entry("revisions".into()).or_default() += 1;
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
            r.get("sorte")
                .and_then(|s| {
                    map(
                        &[
                            ("mise-en-route", "warm_up"),
                            ("progression", "progression"),
                            ("affutage", "taper"),
                            ("recuperation", "recovery"),
                        ],
                        s,
                    )
                })
                .map(|v| json!(v)),
        );
        meta(&mut rec, r.stamp("created_at"), r.stamp("updated_at"));
        let id = w.store.ids.id();
        w.restore(Kind::Cycle, &id, rec)?;
        *w.report.taken.entry("periodes".into()).or_default() += 1;
    }

    for r in rows("fil") {
        let mut rec = Map::new();
        put(
            &mut rec,
            "from",
            r.get("auteur")
                .map(|a| json!(if a == "personne" { "person" } else { a })),
        );
        put(
            &mut rec,
            "kind",
            r.get("genre")
                .and_then(|g| {
                    map(
                        &[
                            ("message", "message"),
                            ("mot", "word"),
                            ("analyse", "analysis"),
                            ("bilan-etape", "review"),
                            ("proposition", "proposal"),
                        ],
                        g,
                    )
                })
                .map(|v| json!(v)),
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
            r.get("etat")
                .and_then(|e| {
                    map(
                        &[
                            ("en-attente", "pending"),
                            ("acceptee", "accepted"),
                            ("refusee", "refused"),
                            ("perimee", "expired"),
                        ],
                        e,
                    )
                })
                .map(|v| json!(v)),
        );
        put(&mut rec, "answer", r.get("reponse").map(|v| json!(v)));
        put(
            &mut rec,
            "answered_at",
            r.stamp("repondu_le").map(|v| json!(v)),
        );
        meta(&mut rec, r.stamp("created_at"), None);
        let id = w.store.ids.id();
        w.restore(Kind::Message, &id, rec)?;
        *w.report.taken.entry("fil".into()).or_default() += 1;
    }

    // Home place: a location fact; announcements already made are not made again.
    for r in rows("meteo_reglages") {
        let mut content = Map::new();
        put(&mut content, "city", r.get("ville").map(|v| json!(v)));
        put(
            &mut content,
            "postal_code",
            r.get("ville_cp").map(|v| json!(v)),
        );
        put(
            &mut content,
            "latitude",
            r.get("ville_lat")
                .and_then(|v| v.parse::<f64>().ok())
                .map(|v| json!(v)),
        );
        put(
            &mut content,
            "longitude",
            r.get("ville_lon")
                .and_then(|v| v.parse::<f64>().ok())
                .map(|v| json!(v)),
        );
        let mut extra = Map::new();
        put(
            &mut extra,
            "thresholds",
            r.json("seuils")
                .filter(|v| v.as_object().is_some_and(|o| !o.is_empty())),
        );
        let dismissed = r.array("ecartes");
        if !dismissed.is_empty() {
            extra.insert("dismissed".into(), json!(dismissed));
        }
        let announced = r.array("annonces");
        if !announced.is_empty() {
            extra.insert("announced".into(), json!(announced));
        }
        if r.bool("position") == Some(true) {
            put(
                &mut extra,
                "position_latitude",
                r.get("position_lat")
                    .and_then(|v| v.parse::<f64>().ok())
                    .map(|v| json!(v)),
            );
            put(
                &mut extra,
                "position_longitude",
                r.get("position_lon")
                    .and_then(|v| v.parse::<f64>().ok())
                    .map(|v| json!(v)),
            );
            put(
                &mut extra,
                "position_at",
                r.stamp("position_le").map(|v| json!(v)),
            );
        }
        let mut rec = Map::new();
        rec.insert("rubric".into(), json!("location"));
        rec.insert("content".into(), Value::Object(content));
        rec.insert("said_by".into(), json!("person"));
        meta(&mut rec, None, None);
        w.extra(&mut rec, extra);
        let id = w.store.ids.id();
        w.restore(Kind::Fact, &id, rec)?;
        *w.report.taken.entry("meteo_reglages".into()).or_default() += 1;
    }

    // The date the follow-up started (first event) is kept in the file's meta data.
    if let Some(first) = rows("a_faire")
        .iter()
        .filter_map(|r| r.stamp("quand"))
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

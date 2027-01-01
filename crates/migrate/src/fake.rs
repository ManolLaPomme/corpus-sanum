// fixed-file: fictitious test data (random ranges of invented rows, not settings)
//! A fictitious database in the previous application's dump format, to try
//! the migration. Every person, text and number is invented.
//!
//! For every row it writes, the generator also writes the record the new
//! application must hold after the migration, field by field, in its own
//! words (written here, not computed by the migration). References to other
//! rows are written `@{table:old id}`; a test resolves them with the ids the
//! migration reports.

#![allow(clippy::needless_range_loop)]

use chrono::{Duration, NaiveDate, NaiveDateTime};
use rand::{RngExt, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Default, Debug, Clone)]
pub struct Expected {
    /// Per person (legacy id): rows per table.
    pub rows: BTreeMap<String, BTreeMap<String, usize>>,
    /// Texts written, by person - to find them again after migration.
    pub texts: BTreeMap<String, Vec<String>>,
    /// Per person: the record each row must become (`table:old id` -> stored fields,
    /// without `person`; `extra_reasons` as message ids).
    pub records: BTreeMap<String, BTreeMap<String, Value>>,
    /// Per person: rows that must be set aside whole (`table:old id` -> reason id).
    pub set_aside: BTreeMap<String, BTreeMap<String, String>>,
    /// Rows that name no known person (`table:old id`).
    pub orphans: Vec<String>,
    /// Per person: health facts whose place names no known zone (old ids).
    pub zones_not_said: BTreeMap<String, Vec<String>>,
    /// Per person: the first `a_faire` instant, as a stamp.
    pub followup_since: BTreeMap<String, String>,
}

struct Copy {
    table: &'static str,
    cols: &'static [&'static str],
    rows: Vec<Vec<Option<String>>>,
}

fn esc(v: &Option<String>) -> String {
    match v {
        None => "\\N".into(),
        Some(s) => s
            .replace('\\', "\\\\")
            .replace('\t', "\\t")
            .replace('\n', "\\n")
            .replace('\r', "\\r"),
    }
}

fn arr(items: &[&str]) -> String {
    let inner: Vec<String> = items
        .iter()
        .map(|i| format!("\"{}\"", i.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect();
    format!("{{{}}}", inner.join(","))
}

fn s(v: impl ToString) -> Option<String> {
    Some(v.to_string())
}

/// Tricky texts: tabs, new lines, backslashes, quotes, accents, emoji.
const TRICKY: &[&str] = &[
    "Genou un peu raide\taprès la côte",
    "Première ligne\nseconde ligne",
    "Chemin C:\\entraînement\\notes",
    "Il a dit « vas-y » et \"encore\"",
    "Sortie 🏃 sous la pluie ☔",
    "Fin de ligne Windows\r\nsuite",
    "Tout simple",
];

/// Free places of a discomfort, with the zones and the side they say.
const PLACES: &[(&str, &[&str], Option<&str>)] = &[
    ("Genou, à gauche", &["knee"], Some("left")),
    ("Épaule droite", &["shoulder"], Some("right")),
    ("les deux chevilles", &["ankle"], Some("both")),
    ("Arrière de la cuisse gauche", &["back_thigh"], Some("left")),
    ("tendon d'Achille", &["achilles"], None),
    ("genoux et bas du dos", &["lower_back", "knee"], None),
    ("le cou", &["neck"], None),
    ("coude", &["elbow"], None),
    ("quelque part, je ne sais plus", &[], None),
];

/// Roles of a planned session: old value, role, rank in the week, key kind.
const ROLES: &[(&str, &str, i64, Option<&str>)] = &[
    ("longue", "long", 1, None),
    ("facile", "easy", 1, None),
    ("facile1", "easy", 2, None),
    ("footing", "easy", 1, None),
    ("force1", "strength", 2, None),
    ("alternance", "alternating", 1, None),
    ("epreuve", "race", 1, None),
    ("cle:courts", "key", 1, Some("short")),
    ("cle:cotes2", "key", 3, Some("hills")),
    ("cle:longs", "key", 1, Some("long")),
    ("cle:specifique", "key", 1, Some("specific")),
];

const FACT_COLS: &[&str] = &[
    "id",
    "user_id",
    "rubrique",
    "nature",
    "contenu",
    "texte",
    "appui",
    "auteur",
    "created_at",
    "remplace",
    "clos_le",
    "clos_raison",
];
const DONE_COLS: &[&str] = &[
    "id",
    "user_id",
    "jour",
    "seance_id",
    "activite_id",
    "titre",
    "fait",
    "duree_min",
    "ressenti",
    "remarque",
    "mesures",
    "detail",
    "ref_externe",
    "created_at",
    "updated_at",
    "plaisir",
    "meteo",
    "cause",
];

/// An instant: written in the dump (universal time, sometimes with another
/// offset), and the stamp the migration must write (universal time, as no zone is given).
struct Instant {
    dump: String,
    stamp: String,
    day: String,
}

fn instant(rng: &mut ChaCha8Rng, base: NaiveDateTime) -> Instant {
    let t = base + Duration::minutes(rng.random_range(0..600_000));
    let dump = if rng.random_range(0..4) == 0 {
        // Same instant, written with a +02 offset and a fraction of a second.
        format!(
            "{}.5+02",
            (t + Duration::hours(2)).format("%Y-%m-%d %H:%M:%S")
        )
    } else {
        format!("{}.123456+00", t.format("%Y-%m-%d %H:%M:%S"))
    };
    Instant {
        dump,
        stamp: t.format("%Y-%m-%dT%H:%M:%S").to_string(),
        day: t.date().to_string(),
    }
}

/// Put `extra` (field -> value) and `extra_reasons` (field -> reason id) in an expected record.
fn kept(e: &mut Value, field: &str, value: Value, reason: &str) {
    e["extra"][field] = value;
    e["extra_reasons"][field] = json!(reason);
}

fn meta(e: &mut Value, created: &str, updated: &str) {
    e["created_at"] = json!(created);
    e["created_by"] = json!("migration");
    e["updated_at"] = json!(updated);
    e["updated_by"] = json!("migration");
}

pub fn generate(people: usize, seed: u64) -> (String, Expected) {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let mut exp = Expected::default();
    let mut t: BTreeMap<&str, Copy> = BTreeMap::new();
    let mut add = |table: &'static str, cols: &'static [&'static str], row: Vec<Option<String>>| {
        t.entry(table)
            .or_insert(Copy {
                table,
                cols,
                rows: vec![],
            })
            .rows
            .push(row);
    };
    let mut next_id = 1000;
    let mut id = || {
        next_id += 1;
        next_id
    };
    let base = NaiveDate::from_ymd_opt(2025, 6, 1)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap();
    for p in 0..people {
        let user = format!("person-{p}");
        let mut count: BTreeMap<String, usize> = BTreeMap::new();
        let mut records: BTreeMap<String, Value> = BTreeMap::new();
        let mut aside: BTreeMap<String, String> = BTreeMap::new();
        let mut texts = vec![];
        let mut text = |rng: &mut ChaCha8Rng, tag: &str| {
            let t = format!(
                "{} [{tag}-{}]",
                TRICKY[rng.random_range(0..TRICKY.len())],
                rng.random_range(0..1_000_000)
            );
            texts.push(t.clone());
            t
        };
        let created = instant(&mut rng, base);
        let first_name = format!("Prénom{p}");
        add(
            "users",
            &[
                "id",
                "email",
                "display_name",
                "password_hash",
                "is_admin",
                "created_at",
                "verrou_minutes",
            ],
            vec![
                s(&user),
                s(format!("{user}-adresse-fictive")),
                s(&first_name),
                None,
                s("f"),
                s(&created.dump),
                s(5),
            ],
        );

        // ---- facts: every rubric, some replaced (history), some closed.
        struct Fact {
            rubrique: &'static str,
            old: Value,
            rubric: &'static str,
            content: Value,
            kept: Vec<(String, Value, &'static str)>,
        }
        let level = [
            ("Débutant", Some("beginner")),
            ("Régulier", Some("regular")),
            ("Confirmé", Some("confirmed")),
            ("Intermédiaire", None),
        ][rng.random_range(0..4)];
        let sex = [
            ("femme", "female"),
            ("homme", "male"),
            ("H", "male"),
            ("autre", "other"),
        ][rng.random_range(0..4)];
        let (priority, continuous) = (rng.random_range(1..4), rng.random_range(200..9000));
        let main_goal = id();
        let (km, elevation, minutes) = (
            rng.random_range(50..4200) as f64 / 10.0,
            rng.random_range(0..3000),
            rng.random_range(60..600),
        );
        let bad_days = rng.random_range(0..4) == 0;
        let days: Vec<i64> = if bad_days {
            vec![0, 6]
        } else {
            (1..=7).filter(|_| rng.random_range(0..2) == 0).collect()
        };
        let place = PLACES[rng.random_range(0..PLACES.len())];
        let side_field = rng.random_range(0..3) == 0;
        let mut facts: Vec<(Option<i64>, Fact)> = vec![
            (
                None,
                Fact {
                    rubrique: "identite",
                    old: json!({"naissance": "1990-05-17", "sexe": sex.0}),
                    rubric: "identity",
                    content: json!({"birth_date": "1990-05-17", "sex": sex.1}),
                    kept: vec![],
                },
            ),
            (
                None,
                Fact {
                    rubrique: "activite",
                    old: json!({"activite": "course", "intention": "progresser", "niveau": level.0, "priorite": priority, "depart": {"au": "2026-01-10", "continu_m": continuous, "doigts_sensibles": false}, "pratiques": ["Route"], "place": "parc"}),
                    rubric: "activity",
                    content: {
                        let mut c = json!({"activity": "running", "intention": "progress", "rank": priority, "start": {"as_of": "2026-01-10", "continuous_m": continuous, "sensitive_fingers": false}, "practices": ["Route"]});
                        if let Some(l) = level.1 {
                            c["level"] = json!(l);
                        }
                        c
                    },
                    kept: {
                        let mut k = vec![(
                            "content.place".to_string(),
                            json!("parc"),
                            "refused-field-unknown",
                        )];
                        if level.1.is_none() {
                            k.push((
                                "content.level".into(),
                                json!(level.0),
                                "refused-field-value",
                            ));
                        }
                        k
                    },
                },
            ),
            (
                None,
                Fact {
                    rubrique: "activite",
                    old: json!({"activite": "escalade", "intention": "plaisir", "niveau": "Débutant", "cotation": "5+", "couleur": "#3366ff"}),
                    rubric: "activity",
                    content: json!({"activity": "climbing", "intention": "pleasure", "level": "beginner", "grade": "5+", "color": "#3366ff"}),
                    kept: vec![],
                },
            ),
            (
                Some(main_goal),
                Fact {
                    rubrique: "objectif",
                    old: json!({"intitule": "Marathon fictif", "echeance": "2027-10-03", "precision": "mois", "activite": "course", "importance": "principal", "statut": "en-cours", "epreuve": true, "distance_km": km, "denivele_m": elevation, "temps_min": minutes, "echeance_fixee_par": "coach"}),
                    rubric: "goal",
                    content: json!({"title": "Marathon fictif", "deadline": "2027-10-03", "precision": "month", "activity": "running", "importance": "main", "status": "ongoing", "is_race": true, "distance_km": km, "elevation_m": elevation, "target_minutes": minutes, "deadline_set_by": "coach"}),
                    kept: vec![],
                },
            ),
            (
                None,
                Fact {
                    rubrique: "objectif",
                    old: json!({"intitule": "Semi fictif", "echeance": "2027-04-18", "activite": "course", "importance": "secondaire", "statut": "atteint", "jalon_de": main_goal}),
                    rubric: "goal",
                    content: json!({"title": "Semi fictif", "deadline": "2027-04-18", "activity": "running", "importance": "secondary", "status": "achieved"}),
                    kept: vec![(
                        "content.milestone_of".into(),
                        json!(format!("@{{faits:{main_goal}}}")),
                        "refused-field-unknown",
                    )],
                },
            ),
            (
                None,
                Fact {
                    rubrique: "disponibilite",
                    old: json!({"jours": days, "seances_max": 4, "creneaux": [{"jour": 2, "debut": "18:00", "fin": "19:30"}, {"jour": 6, "debut": "09:00", "fin": "12:00"}]}),
                    rubric: "availability",
                    content: {
                        let mut c = json!({"max_sessions": 4, "slots": [{"day": 2, "start": "18:00", "end": "19:30"}, {"day": 6, "start": "09:00", "end": "12:00"}]});
                        if !bad_days {
                            c["days"] = json!(days);
                        }
                        c
                    },
                    kept: if bad_days {
                        vec![("content.days".into(), json!(days), "refused-field-range")]
                    } else {
                        vec![]
                    },
                },
            ),
            (
                None,
                Fact {
                    rubrique: "fond",
                    old: json!({"activite": "velo", "jours": [1, 2, 3, 4, 5], "duree_min": 25, "intitule": "Vélo au travail", "ressenti": 2}),
                    rubric: "commute",
                    content: json!({"activity": "cycling", "days": [1, 2, 3, 4, 5], "minutes": 25, "title": "Vélo au travail", "feeling": 2}),
                    kept: vec![],
                },
            ),
            (
                None,
                Fact {
                    rubrique: "sante",
                    old: {
                        let mut c = json!({"genre": "gene", "zone": place.0, "etat": "surveillee", "intitule": "Gêne", "consignes": "Éviter les descentes"});
                        if side_field {
                            c["cote"] = json!("droite");
                        }
                        c
                    },
                    rubric: "health",
                    content: {
                        let mut c = json!({"kind": "discomfort", "zone": place.1.first().copied().unwrap_or("unspecified"), "zone_text": place.0, "state": "watched", "title": "Gêne", "instructions": "Éviter les descentes"});
                        if place.1.len() > 1 {
                            c["other_zones"] = json!(place.1[1..]);
                        }
                        match (side_field, place.2) {
                            (true, _) => c["side"] = json!("right"),
                            (false, Some(x)) => c["side"] = json!(x),
                            _ => {}
                        }
                        c
                    },
                    kept: vec![],
                },
            ),
            (
                None,
                Fact {
                    rubrique: "moyen",
                    old: json!({"genre": "materiel", "intitule": "Haltères", "charge_kg": 8.5}),
                    rubric: "means",
                    content: json!({"kind": "equipment", "title": "Haltères", "load_kg": 8.5}),
                    kept: vec![],
                },
            ),
            (
                None,
                Fact {
                    rubrique: "a-la-demande",
                    old: json!({"nom": "Vacances ski", "activite": "ski-alpin", "du": "2027-02-10", "au": "2027-02-17"}),
                    rubric: "period",
                    content: json!({"name": "Vacances ski", "activity": "alpine_skiing", "from": "2027-02-10", "to": "2027-02-17"}),
                    kept: vec![],
                },
            ),
            (
                None,
                Fact {
                    rubrique: "a-la-demande",
                    old: json!({"du": "2027-03-01", "au": "2027-03-05"}),
                    rubric: "period",
                    content: json!({"from": "2027-03-01", "to": "2027-03-05"}),
                    kept: vec![],
                },
            ),
            (
                None,
                Fact {
                    rubrique: "note",
                    old: json!({}),
                    rubric: "note",
                    content: json!({}),
                    kept: vec![],
                },
            ),
            (
                None,
                Fact {
                    rubrique: "vie",
                    old: json!({"rythme": "bureau", "sommeil": "court", "motivations": ["santé", "plaisir"]}),
                    rubric: "lifestyle",
                    content: json!({"rythme": "bureau", "sommeil": "court", "motivations": ["santé", "plaisir"]}),
                    kept: vec![],
                },
            ),
            (
                None,
                Fact {
                    rubrique: "preference",
                    old: json!({"sujet": "heure", "valeur": "matin"}),
                    rubric: "preference",
                    content: json!({"sujet": "heure", "valeur": "matin"}),
                    kept: vec![],
                },
            ),
            (
                None,
                Fact {
                    rubrique: "consigne",
                    old: json!({"regle": "pas plus de 3 jours de suite"}),
                    rubric: "instruction",
                    content: json!({"regle": "pas plus de 3 jours de suite"}),
                    kept: vec![],
                },
            ),
            (
                None,
                Fact {
                    rubrique: "suivi",
                    old: json!({"questionnaire": "court"}),
                    rubric: "followup",
                    content: json!({"questionnaire": "court"}),
                    kept: vec![],
                },
            ),
            (
                None,
                Fact {
                    rubrique: "ancienne-rubrique",
                    old: json!({"x": 1}),
                    rubric: "note",
                    content: json!({}),
                    kept: vec![
                        (
                            "old_rubric".into(),
                            json!("ancienne-rubrique"),
                            "refused-field-unknown",
                        ),
                        (
                            "old_content".into(),
                            json!({"x": 1}),
                            "refused-field-unknown",
                        ),
                    ],
                },
            ),
        ];
        let identity_closed = rng.random_range(0..3) == 0;
        let mut health_id = 0;
        let mut zone_of_health = "unspecified";
        for (given, f) in facts.drain(..) {
            let fid = given.unwrap_or_else(&mut id);
            let txt = text(&mut rng, "fait");
            let at = instant(&mut rng, base);
            let is_identity = f.rubrique == "identite";
            let closed = if is_identity {
                identity_closed
            } else {
                rng.random_range(0..4) == 0
            };
            let replaced = !closed && !is_identity && rng.random_range(0..3) == 0;
            let nature = [
                ("declare", "declared"),
                ("decide", "decided"),
                ("convenu", "agreed"),
                ("mesure", "measured"),
                ("observe", "observed"),
            ][rng.random_range(0..5)];
            let said = [("personne", "person"), ("coach", "coach")][rng.random_range(0..2)];
            let end = instant(&mut rng, base + Duration::days(500));
            add(
                "faits",
                FACT_COLS,
                vec![
                    s(fid),
                    s(&user),
                    s(f.rubrique),
                    s(nature.0),
                    s(f.old.to_string()),
                    s(&txt),
                    None,
                    s(said.0),
                    s(&at.dump),
                    None,
                    if closed || replaced {
                        s(&end.dump)
                    } else {
                        None
                    },
                    if closed { s("plus vrai") } else { None },
                ],
            );
            *count.entry("faits".into()).or_default() += 1;
            let mut content = f.content.clone();
            if is_identity && !closed {
                content["first_name"] = json!(first_name);
            }
            if f.rubrique == "sante" {
                health_id = fid;
                zone_of_health = place.1.first().copied().unwrap_or("unspecified");
                if place.1.is_empty() {
                    exp.zones_not_said
                        .entry(user.clone())
                        .or_default()
                        .push(fid.to_string());
                }
            }
            let mut e = json!({"rubric": f.rubric, "content": content, "text": txt, "said_by": said.1, "nature": nature.1, "since": at.day});
            for (field, v, why) in &f.kept {
                kept(&mut e, field, v.clone(), why);
            }
            if closed || replaced {
                e["closed_at"] = json!(end.stamp);
                e["close_reason"] = json!(if replaced { "replaced" } else { "closed" });
            }
            if closed {
                kept(
                    &mut e,
                    "close_note",
                    json!("plus vrai"),
                    "refused-field-unknown",
                );
            }
            meta(
                &mut e,
                &at.stamp,
                if closed || replaced {
                    &end.stamp
                } else {
                    &at.stamp
                },
            );
            records.insert(format!("faits:{fid}"), e);
            // A replacement chain: the old version is closed, the new one points to it.
            if replaced {
                let nid = id();
                let txt2 = text(&mut rng, "fait");
                add(
                    "faits",
                    FACT_COLS,
                    vec![
                        s(nid),
                        s(&user),
                        s(f.rubrique),
                        s("declare"),
                        s(f.old.to_string()),
                        s(&txt2),
                        s("dit au téléphone"),
                        s("personne"),
                        s(&end.dump),
                        s(fid),
                        None,
                        None,
                    ],
                );
                *count.entry("faits".into()).or_default() += 1;
                let mut e = json!({"rubric": f.rubric, "content": f.content, "text": txt2, "basis": "dit au téléphone", "said_by": "person", "nature": "declared", "since": end.day, "replaces": format!("@{{faits:{fid}}}")});
                for (field, v, why) in &f.kept {
                    kept(&mut e, field, v.clone(), why);
                }
                meta(&mut e, &end.stamp, &end.stamp);
                records.insert(format!("faits:{nid}"), e);
            }
        }
        if identity_closed {
            let mut e = json!({"rubric": "identity", "content": {"first_name": first_name}, "said_by": "person", "since": created.day});
            meta(&mut e, &created.stamp, &created.stamp);
            records.insert(format!("users:{user}"), e);
        }

        // ---- planned sessions
        let n_sessions = rng.random_range(5..30);
        let mut seance_ids = vec![];
        for k in 0..n_sessions {
            let sid = id();
            seance_ids.push(sid);
            let known_intensity = rng.random_range(0..4) != 0;
            let (old_i, new_i) = if known_intensity {
                (json!("Facile"), json!("easy"))
            } else {
                (json!("Très facile"), json!({"text": "Très facile"}))
            };
            let contenu = json!({"etapes": [{"consigne": "Échauffement", "grandeurs": {"duree": 10.0, "intensite": old_i}}, {"fois": 4, "etapes": [{"exercice": "lignes-droites", "grandeurs": {"repetitions": 5.0, "repos": 60.0}}]}]});
            let content = json!({"steps": [{"instruction": "Échauffement", "quantities": {"duration": 10.0, "intensity": new_i}}, {"times": 4, "steps": [{"exercise": "lignes-droites", "quantities": {"repetitions": 5.0, "rest": 60.0}}]}]});
            let day = (NaiveDate::from_ymd_opt(2026, 9, 1).unwrap() + Duration::days(k as i64 * 2))
                .to_string();
            let hour =
                (k % 2 == 0).then(|| format!("{:02}:{:02}:00", 6 + k % 14, [0, 15, 30, 45][k % 4]));
            let activity = [
                ("course", Some("running")),
                ("velo", Some("cycling")),
                ("renforcement", Some("strength")),
                ("natation", Some("swimming")),
                ("patinage", None),
            ][rng.random_range(0..5)];
            let (title, reason) = (text(&mut rng, "titre"), text(&mut rng, "raison"));
            let (dur, difficulty) = (rng.random_range(20..120), rng.random_range(0..13));
            let cancelled = k % 9 == 0;
            let outdoor = rng.random_range(0..2) == 0;
            let (on_demand, frozen, optional) = (k % 7 == 0, k % 3 == 0, k % 5 == 0);
            let bad_role = rng.random_range(0..8) == 0;
            let role = ROLES[rng.random_range(0..ROLES.len())];
            let role_old = if bad_role { "bizarre" } else { role.0 };
            let before = (k % 6 == 0).then(|| json!({"duree": 40}));
            let (c, u) = (
                instant(&mut rng, base),
                instant(&mut rng, base + Duration::days(400)),
            );
            add(
                "seances",
                &[
                    "id",
                    "user_id",
                    "jour",
                    "position",
                    "activite_id",
                    "titre",
                    "raison",
                    "duree_prevue_min",
                    "contenu",
                    "etat",
                    "created_at",
                    "updated_at",
                    "heure",
                    "lieu",
                    "difficulte_attendue",
                    "a_la_demande",
                    "avant",
                    "role",
                    "fixe",
                    "optionnelle",
                ],
                vec![
                    s(sid),
                    s(&user),
                    s(&day),
                    s(k % 3),
                    s(activity.0),
                    s(&title),
                    s(&reason),
                    s(dur),
                    s(contenu.to_string()),
                    s(if cancelled { "annulee" } else { "prevue" }),
                    s(&c.dump),
                    s(&u.dump),
                    hour.clone(),
                    s(if outdoor { "dehors" } else { "dedans" }),
                    s(difficulty),
                    s(if on_demand { "t" } else { "f" }),
                    before.as_ref().map(|b| b.to_string()),
                    s(role_old),
                    s(if frozen { "t" } else { "f" }),
                    s(if optional { "t" } else { "f" }),
                ],
            );
            *count.entry("seances".into()).or_default() += 1;
            let edit = |v: &str| json!({"m0": {"value": v, "supersedes": [], "at": u.stamp, "by": "migration"}});
            let mut e = json!({"day_edits": edit(&day), "position": k % 3, "title": {"text": title}, "reason": {"text": reason},
                "minutes": dur, "content": content, "state": if cancelled { "cancelled" } else { "planned" },
                "place": if outdoor { "outdoor" } else { "indoor" }, "on_demand": on_demand, "frozen": frozen, "optional": optional,
                "role_rank": role.2});
            if let Some(h) = &hour {
                e["time_edits"] = edit(&h[..5]);
            }
            match activity.1 {
                Some(a) => e["activity"] = json!(a),
                None => kept(&mut e, "activity", json!(activity.0), "refused-field-value"),
            }
            if difficulty <= 10 {
                e["difficulty"] = json!(difficulty);
            } else {
                kept(
                    &mut e,
                    "difficulty",
                    json!(difficulty),
                    "refused-field-range",
                );
            }
            if bad_role {
                kept(&mut e, "role", json!("bizarre"), "refused-field-value");
                e["role_rank"] = json!(1);
            } else {
                e["role"] = json!(role.1);
                if let Some(kk) = role.3 {
                    e["key_kind"] = json!(kk);
                }
            }
            if let Some(b) = before {
                kept(&mut e, "before", b, "refused-field-unknown");
            }
            meta(&mut e, &c.stamp, &u.stamp);
            records.insert(format!("seances:{sid}"), e);
        }

        // ---- done sessions (each for one planned session: one note per session)
        let n_done = rng.random_range(3..n_sessions);
        let mut done_ids = vec![];
        for k in 0..n_done {
            let did = id();
            done_ids.push(did);
            let done = k % 6 != 0;
            let (dur, effort, pleasure) = (
                rng.random_range(20..150),
                rng.random_range(0..11),
                rng.random_range(0..11),
            );
            let remark = text(&mut rng, "remarque");
            let watch = (k % 2 == 0).then(|| format!("watch-{p}-{k}"));
            let day = (NaiveDate::from_ymd_opt(2026, 9, 1).unwrap() + Duration::days(k as i64 * 2))
                .to_string();
            let two = rng.random_range(0..2) == 0;
            let (f1, f2) = (rng.random_range(-5..30), rng.random_range(-5..30));
            let felt = if two { json!([f1, f2]) } else { json!(f1) };
            let cause = [
                ("fatigue", "fatigue"),
                ("temps", "time"),
                ("sante", "health"),
                ("imprevu", "unexpected"),
            ][rng.random_range(0..4)];
            let (c, u) = (
                instant(&mut rng, base),
                instant(&mut rng, base + Duration::days(400)),
            );
            add("realises", DONE_COLS,
                vec![s(did), s(&user), s(&day), s(seance_ids[k]), s("course"), s("Footing"), s(if done { "t" } else { "f" }), s(dur), s(effort),
                     s(&remark), s(json!({"fc_moyenne": 142}).to_string()), s(json!([{"chemin": "2.1", "tour": 1, "repetitions": 5}]).to_string()),
                     watch.clone(), s(&c.dump), s(&u.dump), s(pleasure),
                     s(json!({"ciel": "couvert", "heure": "18:00", "lieu": "Ville fictive", "nuit": false, "pluie_mm": 0.4, "rafales": 35, "ressenti": felt, "vent": 15}).to_string()),
                     if done { None } else { s(cause.0) }]);
            *count.entry("realises".into()).or_default() += 1;
            let mut weather = json!({"sky": "couvert", "at": "18:00", "place": "Ville fictive", "night": false, "rain_mm": 0.4, "gusts_kmh": 35, "wind_kmh": 15, "feels_like_c": f1});
            if two {
                weather["feels_like_end_c"] = json!(f2);
            }
            let mut e = json!({"day": day, "planned": format!("@{{seances:{}}}", seance_ids[k]), "activity": "running", "title": {"text": "Footing"},
                "done": done, "minutes": dur, "difficulty": effort, "pleasure": pleasure, "remark": remark,
                "measures": {"fc_moyenne": 142}, "detail": [{"chemin": "2.1", "tour": 1, "repetitions": 5}], "weather": weather});
            if let Some(w) = &watch {
                e["watch_activity"] = json!(w);
            }
            if !done {
                e["cause"] = json!(cause.1);
            }
            meta(&mut e, &c.stamp, &u.stamp);
            records.insert(format!("realises:{did}"), e);
            if let Some(w) = watch {
                let bytes: Vec<u8> = (0..rng.random_range(10..200))
                    .map(|_| rng.random_range(0..=255u8))
                    .collect();
                let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
                add(
                    "fichiers_montre",
                    &["user_id", "ref_externe", "sport", "contenu", "recu_le"],
                    vec![s(&user), s(w), s(100), s(format!("\\x{hex}")), s(&c.dump)],
                );
                *count.entry("fichiers_montre".into()).or_default() += 1;
            }
        }
        // A session noted in the future cannot be: set aside whole, with its reason.
        let future = id();
        add(
            "realises",
            DONE_COLS,
            vec![
                s(future),
                s(&user),
                s("2031-01-01"),
                None,
                s("course"),
                None,
                s("t"),
                s(30),
                s(5),
                None,
                None,
                None,
                None,
                s(&created.dump),
                s(&created.dump),
                s(5),
                None,
                None,
            ],
        );
        *count.entry("realises".into()).or_default() += 1;
        aside.insert(
            format!("realises:{future}"),
            "refused-done-in-future".into(),
        );

        // ---- questionnaires
        for k in 0..rng.random_range(1..12) {
            let did = id();
            let kind = [
                ("nouvelles", "how_are_you"),
                ("bilan-seance", "session_review"),
                ("question", "question"),
            ][k % 3];
            let (c, answered) = (
                instant(&mut rng, base),
                instant(&mut rng, base + Duration::days(400)),
            );
            let mut e = json!({"date": format!("2026-10-{:02}", 1 + k % 28), "kind": kind.1, "title": {"text": "Comment ça va ?"},
                "questions": [{"id": "forme", "genre": "echelle", "texte": "Ta forme ?"}], "state": "answered"});
            let answers = if kind.0 == "nouvelles" {
                let (form, sleep, mood, pain, zone, word) = (
                    rng.random_range(1..8),
                    rng.random_range(1..6),
                    rng.random_range(1..6),
                    rng.random_range(0..11),
                    rng.random_range(0..11),
                    text(&mut rng, "mot"),
                );
                if form <= 5 {
                    e["form"] = json!(form);
                } else {
                    kept(&mut e, "form", json!(form), "refused-field-range");
                }
                e["sleep"] = json!(sleep);
                e["mood"] = json!(mood);
                e["general_pain"] = json!(pain);
                e["word"] = json!(word);
                if k % 9 == 0 {
                    // Asked on another scale: it must not enter the field, even when it would fit.
                    let question = json!({"id": "moral", "genre": "echelle", "texte": "Ton moral ?", "min": 0, "max": 10});
                    e["questions"].as_array_mut().unwrap().push(question);
                    e.as_object_mut().unwrap().remove("mood");
                }
                e["zones"] = json!([{"health": format!("@{{faits:{health_id}}}"), "zone": zone_of_health, "score": zone}]);
                let mut a = json!({"forme": form, "sommeil": sleep, "moral": mood, "douleur": pain, (format!("zone-{health_id}")): zone, "mot": word});
                if k % 2 == 0 {
                    let tired = rng.random_range(0..11);
                    a["fatigue"] = json!(tired);
                    e["fatigue"] = json!(tired);
                    a["q-coach"] = json!("oui");
                    e["answers"] = json!({"q-coach": "oui"});
                }
                if k % 9 == 0 {
                    e["answers"]["moral"] = json!(mood);
                }
                a
            } else {
                let a = json!({"q-libre": text(&mut rng, "reponse")});
                e["answers"] = a.clone();
                a
            };
            if k % 4 == 0 {
                e["done"] = json!(format!("@{{realises:{}}}", done_ids[0]));
            }
            kept(&mut e, "author", json!("appli"), "refused-field-unknown");
            let draft = k % 3 == 1;
            if draft {
                kept(
                    &mut e,
                    "draft",
                    json!({(format!("zone-@{{faits:{health_id}}}")): "6"}),
                    "refused-field-unknown",
                );
            }
            let postponed = k % 5 == 2;
            if postponed {
                kept(&mut e, "postponed", json!(true), "refused-field-unknown");
            }
            let reason = (k % 4 == 1).then(|| text(&mut rng, "raison-demande"));
            if let Some(r) = &reason {
                kept(&mut e, "reason", json!(r), "refused-field-unknown");
            }
            meta(&mut e, &c.stamp, &answered.stamp);
            add(
                "demandes",
                &[
                    "id",
                    "user_id",
                    "genre",
                    "titre",
                    "raison",
                    "questions",
                    "auteur",
                    "pour_le",
                    "created_at",
                    "etat",
                    "reponses",
                    "repondu_le",
                    "realise_id",
                    "brouillon",
                    "precisions",
                    "remise",
                ],
                vec![
                    s(did),
                    s(&user),
                    s(kind.0),
                    s("Comment ça va ?"),
                    reason,
                    s(e["questions"].to_string()),
                    s("appli"),
                    s(format!("2026-10-{:02}", 1 + k % 28)),
                    s(&c.dump),
                    s("repondue"),
                    s(answers.to_string()),
                    s(&answered.dump),
                    if k % 4 == 0 { s(done_ids[0]) } else { None },
                    if draft {
                        s(json!({(format!("zone-{health_id}")): "6"}).to_string())
                    } else {
                        None
                    },
                    s("{}"),
                    s(if postponed { "t" } else { "f" }),
                ],
            );
            *count.entry("demandes".into()).or_default() += 1;
            records.insert(format!("demandes:{did}"), e);
        }
        // ---- conditions, plan changes, cycles, messages
        for k in 0..rng.random_range(0..5) {
            let cid = id();
            let start = format!("2026-10-0{}", 1 + k);
            let end = if k % 3 == 2 {
                Some("2026-09-01")
            } else if k % 2 == 0 {
                Some("2026-10-20")
            } else {
                None
            };
            add(
                "conditions",
                &["id", "user_id", "condition", "debut", "fin", "detail"],
                vec![
                    s(cid),
                    s(&user),
                    s("fatigue-en-hausse"),
                    s(&start),
                    end.map(String::from),
                    s("détail"),
                ],
            );
            *count.entry("conditions".into()).or_default() += 1;
            let mut e = json!({"name": "fatigue-en-hausse", "start": start, "detail": "détail"});
            match end {
                Some("2026-09-01") => kept(
                    &mut e,
                    "end",
                    json!("2026-09-01"),
                    "refused-end-before-start",
                ),
                Some(x) => e["end"] = json!(x),
                None => {}
            }
            let st = format!("{start}T00:00:00");
            meta(&mut e, &st, &st);
            records.insert(format!("conditions:{cid}"), e);
        }
        for _ in 0..rng.random_range(0..6) {
            let rid = id();
            let c = instant(&mut rng, base);
            let reason = text(&mut rng, "raison");
            let raised = rng.random_range(0..2) == 0;
            add("revisions", &["id", "user_id", "created_at", "auteur", "raison", "changements", "hausse"],
                vec![s(rid), s(&user), s(&c.dump), s("coach"), s(&reason), s(json!([{"seance": seance_ids[0], "avant": {"jour": "2026-09-01"}, "apres": {"jour": "2026-09-02"}}]).to_string()), s(if raised { "t" } else { "f" })]);
            *count.entry("revisions".into()).or_default() += 1;
            let mut e = json!({"by": "coach", "reason": {"text": reason}, "raised": raised,
                "changes": [{"seance": seance_ids[0], "avant": {"jour": "2026-09-01"}, "apres": {"jour": "2026-09-02"}, "planned": format!("@{{seances:{}}}", seance_ids[0])}]});
            meta(&mut e, &c.stamp, &c.stamp);
            records.insert(format!("revisions:{rid}"), e);
        }
        for k in 0..rng.random_range(0..4) {
            let pid = id();
            let (c, u) = (instant(&mut rng, base), instant(&mut rng, base));
            let sort = [
                None,
                Some(("progression", "progression")),
                Some(("affutage", "taper")),
                Some(("mise-en-route", "warm_up")),
            ][k % 4];
            add(
                "periodes",
                &[
                    "id",
                    "user_id",
                    "genre",
                    "titre",
                    "debut",
                    "fin",
                    "texte",
                    "created_at",
                    "updated_at",
                    "sorte",
                ],
                vec![
                    s(pid),
                    s(&user),
                    s(if k == 0 { "cycle" } else { "phase" }),
                    s("Bloc fictif"),
                    s("2026-09-01"),
                    s("2026-10-15"),
                    None,
                    s(&c.dump),
                    s(&u.dump),
                    sort.map(|x| x.0.to_string()),
                ],
            );
            *count.entry("periodes".into()).or_default() += 1;
            let mut e = json!({"kind": if k == 0 { "cycle" } else { "phase" }, "title": {"text": "Bloc fictif"}, "start": "2026-09-01", "end": "2026-10-15"});
            if let Some(x) = sort {
                e["sort"] = json!(x.1);
            }
            meta(&mut e, &c.stamp, &u.stamp);
            records.insert(format!("periodes:{pid}"), e);
        }
        for k in 0..rng.random_range(0..10) {
            let mid = id();
            let prop = k % 4 == 0;
            let c = instant(&mut rng, base);
            let txt = text(&mut rng, "fil");
            let from = if k % 2 == 0 {
                ("personne", "person")
            } else {
                ("coach", "coach")
            };
            add(
                "fil",
                &[
                    "id",
                    "user_id",
                    "created_at",
                    "auteur",
                    "genre",
                    "texte",
                    "donnees",
                    "realise_id",
                    "etat",
                    "reponse",
                    "repondu_le",
                ],
                vec![
                    s(mid),
                    s(&user),
                    s(&c.dump),
                    s(from.0),
                    s(if prop { "proposition" } else { "message" }),
                    s(&txt),
                    s("{}"),
                    None,
                    if prop { s("acceptee") } else { None },
                    None,
                    None,
                ],
            );
            *count.entry("fil".into()).or_default() += 1;
            let mut e = json!({"from": from.1, "kind": if prop { "proposal" } else { "message" }, "text": {"text": txt}});
            if prop {
                e["proposal_state"] = json!("accepted");
            }
            meta(&mut e, &c.stamp, &c.stamp);
            records.insert(format!("fil:{mid}"), e);
        }
        let mut first: Option<String> = None;
        for _ in 0..rng.random_range(1..8) {
            let q = instant(&mut rng, base);
            first = Some(match first {
                Some(f) if f <= q.stamp => f,
                _ => q.stamp.clone(),
            });
            add(
                "a_faire",
                &[
                    "id",
                    "user_id",
                    "evenement",
                    "ref",
                    "quand",
                    "traite_le",
                    "annonce",
                ],
                vec![
                    s(id()),
                    s(&user),
                    s("seance-notee"),
                    s("{}"),
                    s(&q.dump),
                    None,
                    s("f"),
                ],
            );
            *count.entry("a_faire".into()).or_default() += 1;
        }
        if let Some(f) = first {
            exp.followup_since.insert(user.clone(), f);
        }
        add(
            "meteo_reglages",
            &[
                "user_id",
                "ville",
                "ville_lat",
                "ville_lon",
                "position",
                "position_lat",
                "position_lon",
                "position_le",
                "seuils",
                "ecartes",
                "annonces",
                "ville_cp",
            ],
            vec![
                s(&user),
                s("Ville fictive"),
                s(45.5),
                s(4.25),
                s("f"),
                None,
                None,
                None,
                s(json!({"natation": {"orage": true}}).to_string()),
                s(arr(&["pluie-2026-10-01"])),
                s(arr(&["chaleur, été", "vent \"fort\""])),
                s("00000"),
            ],
        );
        *count.entry("meteo_reglages".into()).or_default() += 1;
        let mut e = json!({"rubric": "location", "content": {"city": "Ville fictive", "postal_code": "00000", "latitude": 45.5, "longitude": 4.25}, "said_by": "person", "since": "2027-01-04"});
        kept(
            &mut e,
            "content.thresholds",
            json!({"natation": {"orage": true}}),
            "refused-field-unknown",
        );
        kept(
            &mut e,
            "content.dismissed",
            json!(["pluie-2026-10-01"]),
            "refused-field-unknown",
        );
        kept(
            &mut e,
            "content.announced",
            json!(["chaleur, été", "vent \"fort\""]),
            "refused-field-unknown",
        );
        meta(&mut e, "2027-01-04T00:00:00", "2027-01-04T00:00:00");
        records.insert(format!("meteo_reglages:{user}"), e);
        add(
            "reglages_montre",
            &["user_id", "garder"],
            vec![s(&user), s("t")],
        );
        add(
            "rappels_seance",
            &["user_id", "heure", "rappele_le"],
            vec![s(&user), s(7), None],
        );
        add(
            "ias",
            &[
                "id", "user_id", "genre", "url", "modele", "cle", "active", "erreur",
            ],
            vec![
                s(id()),
                s(&user),
                s("api"),
                s("serveur-ia-fictif"),
                s("model-x"),
                s("chiffre-fictif"),
                s("t"),
                None,
            ],
        );
        add(
            "liaisons",
            &["user_id", "service", "jetons", "relie_le", "rompue_le"],
            vec![
                s(&user),
                s("montre"),
                s("jeton-fictif"),
                s(&created.dump),
                None,
            ],
        );
        add(
            "auth_sessions",
            &["id", "user_id", "created_at"],
            vec![s(format!("session-{p}")), s(&user), s(&created.dump)],
        );
        exp.rows.insert(user.clone(), count);
        exp.texts.insert(user.clone(), texts);
        exp.records.insert(user.clone(), records);
        exp.set_aside.insert(user, aside);
    }
    // A row whose person is not in the database.
    let ghost = id();
    add(
        "realises",
        DONE_COLS,
        vec![
            s(ghost),
            s("personne-disparue"),
            s("2026-09-01"),
            None,
            s("course"),
            None,
            s("t"),
            s(40),
            s(5),
            None,
            None,
            None,
            None,
            s("2026-09-01 20:00:00+00"),
            s("2026-09-01 20:00:00+00"),
            s(5),
            None,
            None,
        ],
    );
    exp.orphans.push(format!("realises:{ghost}"));
    add(
        "grandeurs",
        &["id", "nom", "genre", "unite", "chrono", "notee", "quantite"],
        vec![
            s("duree"),
            s("Durée"),
            s("nombre"),
            s("min"),
            s("effort"),
            s("f"),
            s("t"),
        ],
    );
    add(
        "exercices",
        &["id", "position", "nom", "groupe"],
        vec![s("lignes-droites"), s(1), s("Lignes droites"), s("Course")],
    );
    // Written or corrected in the database only: the migration must point it out.
    add(
        "exercices",
        &["id", "position", "nom", "groupe"],
        vec![
            s("exercice-ajoute-par-la-veille"),
            s(2),
            s("Exercice fictif"),
            s("Gainage"),
        ],
    );
    add("alembic_version", &["version_num"], vec![s("0042")]);
    let mut out = String::from(
        "--\n-- PostgreSQL database dump (fictitious data)\n--\n\nSET client_encoding = 'UTF8';\n\n",
    );
    for c in t.values() {
        out.push_str(&format!(
            "COPY public.{} ({}) FROM stdin;\n",
            c.table,
            c.cols.join(", ")
        ));
        for r in &c.rows {
            out.push_str(&r.iter().map(esc).collect::<Vec<_>>().join("\t"));
            out.push('\n');
        }
        out.push_str("\\.\n\n");
    }
    (out, exp)
}

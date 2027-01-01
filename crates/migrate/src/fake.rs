// fixed-file: fictitious test data (random ranges of invented rows, not settings)
//! A fictitious database in the previous application's dump format, to try
//! the migration. Every person, text and number is invented. The generator
//! knows how many rows it wrote, so a test can check the counts.

#![allow(clippy::needless_range_loop)]

use rand::{RngExt, SeedableRng};
use rand_chacha::ChaCha8Rng;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Default, Debug, Clone)]
pub struct Expected {
    /// Per person (legacy id): rows per table.
    pub rows: BTreeMap<String, BTreeMap<String, usize>>,
    /// Texts written, by person: (table, text) - to find them again after migration.
    pub texts: BTreeMap<String, Vec<String>>,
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
    for p in 0..people {
        let user = format!("person-{p}");
        let mut count: BTreeMap<String, usize> = BTreeMap::new();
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
        let created = format!("2026-0{}-1{} 08:30:00.123456+00", 1 + p % 8, p % 9);
        add(
            "users",
            &[
                "id",
                "email",
                "display_name",
                "password_hash",
                "is_admin",
                "testeur",
                "created_at",
                "icone_dessin",
                "icone_fond",
                "icone_silhouette",
                "barre_fond",
                "barre_silhouette",
                "barre_dessin",
                "verrou_minutes",
            ],
            vec![
                s(&user),
                s(format!("{user}@example.invalid")),
                s(format!("Prénom{p}")),
                None,
                s("f"),
                s("f"),
                s(&created),
                None,
                None,
                None,
                None,
                None,
                None,
                s(5),
            ],
        );
        // Facts: every rubric, some replaced (history), some closed.
        let rubrics: &[(&str, Value)] = &[
            (
                "identite",
                json!({"naissance": "1990-05-17", "sexe": "femme"}),
            ),
            (
                "activite",
                json!({"activite": "course", "intention": "progresser", "niveau": "Régulier", "priorite": 1, "depart": {"au": "2026-01-10", "continu_m": 3000, "doigts_sensibles": false}, "pratiques": ["Route"], "place": "parc"}),
            ),
            (
                "activite",
                json!({"activite": "escalade", "intention": "plaisir", "niveau": "Débutant", "cotation": "5+", "couleur": "#3366ff"}),
            ),
            (
                "objectif",
                json!({"intitule": "Semi fictif", "echeance": "2027-04-18", "precision": "jour", "activite": "course", "importance": "principal", "statut": "en-cours", "epreuve": true, "distance_km": 21.1, "denivele_m": 150, "temps_min": 125, "echeance_fixee_par": "personne", "jalon_de": 3}),
            ),
            (
                "disponibilite",
                json!({"jours": [2, 4, 6], "seances_max": 4, "creneaux": [{"jour": 2, "debut": "18:00", "fin": "19:30"}, {"jour": 6, "debut": "09:00", "fin": "12:00"}]}),
            ),
            (
                "fond",
                json!({"activite": "velo", "jours": [1, 2, 3, 4, 5], "duree_min": 25, "intitule": "Vélo au travail", "ressenti": 2}),
            ),
            (
                "sante",
                json!({"genre": "gene", "zone": "genou", "cote": "gauche", "etat": "active", "intitule": "Genou", "consignes": "Éviter les descentes"}),
            ),
            (
                "moyen",
                json!({"genre": "materiel", "intitule": "Haltères", "charge_kg": 8.5}),
            ),
            (
                "a-la-demande",
                json!({"nom": "Vacances ski", "activite": "ski-alpin", "du": "2027-02-10", "au": "2027-02-17"}),
            ),
            ("note", json!({})),
            (
                "vie",
                json!({"rythme": "bureau", "sommeil": "court", "motivations": ["santé", "plaisir"]}),
            ),
            ("preference", json!({"sujet": "heure", "valeur": "matin"})),
            ("consigne", json!({"regle": "pas plus de 3 jours de suite"})),
            ("suivi", json!({"questionnaire": "court"})),
        ];
        let mut fact_ids = vec![];
        for (r, c) in rubrics {
            let fid = id();
            let txt = text(&mut rng, "fait");
            let closed = rng.random_range(0..4) == 0;
            let replaced = !closed && rng.random_range(0..3) == 0;
            add(
                "faits",
                &[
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
                ],
                vec![
                    s(fid),
                    s(&user),
                    s(r),
                    s("declare"),
                    s(c.to_string()),
                    s(&txt),
                    None,
                    s(["personne", "coach"][rng.random_range(0..2)]),
                    s(&created),
                    None,
                    if closed {
                        s("2026-10-01 10:00:00+00")
                    } else if replaced {
                        s("2026-11-02 09:00:00+00")
                    } else {
                        None
                    },
                    if closed { s("plus vrai") } else { None },
                ],
            );
            *count.entry("faits".into()).or_default() += 1;
            fact_ids.push(fid);
            // A replacement chain: the old version is closed, the new one points to it.
            if replaced {
                let nid = id();
                add(
                    "faits",
                    &[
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
                    ],
                    vec![
                        s(nid),
                        s(&user),
                        s(r),
                        s("declare"),
                        s(c.to_string()),
                        s(text(&mut rng, "fait")),
                        s("dit au téléphone"),
                        s("personne"),
                        s("2026-11-02 09:00:00+00"),
                        s(fid),
                        None,
                        None,
                    ],
                );
                *count.entry("faits".into()).or_default() += 1;
            }
        }
        // Planned and done sessions.
        let n_sessions = rng.random_range(5..40);
        let mut seance_ids = vec![];
        for k in 0..n_sessions {
            let sid = id();
            seance_ids.push(sid);
            let contenu = json!({"etapes": [{"consigne": "Échauffement", "grandeurs": {"duree": 10.0, "intensite": "Facile"}}, {"fois": 4, "etapes": [{"exercice": "lignes-droites", "grandeurs": {"repetitions": 5.0, "repos": 60.0}}]}]});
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
                    s(format!("2026-{:02}-{:02}", 9 + k % 4, 1 + k % 28)),
                    s(0),
                    s(["course", "velo", "renforcement", "natation"][k % 4]),
                    s(text(&mut rng, "titre")),
                    s("Raison fictive"),
                    s(30 + k % 60),
                    s(contenu.to_string()),
                    s(if k % 9 == 0 { "annulee" } else { "prevue" }),
                    s(&created),
                    s(&created),
                    if k % 2 == 0 { s("18:30:00") } else { None },
                    s("dehors"),
                    s(k % 10),
                    s(if k % 7 == 0 { "t" } else { "f" }),
                    None,
                    s(["longue", "cle", "facile", "alternance", "bizarre"][k % 5]),
                    s(if k % 3 == 0 { "t" } else { "f" }),
                    s("f"),
                ],
            );
            *count.entry("seances".into()).or_default() += 1;
        }
        let n_done = rng.random_range(3..n_sessions);
        let mut done_ids = vec![];
        for k in 0..n_done {
            let did = id();
            done_ids.push(did);
            let fait = k % 6 != 0;
            add("realises", &["id", "user_id", "jour", "seance_id", "activite_id", "titre", "fait", "duree_min", "ressenti", "remarque", "mesures", "detail", "ref_externe", "created_at", "updated_at", "plaisir", "meteo", "cause"],
                vec![s(did), s(&user), s(format!("2026-{:02}-{:02}", 9 + k % 4, 1 + k % 28)), s(seance_ids[k]), s("course"), s("Footing"), s(if fait { "t" } else { "f" }), s(25 + k % 50), s(k % 11),
                     s(text(&mut rng, "remarque")), s(json!({"fc_moyenne": 142}).to_string()), s(json!([{"chemin": "2.1", "tour": 1, "repetitions": 5}]).to_string()),
                     if k % 2 == 0 { s(format!("watch-{p}-{k}")) } else { None }, s(&created), s(&created), s(k % 11),
                     s(json!({"ciel": "couvert", "heure": "18:00", "lieu": "Ville fictive", "nuit": false, "pluie_mm": 0.4, "rafales": 35, "ressenti": [9, 11], "vent": 15}).to_string()),
                     if fait { None } else { s("temps") }]);
            *count.entry("realises".into()).or_default() += 1;
            if k % 2 == 0 {
                let bytes: Vec<u8> = (0..rng.random_range(10..200))
                    .map(|_| rng.random_range(0..=255u8))
                    .collect();
                let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
                add(
                    "fichiers_montre",
                    &["user_id", "ref_externe", "sport", "contenu", "recu_le"],
                    vec![
                        s(&user),
                        s(format!("watch-{p}-{k}")),
                        s(100),
                        s(format!("\\x{hex}")),
                        s(&created),
                    ],
                );
                *count.entry("fichiers_montre".into()).or_default() += 1;
            }
        }
        for k in 0..rng.random_range(1..15) {
            let zone_key = format!("zone-{}", fact_ids[6]);
            let answers = json!({"forme": 3, "sommeil": 4, "moral": 2, (zone_key): 3, "mot": text(&mut rng, "mot")});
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
                    s(id()),
                    s(&user),
                    s(["nouvelles", "bilan-seance", "question"][k % 3]),
                    s("Comment ça va ?"),
                    None,
                    s(
                        json!([{"id": "forme", "genre": "echelle", "texte": "Ta forme ?"}])
                            .to_string(),
                    ),
                    s("appli"),
                    s(format!("2026-10-{:02}", 1 + k % 28)),
                    s(&created),
                    s("repondue"),
                    s(answers.to_string()),
                    s(&created),
                    if k % 2 == 0 { s(done_ids[0]) } else { None },
                    None,
                    s("{}"),
                    s("f"),
                ],
            );
            *count.entry("demandes".into()).or_default() += 1;
        }
        for k in 0..rng.random_range(0..5) {
            add(
                "conditions",
                &["id", "user_id", "condition", "debut", "fin", "detail"],
                vec![
                    s(id()),
                    s(&user),
                    s("fatigue-en-hausse"),
                    s(format!("2026-10-0{}", 1 + k)),
                    if k % 2 == 0 { s("2026-10-20") } else { None },
                    s("détail"),
                ],
            );
            *count.entry("conditions".into()).or_default() += 1;
        }
        for _ in 0..rng.random_range(0..6) {
            add("revisions", &["id", "user_id", "created_at", "auteur", "raison", "changements", "hausse"],
                vec![s(id()), s(&user), s(&created), s("coach"), s(text(&mut rng, "raison")), s(json!([{"seance": seance_ids[0], "avant": {"jour": "2026-09-01"}, "apres": {"jour": "2026-09-02"}}]).to_string()), s("f")]);
            *count.entry("revisions".into()).or_default() += 1;
        }
        for k in 0..rng.random_range(0..4) {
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
                    s(id()),
                    s(&user),
                    s(if k == 0 { "cycle" } else { "phase" }),
                    s("Bloc fictif"),
                    s("2026-09-01"),
                    s("2026-10-15"),
                    None,
                    s(&created),
                    s(&created),
                    if k == 0 { None } else { s("progression") },
                ],
            );
            *count.entry("periodes".into()).or_default() += 1;
        }
        for k in 0..rng.random_range(0..10) {
            let prop = k % 4 == 0;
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
                    s(id()),
                    s(&user),
                    s(&created),
                    s(if k % 2 == 0 { "personne" } else { "coach" }),
                    s(if prop { "proposition" } else { "message" }),
                    s(text(&mut rng, "fil")),
                    s("{}"),
                    None,
                    if prop { s("acceptee") } else { None },
                    None,
                    None,
                ],
            );
            *count.entry("fil".into()).or_default() += 1;
        }
        for k in 0..rng.random_range(1..8) {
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
                    s(format!("2026-0{}-0{} 07:00:00+00", 3 + k % 5, 1 + k % 8)),
                    None,
                    s("f"),
                ],
            );
            *count.entry("a_faire".into()).or_default() += 1;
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
                s("https://ai.example.invalid"),
                s("model-x"),
                s("chiffre-fictif"),
                s("t"),
                None,
            ],
        );
        add(
            "liaisons",
            &["user_id", "service", "jetons", "relie_le", "rompue_le"],
            vec![s(&user), s("montre"), s("jeton-fictif"), s(&created), None],
        );
        add(
            "auth_sessions",
            &["id", "user_id", "created_at"],
            vec![s(format!("session-{p}")), s(&user), s(&created)],
        );
        exp.rows.insert(user.clone(), count);
        exp.texts.insert(user, texts);
    }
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

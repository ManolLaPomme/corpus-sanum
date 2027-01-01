//! Shipped knowledge: activities, exercises, quantities and body zones.
//! Structure only (identifiers, numbers); the words are in the language files.

use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::OnceLock;

const ACTIVITIES: &str = include_str!("../../../data/activities.json");
const EXERCISES: &str = include_str!("../../../data/exercises.json");
const QUANTITIES: &str = include_str!("../../../data/quantities.json");
const ZONES: &str = include_str!("../../../data/zones.json");

pub struct Catalog {
    pub activities: Vec<Value>,
    pub exercises: Vec<Value>,
    pub quantities: Vec<Value>,
    /// Body zones a discomfort can be attached to.
    pub zones: Vec<String>,
    activity_ids: BTreeSet<String>,
    exercise_ids: BTreeSet<String>,
    quantity_ids: BTreeSet<String>,
}

fn ids(v: &[Value]) -> BTreeSet<String> {
    v.iter()
        .filter_map(|x| x["id"].as_str().map(String::from))
        .collect()
}

impl Catalog {
    pub fn get() -> &'static Catalog {
        static C: OnceLock<Catalog> = OnceLock::new();
        C.get_or_init(|| {
            let parse = |s: &str| -> Vec<Value> {
                serde_json::from_str(s).expect("shipped data is valid JSON")
            };
            let activities = parse(ACTIVITIES);
            let exercises = parse(EXERCISES);
            let quantities = parse(QUANTITIES);
            let zones: Vec<String> =
                serde_json::from_str(ZONES).expect("shipped zones are valid JSON");
            Catalog {
                activity_ids: ids(&activities),
                exercise_ids: ids(&exercises),
                quantity_ids: ids(&quantities),
                activities,
                exercises,
                quantities,
                zones,
            }
        })
    }
    pub fn is_activity(&self, id: &str) -> bool {
        self.activity_ids.contains(id)
    }
    pub fn is_exercise(&self, id: &str) -> bool {
        self.exercise_ids.contains(id)
    }
    pub fn is_quantity(&self, id: &str) -> bool {
        self.quantity_ids.contains(id)
    }
    pub fn is_zone(&self, id: &str) -> bool {
        self.zones.iter().any(|z| z == id)
    }
    pub fn activity(&self, id: &str) -> Option<&Value> {
        self.activities.iter().find(|a| a["id"] == id)
    }
    /// Every message id the shipped data needs in the language files.
    pub fn message_ids(&self) -> Vec<(String, Option<String>)> {
        let mut out = vec![];
        for a in &self.activities {
            let id = format!("activity-{}", a["id"].as_str().unwrap_or_default());
            out.push((id.clone(), None));
            for i in a["intensities"].as_array().into_iter().flatten() {
                let i = i.as_str().unwrap_or_default();
                out.push((id.clone(), Some(format!("intensity-{i}"))));
                out.push((id.clone(), Some(format!("intensity-{i}-hint"))));
            }
            for l in a["levels"].as_array().into_iter().flatten() {
                out.push((format!("level-{}", l.as_str().unwrap_or_default()), None));
                out.push((
                    id.clone(),
                    Some(format!("level-{}-hint", l.as_str().unwrap_or_default())),
                ));
            }
            for i in a["indoor"].as_array().into_iter().flatten() {
                out.push((format!("indoor-{}", i.as_str().unwrap_or_default()), None));
            }
        }
        for e in &self.exercises {
            let id = format!("exercise-{}", e["id"].as_str().unwrap_or_default());
            out.push((id.clone(), None));
            out.push((id.clone(), Some("avoid".into())));
            for k in 1..=e["steps"].as_u64().unwrap_or_default() {
                out.push((id.clone(), Some(format!("step-{k}"))));
            }
            if e["has_criterion"].as_bool() == Some(true) {
                out.push((id.clone(), Some("criterion".into())));
            }
            out.push((
                format!("exercise-group-{}", e["group"].as_str().unwrap_or_default()),
                None,
            ));
            for w in e["works"].as_array().into_iter().flatten() {
                out.push((format!("muscle-{}", w.as_str().unwrap_or_default()), None));
            }
            for w in e["equipment"].as_array().into_iter().flatten() {
                out.push((
                    format!("equipment-{}", w.as_str().unwrap_or_default()),
                    None,
                ));
            }
        }
        for q in &self.quantities {
            out.push((
                format!("quantity-{}", q["id"].as_str().unwrap_or_default()),
                None,
            ));
        }
        for z in &self.zones {
            out.push((format!("zone-{z}"), None));
        }
        out.sort();
        out.dedup();
        out
    }
}

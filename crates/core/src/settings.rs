//! Settings: one catalogue for every number the app uses.
//!
//! Three layers, the last one wins: the shipped value (catalogue), the value
//! found by the tuning tool (tuned file), the value chosen by the person
//! (stored in her file). Each setting has a possible range (outside: refused)
//! and an advised range (outside: one warning, then accepted).

use crate::msg::Msg;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

const CATALOG: &str = include_str!("../../../settings/catalog.toml");
const TUNED: &str = include_str!("../../../settings/tuned.toml");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SettingKind {
    Integer,
    Number,
    Bool,
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Backed by a named study or document.
    Source,
    /// What coaches do, no study decides.
    Practice,
    /// Chosen by hand.
    Choice,
    /// Found by trial programs, to be tuned again.
    Trial,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    pub key: String,
    pub kind: SettingKind,
    pub value: Value,
    pub unit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub possible: Option<(f64, f64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub advised: Option<(f64, f64)>,
    /// Allowed values for a text setting.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    pub status: Status,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Safety threshold: changing it always warns.
    #[serde(default)]
    pub safety: bool,
    /// Only the person may change it (it decides when deleted things are erased for good).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub person_only: bool,
}

impl Setting {
    /// Message id of the label (and `.help` attribute) in the language files.
    pub fn label_id(&self) -> String {
        label_id(&self.key)
    }
}

pub fn label_id(key: &str) -> String {
    format!("setting-{}", key.replace('.', "-"))
}

#[derive(Deserialize)]
struct CatalogFile {
    setting: Vec<Setting>,
}

#[derive(Deserialize, Default)]
struct TunedFile {
    #[serde(default)]
    values: BTreeMap<String, toml::Value>,
}

pub struct SettingsCatalog {
    pub items: Vec<Setting>,
    index: HashMap<String, usize>,
    /// Values found by the tuning tool.
    pub tuned: BTreeMap<String, Value>,
}

fn toml_to_json(v: &toml::Value) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

impl SettingsCatalog {
    pub fn shipped() -> &'static SettingsCatalog {
        static C: OnceLock<SettingsCatalog> = OnceLock::new();
        C.get_or_init(|| {
            SettingsCatalog::parse(CATALOG, TUNED).expect("shipped settings are valid")
        })
    }

    pub fn parse(catalog: &str, tuned: &str) -> std::result::Result<SettingsCatalog, String> {
        let file: CatalogFile = toml::from_str(catalog).map_err(|e| e.to_string())?;
        let tuned_file: TunedFile = toml::from_str(tuned).map_err(|e| e.to_string())?;
        let mut index = HashMap::new();
        for (i, s) in file.setting.iter().enumerate() {
            if index.insert(s.key.clone(), i).is_some() {
                return Err(format!("duplicate setting {}", s.key));
            }
        }
        let c = SettingsCatalog {
            items: file.setting,
            index,
            tuned: tuned_file
                .values
                .iter()
                .map(|(k, v)| (k.clone(), toml_to_json(v)))
                .collect(),
        };
        for s in &c.items {
            if let Err(m) = c.check(&s.key, &s.value) {
                return Err(format!("shipped value of {} is invalid: {:?}", s.key, m));
            }
        }
        for (k, v) in &c.tuned {
            if let Err(m) = c.check(k, v) {
                return Err(format!("tuned value of {k} is invalid: {m:?}"));
            }
        }
        Ok(c)
    }

    pub fn find(&self, key: &str) -> Option<&Setting> {
        self.index.get(key).map(|i| &self.items[*i])
    }

    /// Check a value for a setting. `Err` = impossible (refused);
    /// `Ok(warnings)` = accepted, maybe after a warning.
    pub fn check(&self, key: &str, v: &Value) -> std::result::Result<Vec<Msg>, Msg> {
        let s = self
            .find(key)
            .ok_or_else(|| Msg::new("refused-setting-unknown").text("key", key))?;
        let label = Msg::new(&s.label_id());
        let type_ok = match s.kind {
            SettingKind::Integer => v.is_i64(),
            SettingKind::Number => v.is_number(),
            SettingKind::Bool => v.is_boolean(),
            SettingKind::Text => v
                .as_str()
                .is_some_and(|t| s.choices.is_empty() || s.choices.iter().any(|c| c == t)),
        };
        if !type_ok {
            return Err(Msg::new("refused-setting-type").msg("setting", label));
        }
        let mut warnings = vec![];
        if let Some(x) = v.as_f64() {
            let unit = Msg::new(&format!("unit-{}", s.unit.replace('_', "-")));
            if let Some((lo, hi)) = s.possible
                && (x < lo || x > hi)
            {
                return Err(Msg::new("refused-setting-out-of-range")
                    .msg("setting", label)
                    .num("min", lo)
                    .num("max", hi)
                    .msg("unit", unit));
            }
            if let Some((lo, hi)) = s.advised
                && (x < lo || x > hi)
            {
                warnings.push(
                    Msg::new("warn-setting-outside-advised")
                        .msg("setting", label.clone())
                        .num("min", lo)
                        .num("max", hi)
                        .msg("unit", unit),
                );
            }
        }
        if s.safety {
            warnings.push(Msg::new("warn-setting-safety").msg("setting", label));
        }
        Ok(warnings)
    }

    /// Resolve the three layers.
    pub fn resolve(&self, person: &BTreeMap<String, Value>) -> Resolved {
        let mut values = BTreeMap::new();
        for s in &self.items {
            let (v, layer) =
                if let Some(v) = person.get(&s.key).filter(|v| self.check(&s.key, v).is_ok()) {
                    (v.clone(), Layer::Person)
                } else if let Some(v) = self.tuned.get(&s.key) {
                    (v.clone(), Layer::Tuned)
                } else {
                    (s.value.clone(), Layer::Shipped)
                };
            values.insert(s.key.clone(), (v, layer));
        }
        Resolved { values }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Layer {
    Shipped,
    Tuned,
    Person,
}

/// Effective settings for one person.
#[derive(Clone, Debug)]
pub struct Resolved {
    pub values: BTreeMap<String, (Value, Layer)>,
}

impl Resolved {
    fn get(&self, key: &str) -> &Value {
        match self.values.get(key) {
            Some((v, _)) => v,
            None => panic!("setting {key} is not in the catalogue"),
        }
    }
    pub fn f64(&self, key: &str) -> f64 {
        self.get(key).as_f64().unwrap_or_default()
    }
    pub fn i64(&self, key: &str) -> i64 {
        let v = self.get(key);
        v.as_i64()
            .unwrap_or_else(|| v.as_f64().unwrap_or_default().round() as i64)
    }
    pub fn usize(&self, key: &str) -> usize {
        self.i64(key).max(0) as usize
    }
    pub fn bool(&self, key: &str) -> bool {
        self.get(key).as_bool().unwrap_or_default()
    }
    pub fn text(&self, key: &str) -> String {
        self.get(key).as_str().unwrap_or_default().to_string()
    }
    /// Short fingerprint of all effective values: a plan keeps the version that produced it.
    pub fn version(&self) -> String {
        let mut h = Sha256::new();
        for (k, (v, _)) in &self.values {
            h.update(k.as_bytes());
            h.update(b"=");
            h.update(v.to_string().as_bytes());
            h.update(b"\n");
        }
        let d = h.finalize();
        d.iter()
            .take(crate::schema::VERSION_BYTES)
            .map(|b| format!("{b:02x}"))
            .collect()
    }
}

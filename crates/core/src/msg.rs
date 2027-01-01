//! Messages: what the core says, as an identifier plus values.
//! Words are chosen at the last moment by the language layer.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Msg {
    pub id: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub args: BTreeMap<String, Arg>,
}

/// A value inside a message.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Arg {
    /// A number, formatted by the language (decimal separator, plural).
    Num(f64),
    /// Text written by the person (or a technical detail): shown verbatim, never translated.
    Text(String),
    /// A calendar date, formatted by the language.
    Date(NaiveDate),
    /// Another message, rendered in place (an activity name, a duration...).
    Msg(Msg),
}

impl Msg {
    pub fn new(id: &str) -> Self {
        Msg {
            id: id.to_string(),
            args: BTreeMap::new(),
        }
    }
    pub fn num(mut self, k: &str, v: f64) -> Self {
        self.args.insert(k.into(), Arg::Num(v));
        self
    }
    pub fn text(mut self, k: &str, v: &str) -> Self {
        self.args.insert(k.into(), Arg::Text(v.into()));
        self
    }
    pub fn date(mut self, k: &str, v: NaiveDate) -> Self {
        self.args.insert(k.into(), Arg::Date(v));
        self
    }
    pub fn msg(mut self, k: &str, v: Msg) -> Self {
        self.args.insert(k.into(), Arg::Msg(v));
        self
    }
    /// A reference to a named thing whose words live in the language files.
    pub fn with_ref(self, k: &str, id: &str) -> Self {
        self.msg(k, Msg::new(id))
    }
}

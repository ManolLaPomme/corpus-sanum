//! The action catalogue: the only way to change a person's data.
//!
//! Each action describes itself (id, fields, limits) and runs its checks:
//! - impossible requests are refused with a message;
//! - risky ones return warnings and wait for the caller to confirm them
//!   (one short warning, then the action runs: need 17);
//! - one-time notices are returned once, then remembered.

mod data;
mod facts;

/// Fact helpers used outside the actions.
pub mod facts_api {
    pub use super::facts::{RUBRICS, open_facts, rubric};
    pub fn single_rubrics() -> Vec<&'static str> {
        RUBRICS.iter().filter(|r| r.single).map(|r| r.id).collect()
    }
}
mod misc;
mod restore;
mod sessions;

use crate::checks::PlanChecks;
use crate::ctx::{Author, Ctx};
use crate::doc::{Kind, PersonDoc, SHOWN};
use crate::error::CoreError;
use crate::ids::IdGen;
use crate::msg::Msg;
use crate::schema::{self, Field, Lookup};
use crate::settings::{Resolved, SettingsCatalog};
use crate::store::Store;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    /// Changes the data.
    Write,
    /// Only reads.
    Read,
}

pub type RunFn = fn(&mut Exec, &Map<String, Value>) -> Result<Value, Stop>;

pub struct ActionSpec {
    pub id: String,
    pub kind: ActionKind,
    pub fields: Vec<Field>,
    /// Who may run it; empty = everyone.
    pub authors: &'static [Author],
    pub run: RunFn,
    /// For generated actions (facts): the rubric.
    pub rubric: Option<&'static str>,
}

impl ActionSpec {
    pub fn label_id(&self) -> String {
        format!("action-{}", self.id.replace('.', "-"))
    }
    pub fn describe(&self, s: &Resolved) -> Value {
        json!({
            "id": self.id,
            "label": self.label_id(),
            "help": format!("{}.help", self.label_id()),
            "kind": self.kind,
            "authors": if self.authors.is_empty() { Author::ALL.iter().map(|a| a.as_str()).collect::<Vec<_>>() } else { self.authors.iter().map(|a| a.as_str()).collect() },
            "fields": self.fields.iter().map(|f| schema::describe(f, s)).collect::<Vec<_>>(),
        })
    }
}

/// A warning: shown once, then the caller confirms its key and the action runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Warning {
    pub key: String,
    pub msg: Msg,
}

impl Warning {
    pub fn new(key: &str, msg: Msg) -> Self {
        Warning {
            key: key.into(),
            msg,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Request {
    pub action: String,
    #[serde(default)]
    pub args: Map<String, Value>,
    /// Keys of the warnings the person has seen and accepted.
    #[serde(default)]
    pub confirm: Vec<String>,
}

impl Request {
    pub fn new(action: &str, args: Value) -> Self {
        Request {
            action: action.into(),
            args: args.as_object().cloned().unwrap_or_default(),
            confirm: vec![],
        }
    }
    pub fn confirmed(mut self, keys: &[String]) -> Self {
        self.confirm.extend(keys.iter().cloned());
        self
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Response {
    /// Done. `notices` are one-time messages to show.
    Done { result: Value, notices: Vec<Msg> },
    /// Nothing changed yet: show these warnings, then send again with their keys in `confirm`.
    NeedsConfirmation { warnings: Vec<Warning> },
    /// Impossible: nothing changed.
    Refused { msg: Msg },
}

impl Response {
    pub fn is_done(&self) -> bool {
        matches!(self, Response::Done { .. })
    }
    pub fn warning_keys(&self) -> Vec<String> {
        match self {
            Response::NeedsConfirmation { warnings } => {
                warnings.iter().map(|w| w.key.clone()).collect()
            }
            _ => vec![],
        }
    }
    pub fn result(&self) -> Option<&Value> {
        match self {
            Response::Done { result, .. } => Some(result),
            _ => None,
        }
    }
}

/// Why an action stopped before the end.
#[derive(Debug)]
pub enum Stop {
    Refused(Msg),
    Confirm(Vec<Warning>),
    Error(CoreError),
}

impl From<Msg> for Stop {
    fn from(m: Msg) -> Self {
        Stop::Refused(m)
    }
}
impl From<CoreError> for Stop {
    fn from(e: CoreError) -> Self {
        match e {
            CoreError::Refused(m) => Stop::Refused(m),
            e => Stop::Error(e),
        }
    }
}
impl From<loro::LoroError> for Stop {
    fn from(e: loro::LoroError) -> Self {
        Stop::Error(e.into())
    }
}

pub fn refuse(id: &str) -> Stop {
    Stop::Refused(Msg::new(id))
}

/// What an action sees while it runs.
pub struct Exec<'a> {
    pub store: &'a mut Store,
    pub ctx: &'a Ctx,
    /// Id of the running action.
    pub action: &'a str,
    pub settings: Resolved,
    confirm: &'a [String],
    warnings: Vec<Warning>,
    notices: Vec<Msg>,
    /// Set by actions that replace the whole file (import, wipe).
    pub replaced: bool,
}

impl<'a> Exec<'a> {
    pub fn doc(&self) -> &PersonDoc {
        &self.store.doc
    }
    pub fn ids(&mut self) -> &mut IdGen {
        &mut self.store.ids
    }
    pub fn new_id(&mut self) -> String {
        self.store.ids.id()
    }
    pub fn checks(&self) -> &dyn PlanChecks {
        self.store.checks.as_ref()
    }
    pub fn today(&self) -> chrono::NaiveDate {
        self.ctx.today()
    }
    /// Add a warning (checked at the next [`Self::gate`]).
    pub fn warn(&mut self, key: &str, msg: Msg) {
        self.warnings.push(Warning::new(key, msg));
    }
    pub fn warn_all(&mut self, w: Vec<Warning>) {
        self.warnings.extend(w);
    }
    /// Stop here if a warning has not been confirmed. Call before writing.
    pub fn gate(&mut self) -> Result<(), Stop> {
        let open: Vec<Warning> = self
            .warnings
            .iter()
            .filter(|w| !self.confirm.contains(&w.key))
            .cloned()
            .collect();
        if open.is_empty() {
            Ok(())
        } else {
            Err(Stop::Confirm(open))
        }
    }
    /// A notice given only once in the person's life (e.g. "nothing here is medical").
    pub fn notice_once(&mut self, key: &str, msg: Msg) -> Result<(), Stop> {
        if self.store.doc.simple_root(SHOWN).contains_key(key) {
            return Ok(());
        }
        self.store.doc.set_simple(
            SHOWN,
            key,
            &json!({"at": self.ctx.stamp(), "by": self.ctx.author.as_str()}),
        )?;
        self.notices.push(msg);
        Ok(())
    }
    pub fn create(
        &mut self,
        kind: Kind,
        id: &str,
        fields: &Map<String, Value>,
    ) -> Result<(), Stop> {
        let Store { doc, ids, .. } = &mut *self.store;
        doc.create_record(kind, id, fields, self.ctx, &mut || ids.id())?;
        Ok(())
    }
    pub fn update(
        &mut self,
        kind: Kind,
        id: &str,
        fields: &Map<String, Value>,
    ) -> Result<(), Stop> {
        let Store { doc, ids, .. } = &mut *self.store;
        doc.update_record(kind, id, fields, self.ctx, &mut || ids.id())?;
        Ok(())
    }
    /// A live record, or refused.
    pub fn need(&self, kind: Kind, id: &str) -> Result<Value, Stop> {
        if !self.store.doc.live(kind, id) {
            return Err(Stop::Refused(Msg::new("refused-not-found").text("id", id)));
        }
        Ok(self.store.doc.view(kind, id).unwrap_or_default())
    }
}

struct DocLookup<'a>(&'a PersonDoc);
impl Lookup for DocLookup<'_> {
    fn exists(&self, kind: Kind, id: &str) -> bool {
        self.0.live(kind, id)
    }
}

/// All actions, built once.
pub fn catalogue() -> &'static [ActionSpec] {
    static C: OnceLock<Vec<ActionSpec>> = OnceLock::new();
    C.get_or_init(|| {
        let mut v = vec![];
        facts::register(&mut v);
        sessions::register(&mut v);
        misc::register(&mut v);
        data::register(&mut v);
        v
    })
}

pub fn find(id: &str) -> Option<&'static ActionSpec> {
    catalogue().iter().find(|a| a.id == id)
}

/// Run a request against a store. Nothing is written unless the answer is `Done`.
pub fn execute(store: &mut Store, ctx: &Ctx, req: &Request) -> Result<Response, CoreError> {
    let Some(spec) = find(&req.action) else {
        return Ok(Response::Refused {
            msg: Msg::new("refused-action-unknown").text("action", &req.action),
        });
    };
    if !spec.authors.is_empty() && !spec.authors.contains(&ctx.author) {
        return Ok(Response::Refused {
            msg: Msg::new("refused-author").with_ref("action", &spec.label_id()),
        });
    }
    let settings = SettingsCatalog::shipped().resolve(&store.doc.person_settings());
    let args = match schema::validate(&spec.fields, &req.args, &settings, &DocLookup(&store.doc)) {
        Ok(a) => a,
        Err(m) => return Ok(Response::Refused { msg: m }),
    };
    let mut x = Exec {
        store,
        ctx,
        action: &spec.id,
        settings,
        confirm: &req.confirm,
        warnings: vec![],
        notices: vec![],
        replaced: false,
    };
    let out = (spec.run)(&mut x, &args);
    let (notices, replaced) = (std::mem::take(&mut x.notices), x.replaced);
    match out {
        Ok(result) => {
            if spec.kind == ActionKind::Write && !replaced {
                store.doc.commit(ctx, &spec.id);
                crate::purge::step(store, ctx)?;
            }
            if spec.kind == ActionKind::Write {
                store.save()?;
            }
            store.clean();
            Ok(Response::Done { result, notices })
        }
        Err(stop) => {
            // Nothing may stay half-written: actions only write after their checks.
            debug_assert!(
                store.doc.loro.get_pending_txn_len() == 0,
                "action {} wrote before stopping",
                spec.id
            );
            match stop {
                Stop::Refused(msg) => Ok(Response::Refused { msg }),
                Stop::Confirm(warnings) => Ok(Response::NeedsConfirmation { warnings }),
                Stop::Error(e) => Err(e),
            }
        }
    }
}

/// Self-description of the whole catalogue.
pub fn describe_all(store: &Store) -> Value {
    let s = SettingsCatalog::shipped().resolve(&store.doc.person_settings());
    Value::Array(catalogue().iter().map(|a| a.describe(&s)).collect())
}

// ---- helpers shared by the action files

pub(crate) fn s<'a>(a: &'a Map<String, Value>, k: &str) -> Option<&'a str> {
    a.get(k).and_then(Value::as_str)
}

pub(crate) fn date(a: &Map<String, Value>, k: &str) -> Option<chrono::NaiveDate> {
    s(a, k).and_then(|t| chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d").ok())
}

pub(crate) fn date_of(v: &Value) -> Option<chrono::NaiveDate> {
    v.as_str()
        .and_then(|t| chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d").ok())
}

/// Fields without the given names.
pub(crate) fn without(a: &Map<String, Value>, names: &[&str]) -> Map<String, Value> {
    a.iter()
        .filter(|(k, _)| !names.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

pub(crate) fn spec(
    id: &str,
    kind: ActionKind,
    fields: Vec<Field>,
    authors: &'static [Author],
    run: RunFn,
) -> ActionSpec {
    ActionSpec {
        id: id.into(),
        kind,
        fields,
        authors,
        run,
        rubric: None,
    }
}

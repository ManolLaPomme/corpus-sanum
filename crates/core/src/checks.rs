//! Checks that need the planning engine (pain, fatigue, load).
//!
//! The engine arrives at step 2; until then [`NoEngine`] finds nothing.
//! Every change of a planned session or a goal goes through these checks,
//! whoever asks (person, AI, connector).

use crate::actions::Warning;
use crate::doc::PersonDoc;
use serde_json::Value;

/// A planned session as it would be after the change.
pub struct SessionChange<'a> {
    /// `None` for a new session.
    pub id: Option<&'a str>,
    pub session: &'a Value,
}

pub trait PlanChecks: Send + Sync {
    /// Pain, fatigue and load warnings for a session placed or changed.
    fn session_change(&self, doc: &PersonDoc, change: &SessionChange) -> Vec<Warning>;
    /// "Goal out of reach" and similar warnings for a new or changed goal.
    fn goal_change(&self, doc: &PersonDoc, goal: &Value) -> Vec<Warning>;
}

/// No engine yet: no engine warning.
pub struct NoEngine;

impl PlanChecks for NoEngine {
    fn session_change(&self, _: &PersonDoc, _: &SessionChange) -> Vec<Warning> {
        vec![]
    }
    fn goal_change(&self, _: &PersonDoc, _: &Value) -> Vec<Warning> {
        vec![]
    }
}

//! The context of a change: who, from which device, and when.
//! "Now" is an input: the core never reads the system clock.

use chrono::{NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};

/// Who made a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Author {
    /// The person herself, from a screen or the command line.
    Person,
    /// The AI, after the person agreed.
    AiApproved,
    /// An outside assistant through the connector.
    Connector,
    /// The migration tool.
    Migration,
    /// The application itself (plan, housekeeping, import).
    App,
}

impl Author {
    pub const ALL: [Author; 5] = // fixed: number of authors listed below
        [
            Author::Person,
            Author::AiApproved,
            Author::Connector,
            Author::Migration,
            Author::App,
        ];
    pub fn as_str(self) -> &'static str {
        match self {
            Author::Person => "person",
            Author::AiApproved => "ai_approved",
            Author::Connector => "connector",
            Author::Migration => "migration",
            Author::App => "app",
        }
    }
    pub fn parse(s: &str) -> Option<Author> {
        Author::ALL.into_iter().find(|a| a.as_str() == s)
    }
}

#[derive(Clone, Debug)]
pub struct Ctx {
    /// Local date and time of the change, given by the caller.
    pub now: NaiveDateTime,
    pub author: Author,
    /// Stable identifier of the device making the change.
    pub device: String,
}

impl Ctx {
    pub fn new(now: NaiveDateTime, author: Author, device: &str) -> Self {
        Ctx {
            now,
            author,
            device: device.to_string(),
        }
    }
    pub fn today(&self) -> NaiveDate {
        self.now.date()
    }
    /// The time stamp written in the data (ISO 8601, minute precision kept as given).
    pub fn stamp(&self) -> String {
        self.now.format("%Y-%m-%dT%H:%M:%S").to_string()
    }
}

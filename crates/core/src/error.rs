//! Errors. Every error that can reach a person carries a [`Msg`]
//! (message id + values), never a sentence.

use crate::msg::Msg;

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    /// The request is impossible (only the impossible is refused).
    #[error("refused: {0:?}")]
    Refused(Msg),
    /// A file could not be read or written.
    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
    /// A file exists but cannot be decoded.
    #[error("unreadable file: {0}")]
    Corrupt(String),
    /// Loro reported an error.
    #[error("data engine error: {0}")]
    Loro(String),
    /// The incoming data belongs to an older generation (after "delete everything").
    #[error("obsolete generation {got}, current is {current}")]
    ObsoleteGeneration { got: i64, current: i64 },
    /// The incoming data belongs to another person.
    #[error("wrong person")]
    WrongPerson,
}

pub type Result<T> = std::result::Result<T, CoreError>;

impl CoreError {
    pub fn refused(id: &str) -> Self {
        CoreError::Refused(Msg::new(id))
    }

    /// The message shown to the person for this error.
    pub fn to_msg(&self) -> Msg {
        match self {
            CoreError::Refused(m) => m.clone(),
            CoreError::Io(e) => Msg::new("error-io").text("detail", &e.to_string()),
            CoreError::Corrupt(d) => Msg::new("error-corrupt").text("detail", d),
            CoreError::Loro(d) => Msg::new("error-engine").text("detail", d),
            CoreError::ObsoleteGeneration { got, current } => Msg::new("error-obsolete-generation")
                .num("got", *got as f64)
                .num("current", *current as f64),
            CoreError::WrongPerson => Msg::new("error-wrong-person"),
        }
    }
}

impl From<loro::LoroError> for CoreError {
    fn from(e: loro::LoroError) -> Self {
        CoreError::Loro(e.to_string())
    }
}

impl From<loro::LoroEncodeError> for CoreError {
    fn from(e: loro::LoroEncodeError) -> Self {
        CoreError::Loro(e.to_string())
    }
}

impl From<serde_json::Error> for CoreError {
    fn from(e: serde_json::Error) -> Self {
        CoreError::Corrupt(e.to_string())
    }
}

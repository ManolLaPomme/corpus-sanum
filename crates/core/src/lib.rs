//! Corpus core: the person's data, the action catalogue, settings, sync,
//! deletion, export and backup. No screen, no network, no system clock:
//! "now" is always an input ([`Ctx`]).

pub mod actions;
pub mod audit;
pub mod backup;
pub mod catalog;
pub mod checks;
pub mod cleanup;
pub mod conflicts;
pub mod ctx;
pub mod doc;
pub mod error;
pub mod export;
pub mod hex;
pub mod ids;
pub mod json;
pub mod msg;
pub mod purge;
pub mod schema;
pub mod settings;
pub mod store;
pub mod sync;

pub use ctx::{Author, Ctx};
pub use doc::{Kind, PersonDoc};
pub use error::{CoreError, Result};
pub use msg::{Arg, Msg};
pub use store::Store;

/// Version of the data format written in every person file. A file of a newer
/// format is refused, never changed. Bump it only together with a step in
/// [`store`] that converts older files (after keeping a copy of them).
pub const FORMAT_VERSION: i64 = 1;

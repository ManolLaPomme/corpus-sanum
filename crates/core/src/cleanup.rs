//! Cleanups after "erase for good" and "delete everything": the previous file
//! version, watch recordings and backup copies that still hold what is gone.
//!
//! A cleanup is noted per folder in the device's own file (`local.json`)
//! before the change it follows, done as far as possible, and kept until it
//! is finished: a backup folder that is not there (cloud not mounted, card
//! removed) or a damaged copy does not stop the rest, and is tried again
//! after every action, every exchange and every opening. The person is told
//! what is left ([`messages`]).

use crate::ctx::{Author, Ctx};
use crate::msg::Msg;
use crate::store::{CACHE_DIR, DAMAGED, FILE, Store, WATCH_DIR};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pending {
    /// Copies of the generations before this one must go ("delete everything").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub below_generation: Option<i64>,
    /// Erased records and their watch recordings must go from the copies.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub scrub: bool,
    /// What could not be cleaned at the last try (missing folder, damaged copy).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<PathBuf>,
}

impl Pending {
    pub fn below_generation(g: i64) -> Pending {
        Pending {
            below_generation: Some(g),
            ..Default::default()
        }
    }
    pub fn scrub() -> Pending {
        Pending {
            scrub: true,
            ..Default::default()
        }
    }
    pub fn merge(&mut self, o: &Pending) {
        self.below_generation = self.below_generation.max(o.below_generation);
        self.scrub |= o.scrub;
    }
}

/// What the cleanups need to know about the current file.
pub struct Gone {
    pub person: String,
    pub generation: i64,
    pub records: Vec<(crate::Kind, String)>,
    /// Watch recordings of erased sessions (file names).
    pub files: Vec<String>,
    pub peer: u64,
}

pub fn run(store: &mut Store) {
    let gone = Gone {
        person: store.doc.person(),
        generation: store.doc.generation(),
        records: crate::purge::erased(&store.doc),
        files: crate::purge::erased_files(&store.doc),
        peer: store.ids.peer(),
    };
    for (dir, mut p) in std::mem::take(&mut store.local.pending) {
        // A deletion interrupted before its new copy was saved deleted nothing.
        if p.below_generation.is_some_and(|g| g > gone.generation) {
            p.below_generation = None;
        }
        if p.below_generation.is_none() && !p.scrub {
            continue;
        }
        p.left = if dir.as_os_str().is_empty() {
            store
                .dir
                .clone()
                .map(|d| own_folder(&d, &p, &gone))
                .unwrap_or_default()
        } else {
            crate::backup::clean(&dir, &p, &gone)
        };
        if !p.left.is_empty() {
            store.local.pending.insert(dir, p);
        }
    }
}

/// Remove a file or folder; what cannot be removed is added to `left`.
pub fn remove(p: &Path, left: &mut Vec<PathBuf>) {
    let r = if p.is_dir() {
        fs::remove_dir_all(p)
    } else if p.exists() {
        fs::remove_file(p)
    } else {
        Ok(())
    };
    if r.is_err() {
        left.push(p.to_path_buf());
    }
}

/// This device's folder: the version before and damaged copies hold the old
/// history; recordings of erased sessions (or all of them, after a deletion).
fn own_folder(dir: &Path, p: &Pending, gone: &Gone) -> Vec<PathBuf> {
    let mut left = vec![];
    let names = fs::read_dir(dir).into_iter().flatten().flatten();
    for e in names {
        let name = e.file_name().to_string_lossy().to_string();
        let old_version = [".prev", ".tmp"]
            .iter()
            .any(|x| name == format!("{FILE}{x}"))
            || name.starts_with(&format!("{FILE}{DAMAGED}"));
        if old_version {
            remove(&e.path(), &mut left);
        }
    }
    if p.below_generation.is_some() {
        remove(&dir.join(WATCH_DIR), &mut left);
        remove(&dir.join(CACHE_DIR), &mut left);
    } else {
        for f in &gone.files {
            remove(&dir.join(WATCH_DIR).join(f), &mut left);
        }
    }
    left
}

/// The context of the cleanups: written by the application itself.
pub fn app_ctx(device: &str) -> Ctx {
    Ctx::new(chrono::NaiveDateTime::default(), Author::App, device)
}

/// One message per folder where something is left to clean.
pub fn messages(store: &Store) -> Vec<Msg> {
    store
        .local
        .pending
        .iter()
        .map(|(dir, p)| {
            let m = Msg::new("notice-cleanup-pending").num("count", p.left.len() as f64);
            if dir.as_os_str().is_empty() {
                m.with_ref("folder", "cleanup-this-device")
            } else {
                m.text("folder", &dir.display().to_string())
            }
        })
        .collect()
}

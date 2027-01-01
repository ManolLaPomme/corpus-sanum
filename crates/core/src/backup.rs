//! Dated backup copies in a folder chosen once (cloud folder, memory card...).
//!
//! `<folder>/<person id>/<YYYY-MM-DD>.loro` holds the state of that day,
//! without history (deleted text is not in it). Watch recordings are copied
//! to `<folder>/<person id>/watch/`. Kept: the latest copy of each of the N
//! most recent days, and of each of the M most recent months (settings).

use crate::cleanup::{Gone, Pending, remove};
use crate::ctx::Ctx;
use crate::error::Result;
use crate::store::{Store, WATCH_DIR, safe_write};
use chrono::{Datelike, NaiveDate};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

fn person_dir(dir: &Path, person: &str) -> PathBuf {
    dir.join(person)
}

/// Which dated copies to keep.
pub fn retain(dates: &[NaiveDate], daily: usize, monthly: usize) -> BTreeSet<NaiveDate> {
    let mut sorted: Vec<NaiveDate> = dates.to_vec();
    sorted.sort();
    sorted.dedup();
    sorted.reverse();
    let mut keep: BTreeSet<NaiveDate> = sorted.iter().take(daily).copied().collect();
    let mut months: Vec<(i32, u32)> = vec![];
    for d in &sorted {
        let m = (d.year(), d.month());
        if !months.contains(&m) {
            if months.len() == monthly {
                break;
            }
            months.push(m);
            keep.insert(*d); // the latest copy of that month
        }
    }
    keep
}

pub fn list(dir: &Path, person: &str) -> Vec<(NaiveDate, PathBuf)> {
    let mut v = vec![];
    for e in fs::read_dir(person_dir(dir, person))
        .into_iter()
        .flatten()
        .flatten()
    {
        let p = e.path();
        if let Some(d) = p
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".loro"))
            .and_then(|n| NaiveDate::parse_from_str(n, "%Y-%m-%d").ok())
        {
            v.push((d, p));
        }
    }
    v.sort();
    v
}

/// Write today's copy, copy new watch recordings, drop old copies.
pub fn run(store: &mut Store, dir: &Path, ctx: &Ctx) -> Result<Vec<PathBuf>> {
    let person = store.doc.person();
    let pd = person_dir(dir, &person);
    let dir = dir.to_path_buf();
    // Known before anything is written there, so later cleanups never forget it.
    if !store.local.backup_dirs.contains(&dir) {
        store.local.backup_dirs.push(dir.clone());
        store.save_local()?;
    }
    fs::create_dir_all(&pd)?;
    let erased = crate::purge::erased(&store.doc);
    let erased_files = crate::purge::erased_files(&store.doc);
    let snapshot = store.doc.loro.export(loro::ExportMode::Snapshot)?;
    let copy = crate::purge::scrub_copy(&snapshot, &erased, store.ids.peer(), ctx)?;
    let path = pd.join(format!("{}.loro", ctx.today().format("%Y-%m-%d")));
    safe_write(&path, &copy, |b| {
        crate::doc::PersonDoc::from_bytes(b, 1).is_ok()
    })?;
    let prev = path.with_extension("loro.prev");
    if prev.exists() {
        fs::remove_file(prev)?;
    }
    if let Some(sd) = &store.dir {
        let src = sd.join(WATCH_DIR);
        if src.is_dir() {
            let dst = pd.join(WATCH_DIR);
            fs::create_dir_all(&dst)?;
            for e in fs::read_dir(&src)?.flatten() {
                let target = dst.join(e.file_name());
                let gone = erased_files.contains(&e.file_name().to_string_lossy().to_string());
                if !target.exists() && !gone {
                    fs::copy(e.path(), target)?;
                }
            }
        }
    }
    let s = crate::settings::SettingsCatalog::shipped().resolve(&store.doc.person_settings());
    let all = list(&dir, &person);
    let keep = retain(
        &all.iter().map(|x| x.0).collect::<Vec<_>>(),
        s.usize("backup.daily_copies"),
        s.usize("backup.monthly_copies"),
    );
    for (d, p) in &all {
        if !keep.contains(d) {
            fs::remove_file(p)?;
        }
    }
    Ok(list(&dir, &person).into_iter().map(|x| x.1).collect())
}

/// Clean one backup folder; returns what could not be cleaned. A missing folder
/// (not mounted, card removed) and a damaged copy are left for a later try.
pub fn clean(dir: &Path, p: &Pending, gone: &Gone) -> Vec<PathBuf> {
    if !dir.is_dir() {
        return vec![dir.to_path_buf()];
    }
    let pd = person_dir(dir, &gone.person);
    let mut left = vec![];
    let ctx = crate::cleanup::app_ctx("");
    let read = |p: &Path| {
        fs::read(p).ok().and_then(|b| {
            crate::doc::PersonDoc::from_bytes(&b, gone.peer)
                .ok()
                .map(|d| (b, d))
        })
    };
    if let Some(g) = p.below_generation {
        // Delete everything: every file of the older generations, readable or not.
        remove(&pd.join(WATCH_DIR), &mut left);
        let current: Vec<PathBuf> = list(dir, &gone.person)
            .into_iter()
            .filter(|(_, f)| read(f).is_some_and(|(_, d)| d.generation() >= g))
            .map(|x| x.1)
            .collect();
        for e in fs::read_dir(&pd).into_iter().flatten().flatten() {
            if !current.contains(&e.path()) {
                remove(&e.path(), &mut left);
            }
        }
    }
    if p.scrub {
        for (_, f) in list(dir, &gone.person) {
            match read(&f) {
                None => left.push(f),
                Some((bytes, _)) => {
                    let clean = crate::purge::scrub_copy(&bytes, &gone.records, gone.peer, &ctx);
                    let written = clean.and_then(|c| safe_write(&f, &c, |_| true));
                    if written.is_err() {
                        left.push(f.clone());
                    }
                    remove(&f.with_extension("loro.prev"), &mut left);
                }
            }
        }
        for name in &gone.files {
            remove(&pd.join(WATCH_DIR).join(name), &mut left);
        }
    }
    left
}

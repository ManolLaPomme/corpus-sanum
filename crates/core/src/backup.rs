//! Dated backup copies in a folder chosen once (cloud folder, memory card...).
//!
//! `<folder>/<person id>/<YYYY-MM-DD>.loro` holds the state of that day,
//! without history (deleted text is not in it). Watch recordings are copied
//! to `<folder>/<person id>/watch/`. Kept: the latest copy of each of the N
//! most recent days, and of each of the M most recent months (settings).

use crate::ctx::Ctx;
use crate::doc::Kind;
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
    fs::create_dir_all(&pd)?;
    let erased = crate::purge::erased(&store.doc);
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
                if !target.exists() {
                    fs::copy(e.path(), target)?;
                }
            }
        }
    }
    let s = crate::settings::SettingsCatalog::shipped().resolve(&store.doc.person_settings());
    let all = list(dir, &person);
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
    let dir = dir.to_path_buf();
    if !store.local.backup_dirs.contains(&dir) {
        store.local.backup_dirs.push(dir);
        store.save_local()?;
    }
    Ok(list(dir_of(store, &person), &person)
        .into_iter()
        .map(|x| x.1)
        .collect())
}

fn dir_of<'a>(store: &'a Store, person: &str) -> &'a Path {
    store
        .local
        .backup_dirs
        .iter()
        .rev()
        .find(|d| person_dir(d, person).exists())
        .map(PathBuf::as_path)
        .unwrap_or(Path::new(""))
}

/// Remove erased records from every copy in a backup folder.
pub fn scrub_backups(
    dir: &Path,
    person: &str,
    erased: &[(Kind, String)],
    peer: u64,
    ctx: &Ctx,
) -> Result<()> {
    for (_, p) in list(dir, person) {
        let b = fs::read(&p)?;
        let clean = crate::purge::scrub_copy(&b, erased, peer, ctx)?;
        safe_write(&p, &clean, |_| true)?;
        let prev = p.with_extension("loro.prev");
        if prev.exists() {
            fs::remove_file(prev)?;
        }
    }
    Ok(())
}

/// Delete every copy of this person in a backup folder.
pub fn delete_person_backups(dir: &Path, person: &str) -> Result<()> {
    let pd = person_dir(dir, person);
    if pd.exists() {
        fs::remove_dir_all(pd)?;
    }
    Ok(())
}

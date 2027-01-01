//! Real deletion. Loro keeps deleted text in its history: it must be trimmed,
//! in this order (tested): 1) every device has the other devices' changes;
//! 2) ONE device writes a common point; 3) every device receives it;
//! 4) every device trims its history at that point.
//!
//! Here: an erase writes a *request* (kinds and ids, never the content). The
//! *leader* (smallest active device id) writes a *round* whose point is the
//! single-head version just after it. Each device writes an *ack* once it
//! has the point. A device trims only when every active device has acked:
//! changes written before an ack are then already here, and changes written
//! after depend on the point, so nothing is ever refused. If changes were
//! written at the same time as the point, Loro keeps the history; the trim is
//! then detected as ineffective and the leader starts a new round.
//! After an effective trim, the previous file version, the format copies and
//! the known backups are cleaned too.

use crate::ctx::Ctx;
use crate::doc::{Kind, PURGES, PersonDoc};
use crate::error::{CoreError, Result};
use crate::json::{from_loro, to_loro};
use crate::store::Store;
use loro::{ExportMode, Frontiers, LoroMap};
use serde_json::json;

pub const REQUESTS: &str = "purge_requests";

use crate::hex::{decode as unhex, encode as hex};

/// Record a request to erase these records for real (ids only).
pub fn request(doc: &PersonDoc, ctx: &Ctx, req_id: &str, kind: Kind, ids: &[String]) -> Result<()> {
    let v =
        json!({"kind": kind.as_str(), "ids": ids, "at": ctx.stamp(), "by": ctx.author.as_str()});
    doc.loro.get_map(REQUESTS).insert(req_id, to_loro(&v))?;
    Ok(())
}

/// All records ever erased: (kind, id).
pub fn erased(doc: &PersonDoc) -> Vec<(Kind, String)> {
    let mut out = vec![];
    for (_, r) in doc.simple_root(REQUESTS) {
        if let Some(k) = r["kind"].as_str().and_then(Kind::parse) {
            for id in r["ids"].as_array().into_iter().flatten() {
                if let Some(i) = id.as_str() {
                    out.push((k, i.to_string()));
                }
            }
        }
    }
    out
}

struct Round {
    id: String,
    point: Option<Frontiers>,
    covers: Vec<String>,
    acks: Vec<String>,
    ok: Option<bool>,
}

fn rounds(doc: &PersonDoc) -> Vec<Round> {
    let root = doc.loro.get_map(PURGES);
    let all = from_loro(&root.get_deep_value());
    let mut v: Vec<Round> = all
        .as_object()
        .into_iter()
        .flatten()
        .map(|(id, r)| Round {
            id: id.clone(),
            point: r["point"]
                .as_str()
                .and_then(unhex)
                .and_then(|b| Frontiers::decode(&b).ok()),
            covers: r["covers"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_str().map(String::from))
                .collect(),
            acks: r["acks"]
                .as_object()
                .map(|o| o.keys().cloned().collect())
                .unwrap_or_default(),
            ok: r["ok"].as_bool(),
        })
        .collect();
    v.sort_by(|a, b| a.id.cmp(&b.id));
    v
}

fn round_map(doc: &PersonDoc, id: &str) -> Result<LoroMap> {
    Ok(doc.loro.get_map(PURGES).ensure_mergeable_map(id)?)
}

/// Requests not yet covered by an effective round.
fn uncovered(doc: &PersonDoc, rs: &[Round]) -> Vec<String> {
    let mut v: Vec<String> = doc
        .simple_root(REQUESTS)
        .keys()
        .filter(|r| {
            !rs.iter()
                .any(|x| x.ok == Some(true) && x.covers.contains(r))
        })
        .cloned()
        .collect();
    v.sort();
    v
}

/// Advance the deletion protocol as far as this device can. Returns true if
/// the document changed. Call after every write and every sync.
pub fn step(store: &mut Store, ctx: &Ctx) -> Result<bool> {
    let mut changed = false;
    let me = store.local.device.clone();
    let active = store.active_devices();
    if !active.contains(&me) {
        return Ok(false);
    }
    let leader = active.first().cloned().unwrap_or_default();
    let mut tried: Vec<String> = vec![];
    loop {
        let rs = rounds(&store.doc);
        // 2-3: ack every point we have.
        let to_ack: Vec<String> = rs
            .iter()
            .filter(|r| r.point.is_some() && !r.acks.contains(&me))
            .map(|r| r.id.clone())
            .collect();
        if !to_ack.is_empty() {
            for id in to_ack {
                round_map(&store.doc, &id)?
                    .ensure_mergeable_map("acks")?
                    .insert(&me, ctx.stamp())?;
            }
            store.doc.commit(ctx, "purge.ack");
            changed = true;
            continue;
        }
        // 4: trim at the newest complete point, unless reached or known ineffective.
        let complete = rs.iter().rev().find(|r| {
            r.point.is_some()
                && r.ok != Some(false)
                && active.iter().all(|d| r.acks.contains(d))
                && !tried.contains(&r.id)
        });
        if let Some(r) = complete {
            let point = r.point.clone().unwrap_or_default();
            tried.push(r.id.clone());
            let mut effective = reached(&store.doc, &point);
            if !effective {
                effective = trim(store, &point)?;
                if effective {
                    clean_copies(store)?;
                }
                changed = true;
            }
            if me == leader && r.ok.is_none() {
                round_map(&store.doc, &r.id)?.insert("ok", effective)?;
                store.doc.commit(ctx, "purge.report");
                changed = true;
            }
            continue;
        }
        // 2: the leader starts a round when requests wait and no round is open.
        let open = rs.iter().any(|r| r.point.is_none() || r.ok.is_none());
        let todo = uncovered(&store.doc, &rs);
        if me == leader && !open && !todo.is_empty() {
            let id = store.ids.id();
            let m = round_map(&store.doc, &id)?;
            m.insert("covers", to_loro(&json!(todo)))?;
            m.insert("by", me.as_str())?;
            m.insert("at", ctx.stamp())?;
            store.doc.commit(ctx, "purge.round");
            let point = store.doc.loro.oplog_frontiers();
            round_map(&store.doc, &id)?.insert("point", hex(&point.encode()))?;
            store.doc.commit(ctx, "purge.point");
            changed = true;
            continue;
        }
        break;
    }
    Ok(changed)
}

/// The history already starts at (or after) this point.
fn reached(doc: &PersonDoc, point: &Frontiers) -> bool {
    let root = doc.loro.shallow_since_frontiers();
    if root == *point {
        return true;
    }
    if root.is_empty() {
        return false;
    }
    match (
        doc.loro.frontiers_to_vv(point),
        doc.loro.frontiers_to_vv(&root),
    ) {
        (None, _) => true,
        (Some(p), Some(r)) => r
            .partial_cmp(&p)
            .is_some_and(|o| o != std::cmp::Ordering::Less),
        _ => false,
    }
}

/// Trim the history at `point`. Returns whether the history really starts there.
fn trim(store: &mut Store, point: &Frontiers) -> Result<bool> {
    let bytes = store.doc.loro.export(ExportMode::shallow_snapshot(point))?;
    let doc = PersonDoc::from_bytes(&bytes, store.ids.peer())?;
    let effective = doc.loro.shallow_since_frontiers() == *point;
    store.replace_doc(doc)?;
    Ok(effective)
}

/// Remove erased records from a copy of the file (backup, format copy) and drop its history.
pub fn scrub_copy(
    bytes: &[u8],
    erased: &[(Kind, String)],
    peer: u64,
    ctx: &Ctx,
) -> Result<Vec<u8>> {
    let doc = PersonDoc::from_bytes(bytes, peer)?;
    for (k, id) in erased {
        if doc.exists(*k, id) {
            doc.remove_record(*k, id)?;
        }
    }
    // One commit so the version has a single head, then keep only the state.
    doc.loro
        .get_map(crate::doc::META)
        .insert("scrubbed_at", ctx.stamp())?;
    doc.commit(ctx, "purge.scrub");
    let f = doc.loro.oplog_frontiers();
    let out = doc.loro.export(ExportMode::shallow_snapshot(&f))?;
    let check = PersonDoc::from_bytes(&out, peer)?;
    if check.loro.shallow_since_frontiers() != f {
        return Err(CoreError::Corrupt(
            "copy history could not be trimmed".into(),
        ));
    }
    Ok(out)
}

/// After an effective trim: the previous version and the copies still hold the history.
fn clean_copies(store: &mut Store) -> Result<()> {
    let erased = erased(&store.doc);
    let ctx = Ctx::new(
        chrono::NaiveDateTime::default(),
        crate::Author::App,
        &store.local.device,
    );
    if let Some(dir) = store.dir.clone() {
        // The file was just written from the trimmed document; its previous version was not.
        store.save()?;
        let prev = dir.join(format!("{}.prev", crate::store::FILE));
        if prev.exists() {
            std::fs::remove_file(&prev)?;
        }
        for e in std::fs::read_dir(&dir)?.flatten() {
            let p = e.path();
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_string();
            if name.starts_with("person.format-") && name.ends_with(".loro") {
                let b = std::fs::read(&p)?;
                let clean = scrub_copy(&b, &erased, store.ids.peer(), &ctx)?;
                crate::store::safe_write(&p, &clean, |_| true)?;
                let pp = dir.join(format!("{name}.prev"));
                if pp.exists() {
                    std::fs::remove_file(pp)?;
                }
            }
        }
    }
    for b in store.local.backup_dirs.clone() {
        crate::backup::scrub_backups(&b, &store.doc.person(), &erased, store.ids.peer(), &ctx)?;
    }
    Ok(())
}

/// Facts linked by replacement to `id` (the whole history of one thing).
pub fn fact_chain(doc: &PersonDoc, id: &str) -> Vec<String> {
    let mut links: Vec<(String, Option<String>)> = vec![];
    doc.each_field(Kind::Fact, "replaces", |fid, r| {
        links.push((
            fid.to_string(),
            r.and_then(|v| v.as_str().map(String::from)),
        ))
    });
    let mut set = vec![id.to_string()];
    loop {
        let before = set.len();
        for (f, r) in &links {
            let linked = r
                .as_ref()
                .is_some_and(|r| set.contains(r) || set.contains(f));
            if linked {
                for x in [Some(f.clone()), r.clone()].into_iter().flatten() {
                    if !set.contains(&x) && doc.exists(Kind::Fact, &x) {
                        set.push(x);
                    }
                }
            }
        }
        if set.len() == before {
            break;
        }
    }
    set.sort();
    set
}

pub fn pending(doc: &PersonDoc) -> bool {
    let rs = rounds(doc);
    !uncovered(doc, &rs).is_empty()
}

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
//! After an effective trim, the previous file version and the known backups
//! are cleaned too ([`crate::cleanup`]).
//!
//! Erasing wins over a change made elsewhere at the same time: a fact that
//! took over from an erased fact (its successor, written by another device
//! before it knew) is erased as well, on every device that sees it.

use crate::ctx::Ctx;
use crate::doc::{Kind, PURGES, PersonDoc};
use crate::error::{CoreError, Result};
use crate::json::{from_loro, to_loro};
use crate::store::Store;
use loro::{ExportMode, Frontiers, LoroMap};
use serde_json::json;

pub const REQUESTS: &str = "purge_requests";

use crate::hex::{decode as unhex, encode as hex};

/// Erase these records now and record a request to drop them from the history
/// everywhere (ids and watch file names only, never the content).
pub fn erase(store: &mut Store, ctx: &Ctx, kind: Kind, ids: &[String]) -> Result<()> {
    let mut files = vec![];
    for id in ids {
        if kind == Kind::Done {
            let watch = store.doc.field(Kind::Done, id, "watch_activity");
            for name in
                std::iter::once(id.clone()).chain(watch.and_then(|w| w.as_str().map(String::from)))
            {
                files.push(crate::store::watch_file_name(&name));
            }
        }
        store.doc.remove_record(kind, id)?;
    }
    let v = json!({"kind": kind.as_str(), "ids": ids, "files": files, "at": ctx.stamp(), "by": ctx.author.as_str()});
    let req_id = store.ids.id();
    store
        .doc
        .loro
        .get_map(REQUESTS)
        .insert(&req_id, to_loro(&v))?;
    // Backup copies have no history: they can be cleaned at once.
    store.mark(&crate::cleanup::Pending::scrub());
    Ok(())
}

/// Watch recordings of erased sessions (file names).
pub fn erased_files(doc: &PersonDoc) -> Vec<String> {
    doc.simple_root(REQUESTS)
        .values()
        .flat_map(|r| r["files"].as_array().cloned().unwrap_or_default())
        .filter_map(|f| f.as_str().map(String::from))
        .collect()
}

/// Facts that took over from an erased fact, arrived since: erase them too.
fn extend(store: &mut Store, ctx: &Ctx) -> Result<bool> {
    let mut gone: Vec<String> = erased(&store.doc)
        .into_iter()
        .filter(|(k, _)| *k == Kind::Fact)
        .map(|x| x.1)
        .collect();
    let mut more: Vec<String> = vec![];
    loop {
        let mut found = vec![];
        store.doc.each_field(Kind::Fact, "replaces", |id, r| {
            if r.as_ref()
                .and_then(|v| v.as_str())
                .is_some_and(|r| gone.iter().any(|g| g == r))
                && !gone.iter().any(|g| g == id)
            {
                found.push(id.to_string());
            }
        });
        if found.is_empty() {
            break;
        }
        gone.extend(found.iter().cloned());
        more.extend(found);
    }
    if more.is_empty() {
        return Ok(false);
    }
    erase(store, ctx, Kind::Fact, &more)?;
    store.doc.commit(ctx, "purge.extend");
    Ok(true)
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
    /// Active devices when the round was opened: all of them must ack, even one that
    /// some device has removed since (it may still hold changes from before).
    devices: Vec<String>,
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
            devices: r["devices"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_str().map(String::from))
                .collect(),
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
    changed |= extend(store, ctx)?;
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
        // A device of an open round was removed since: the leader gives the round up;
        // a new one, opened after the removal, takes its requests.
        let stale: Vec<String> = rs
            .iter()
            .filter(|r| r.ok.is_none() && r.devices.iter().any(|d| !active.contains(d)))
            .map(|r| r.id.clone())
            .collect();
        if me == leader && !stale.is_empty() {
            for id in stale {
                round_map(&store.doc, &id)?.insert("ok", false)?;
            }
            store.doc.commit(ctx, "purge.abandon");
            changed = true;
            continue;
        }
        // 4: trim at the newest complete point, unless reached or known ineffective.
        let complete = rs.iter().rev().find(|r| {
            r.point.is_some()
                && r.ok != Some(false)
                && active.iter().chain(&r.devices).all(|d| r.acks.contains(d))
                && !tried.contains(&r.id)
        });
        if let Some(r) = complete {
            let point = r.point.clone().unwrap_or_default();
            tried.push(r.id.clone());
            let mut effective = reached(&store.doc, &point);
            if !effective {
                // Noted before trimming: the old history must not stay in the copies.
                store.mark(&crate::cleanup::Pending::scrub());
                effective = trim(store, &point)?;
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
            m.insert("devices", to_loro(&json!(active)))?;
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

/// Erased records whose text may still be in this device's history: their
/// deletion point is not reached here yet.
pub fn history_holds_erased(doc: &PersonDoc) -> bool {
    let rs = rounds(doc);
    doc.simple_root(REQUESTS).keys().any(|req| {
        !rs.iter()
            .any(|r| r.covers.contains(req) && r.point.as_ref().is_some_and(|p| reached(doc, p)))
    })
}

pub fn pending(doc: &PersonDoc) -> bool {
    let rs = rounds(doc);
    !uncovered(doc, &rs).is_empty()
}

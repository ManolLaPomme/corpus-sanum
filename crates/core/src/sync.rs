//! Exchange of changes between devices of the same person, without network
//! assumptions: packets may be lost, duplicated, reordered; devices may stop
//! at any time. Each packet says which changes the sender has, so the other
//! side can send what is missing; repeating the exchange converges.
//!
//! Generations: "delete everything" starts a new generation. A packet from
//! an older generation is refused and its sender is told to wipe itself; a
//! device receiving a newer generation wipes its files first, then takes
//! the new data. A device that stayed off during the deletion brings nothing back.

use crate::ctx::Ctx;
use crate::doc::PersonDoc;
use crate::error::{CoreError, Result};
use crate::purge;
use crate::store::Store;
use loro::{ExportMode, VersionVector};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Packet {
    pub person: String,
    pub generation: i64,
    pub from: String,
    /// Changes the sender has (encoded version vector).
    pub version: Vec<u8>,
    /// Changes for the receiver (Loro updates or snapshot), maybe empty.
    pub data: Vec<u8>,
    /// The sender asks for everything (it has just been reset).
    #[serde(default)]
    pub want_all: bool,
}

/// What the receiver should do next.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Imported (or nothing to import).
    Ok,
    /// The sender is from an older generation: nothing imported.
    SenderObsolete,
    /// This device was from an older generation: it wiped its files and waits for the data.
    Reset,
    /// The packet repeats changes this device already has and has since trimmed:
    /// nothing imported; the sender should send again from this device's current version.
    Resend,
    /// The sender's changes depend on history this device has trimmed (it was removed
    /// from the device list): nothing imported, the sender must start again from a copy.
    SenderMustRejoin,
}

fn vv_of(doc: &PersonDoc) -> Vec<u8> {
    doc.loro.oplog_vv().encode()
}

/// The packet to send to a peer, given what we last heard it has.
pub fn packet_for(store: &Store, peer_version: Option<&[u8]>) -> Result<Packet> {
    let doc = &store.doc;
    let data = match peer_version.and_then(|b| VersionVector::decode(b).ok()) {
        Some(vv) if doc.person() != String::new() => {
            match doc.loro.export(ExportMode::updates(&vv)) {
                Ok(d) => d,
                // The peer is behind our trimmed history: send the whole state.
                Err(_) => doc.loro.export(ExportMode::Snapshot)?,
            }
        }
        _ if doc.person().is_empty() => vec![],
        _ => doc.loro.export(ExportMode::Snapshot)?,
    };
    Ok(Packet {
        person: store.local_person(),
        generation: doc.generation(),
        from: store.local.device.clone(),
        version: vv_of(doc),
        data,
        want_all: doc.person().is_empty(),
    })
}

impl Store {
    /// The person this device belongs to (kept even while its file is empty after a reset).
    pub fn local_person(&self) -> String {
        let p = self.doc.person();
        if p.is_empty() {
            self.reset_person.clone().unwrap_or_default()
        } else {
            p
        }
    }
}

/// Receive a packet.
pub fn receive(store: &mut Store, ctx: &Ctx, p: &Packet) -> Result<Outcome> {
    if p.person != store.local_person() {
        return Err(CoreError::WrongPerson);
    }
    let blank = store.doc.person().is_empty();
    let mine = store.doc.generation();
    if !blank && p.generation < mine {
        return Ok(Outcome::SenderObsolete);
    }
    if !blank && p.generation > mine {
        // Delete everything here first, then wait for the new generation's data.
        let person = store.doc.person();
        store.delete_files()?;
        store.doc = PersonDoc::empty(store.ids.peer())?;
        store.reset_person = Some(person);
        if p.data.is_empty() {
            return Ok(Outcome::Reset);
        }
    }
    if p.data.is_empty() {
        return Ok(Outcome::Ok);
    }
    let before = store.doc.loro.oplog_vv();
    match store.doc.loro.import(&p.data) {
        Ok(_) => {}
        Err(e) => {
            let msg = e.to_string();
            if msg.contains("trimmed") || msg.contains("shallow") {
                // An active device only sends such changes in a late or repeated packet.
                return Ok(if store.active_devices().contains(&p.from) {
                    Outcome::Resend
                } else {
                    Outcome::SenderMustRejoin
                });
            }
            return Err(CoreError::Loro(msg));
        }
    }
    if store.doc.person().is_empty() {
        // Only partial data so far (e.g. pieces of a newer generation): wait.
        return Ok(Outcome::Ok);
    }
    let mut changed = store.doc.loro.oplog_vv() != before;
    if blank {
        store.reset_person = None;
        if !store.active_devices().contains(&store.local.device) {
            let r = store.execute(
                ctx,
                &crate::actions::Request::new(
                    "device.register",
                    json!({"device": store.local.device, "name": store.local.device_name}),
                ),
            )?;
            debug_assert!(r.is_done());
        }
        changed = true;
    }
    changed |= purge::step(store, ctx)?;
    if changed {
        store.save()?;
    }
    Ok(Outcome::Ok)
}

/// Pair a new device: register it first (so no deletion round forgets it),
/// then give it a copy of the file to pass to [`Store::join`].
pub fn invite(store: &mut Store, ctx: &Ctx, device: &str, name: &str) -> Result<Vec<u8>> {
    let r = store.execute(
        ctx,
        &crate::actions::Request::new("device.register", json!({"device": device, "name": name})),
    )?;
    if let crate::actions::Response::Refused { msg } = r {
        return Err(CoreError::Refused(msg));
    }
    Ok(store.doc.loro.export(ExportMode::Snapshot)?)
}

/// This device was removed and its changes are refused: start again from a copy of
/// a current device. Changes not yet shared are lost (the device was removed).
pub fn rejoin(store: &mut Store, ctx: &Ctx, copy: &[u8]) -> Result<()> {
    let person = store.local_person();
    store.delete_files()?;
    store.doc = PersonDoc::from_bytes(copy, store.ids.peer())?;
    if store.doc.person() != person {
        return Err(CoreError::WrongPerson);
    }
    store.reset_person = None;
    let r = store.execute(
        ctx,
        &crate::actions::Request::new(
            "device.register",
            json!({"device": store.local.device, "name": store.local.device_name}),
        ),
    )?;
    debug_assert!(r.is_done());
    Ok(())
}

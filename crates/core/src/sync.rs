//! Exchange of changes between devices of the same person, without network
//! assumptions: packets may be lost, duplicated, reordered; devices may stop
//! at any time. Each packet says which changes the sender has, so the other
//! side can send what is missing; repeating the exchange converges.
//!
//! What is received is first applied to a copy in memory and checked (same
//! person, same generation, a format this version reads); only then does it
//! replace the current data. Nothing is written when the check fails.
//!
//! Generations: "delete everything" starts a new generation. A packet from
//! an older generation is refused: a device that stayed off during the
//! deletion brings nothing back. A packet of a newer generation must carry
//! the whole new copy; this device takes it only once the person has said
//! yes ([`accept_wipe`]), and deletes its old files only after the new copy
//! is saved.

use crate::cleanup::Pending;
use crate::ctx::{Author, Ctx};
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
}

/// What the receiver should do next.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Imported (or nothing to import).
    Ok,
    /// The sender is from an older generation: nothing imported.
    SenderObsolete,
    /// The sender deleted everything: nothing changed yet; ask the person, then
    /// call [`accept_wipe`] with the same packet.
    ConfirmWipe,
    /// Everything was deleted here too, and the new generation taken.
    Wiped,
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
        Some(vv) => match doc.loro.export(ExportMode::updates(&vv)) {
            Ok(d) => d,
            // The peer is behind our trimmed history: send the whole state.
            Err(_) => doc.loro.export(ExportMode::Snapshot)?,
        },
        None => doc.loro.export(ExportMode::Snapshot)?,
    };
    Ok(Packet {
        person: doc.person(),
        generation: doc.generation(),
        from: store.local.device.clone(),
        version: vv_of(doc),
        data,
    })
}

/// Does the history here still hold erased text (the deletion waits for other
/// devices)? A packet written now may carry it.
pub fn holds_erased_text(store: &Store) -> bool {
    purge::history_holds_erased(&store.doc)
}

/// Receive a packet. A deletion of everything waits for the person.
pub fn receive(store: &mut Store, ctx: &Ctx, p: &Packet) -> Result<Outcome> {
    receive_with(store, ctx, p, false)
}

/// Receive a packet whose sender deleted everything, after the person said yes.
pub fn accept_wipe(store: &mut Store, ctx: &Ctx, p: &Packet) -> Result<Outcome> {
    if ctx.author != Author::Person {
        return Err(CoreError::refused("refused-author"));
    }
    receive_with(store, ctx, p, true)
}

fn receive_with(store: &mut Store, ctx: &Ctx, p: &Packet, wipe: bool) -> Result<Outcome> {
    let person = store.doc.person();
    if p.person != person {
        return Err(CoreError::WrongPerson);
    }
    let mine = store.doc.generation();
    if p.generation < mine {
        return Ok(Outcome::SenderObsolete);
    }
    if p.generation > mine {
        // The whole new copy, built and checked before anything changes here.
        let doc = PersonDoc::from_bytes(&p.data, store.ids.peer())
            .map_err(|_| CoreError::refused("refused-copy-incomplete"))?;
        doc.check_copy(&person, p.generation)?;
        if !wipe {
            return Ok(Outcome::ConfirmWipe);
        }
        store.adopt(doc, ctx, Pending::below_generation(p.generation))?;
        return Ok(Outcome::Wiped);
    }
    if p.data.is_empty() {
        return Ok(Outcome::Ok);
    }
    let before = store.doc.loro.oplog_vv();
    let trial = store.doc.loro.fork();
    trial.set_peer_id(store.doc.loro.peer_id())?;
    if let Err(e) = trial.import(&p.data) {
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
    let trial = PersonDoc { loro: trial };
    trial.check_copy(&person, mine)?;
    let changed = trial.loro.oplog_vv() != before;
    store.doc = trial;
    let stepped = purge::step(store, ctx)?;
    if changed || stepped {
        store.save()?;
    }
    store.clean();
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
    let doc = PersonDoc::from_bytes(copy, store.ids.peer())?;
    let (mine, theirs) = (store.doc.generation(), doc.generation());
    doc.check_copy(&store.doc.person(), theirs)?;
    if theirs < mine {
        return Err(CoreError::refused("refused-copy-incomplete"));
    }
    // The old history may hold text erased elsewhere since; a newer copy ends a generation.
    let mut cleanup = Pending::scrub();
    if theirs > mine {
        cleanup.merge(&Pending::below_generation(theirs));
    }
    store.adopt(doc, ctx, cleanup)
}

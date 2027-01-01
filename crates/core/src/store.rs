//! Files of one person on one device.
//!
//! ```text
//! <dir>/person.loro        the person's file (Loro snapshot)
//! <dir>/person.loro.prev   the version before (kept by safe writing)
//! <dir>/person.loro.tmp    only while writing
//! <dir>/person.loro.damaged-N  a damaged file, set aside (never read again)
//! <dir>/local.json         this device only: device id, backup folders, cleanups to do
//! <dir>/watch/             watch recordings (never change; not in the Loro file)
//! <dir>/cache/             recomputed data (plan, indicators): may be deleted
//! ```
//!
//! Safe writing: write the new version next to the file, flush it, read it
//! back and check it, then move the current file to `.prev` and the new one
//! in place. On opening, a damaged current file is set aside under another
//! name (so it never replaces the version before), the person is told, and
//! the first readable of `.tmp` and `.prev` is opened.
//!
//! Replacing the whole file (delete everything, a new generation received, a
//! fresh copy after removal) follows one order: build the new copy, check it,
//! save it, and only then clean what the old one left (see [`crate::cleanup`]).

use crate::actions::{self, Request, Response};
use crate::checks::{NoEngine, PlanChecks};
use crate::cleanup::Pending;
use crate::ctx::{Author, Ctx};
use crate::doc::{DEVICES, PersonDoc};
use crate::error::{CoreError, Result};
use crate::ids::IdGen;
use crate::msg::Msg;
use loro::ExportMode;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const FILE: &str = "person.loro";
pub const LOCAL: &str = "local.json";
pub const WATCH_DIR: &str = "watch";
pub const CACHE_DIR: &str = "cache";
pub const DAMAGED: &str = ".damaged-";

/// What this device keeps for itself (never synced, never exported).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Local {
    pub device: String,
    #[serde(default)]
    pub device_name: String,
    /// Backup folders this device has written to (cleaned on erase and delete).
    #[serde(default)]
    pub backup_dirs: Vec<PathBuf>,
    /// Last version heard from each other device (hex), to send only what it lacks.
    #[serde(default)]
    pub peers: BTreeMap<String, String>,
    /// Cleanups not finished yet, per folder (empty path: this device's folder).
    #[serde(default)]
    pub pending: BTreeMap<PathBuf, Pending>,
    /// When this device first saw each deleted record (`kind/id` -> time), for the
    /// days before erasing it for good.
    #[serde(default)]
    pub deleted_seen: BTreeMap<String, String>,
}

pub struct Store {
    /// `None`: kept in memory only (tests, simulations).
    pub dir: Option<PathBuf>,
    pub doc: PersonDoc,
    pub local: Local,
    pub ids: IdGen,
    pub checks: Box<dyn PlanChecks>,
    /// Things to tell the person about the files (damaged file set aside...), filled on opening.
    pub notices: Vec<Msg>,
}

fn with_ext(p: &Path, ext: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(ext);
    PathBuf::from(s)
}

/// Write `bytes` to `path` safely. `check` must accept the bytes read back.
pub fn safe_write(path: &Path, bytes: &[u8], check: impl Fn(&[u8]) -> bool) -> Result<()> {
    let tmp = with_ext(path, ".tmp");
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    let back = fs::read(&tmp)?;
    if back != bytes || !check(&back) {
        let _ = fs::remove_file(&tmp);
        return Err(CoreError::Corrupt("written file does not read back".into()));
    }
    if path.exists() {
        fs::rename(path, with_ext(path, ".prev"))?;
    }
    fs::rename(&tmp, path)?;
    if let Some(parent) = path.parent()
        && let Ok(d) = fs::File::open(parent)
    {
        let _ = d.sync_all();
    }
    Ok(())
}

/// Read the current version. A damaged current file is moved aside (never read,
/// never written over); then `.tmp` (a finished write not yet moved in place) or
/// `.prev` is read. Returns the bytes and the notices for the person.
pub fn safe_read(path: &Path, check: impl Fn(&[u8]) -> bool) -> Result<(Vec<u8>, Vec<Msg>)> {
    let mut notices = vec![];
    match fs::read(path) {
        Ok(b) if check(&b) => return Ok((b, notices)),
        Ok(_) => {
            let aside = (1..)
                .map(|n| with_ext(path, &format!("{DAMAGED}{n}")))
                .find(|p| !p.exists())
                .unwrap_or_default();
            fs::rename(path, &aside)?;
            notices
                .push(Msg::new("notice-file-damaged").text("path", &aside.display().to_string()));
        }
        Err(_) => {}
    }
    let tmp = with_ext(path, ".tmp");
    if let Ok(b) = fs::read(&tmp)
        && check(&b)
    {
        // A write that was checked but not moved in place: finish it.
        fs::rename(&tmp, path)?;
        return Ok((b, notices));
    }
    if let Ok(b) = fs::read(with_ext(path, ".prev"))
        && check(&b)
    {
        if notices.is_empty() {
            notices.push(Msg::new("notice-previous-version-opened"));
        }
        // It becomes the current version again; the version before stays as it is.
        safe_write(path, &b, &check)?;
        return Ok((b, notices));
    }
    Err(CoreError::Corrupt(format!(
        "no readable version of {}",
        path.display()
    )))
}

fn readable(b: &[u8]) -> bool {
    PersonDoc::from_bytes(b, 1).is_ok()
}

impl Store {
    /// A new person on a new device. Returns the store; call the `person.welcome`
    /// action next to get the one-time notices.
    pub fn create(
        dir: Option<&Path>,
        ctx: &Ctx,
        device_name: &str,
        mut ids: IdGen,
    ) -> Result<Store> {
        if let Some(d) = dir {
            fs::create_dir_all(d)?;
            if d.join(FILE).exists() {
                return Err(CoreError::refused("refused-store-exists"));
            }
        }
        let person = ids.id();
        let doc = PersonDoc::create(&person, 1, ids.peer(), ctx)?;
        let mut s = Store::new(dir, doc, Local::new(ctx, device_name), ids);
        s.save_local()?;
        s.register_self(ctx)?;
        Ok(s)
    }

    fn new(dir: Option<&Path>, doc: PersonDoc, local: Local, ids: IdGen) -> Store {
        Store {
            dir: dir.map(Path::to_path_buf),
            doc,
            local,
            ids,
            checks: Box::new(NoEngine),
            notices: vec![],
        }
    }

    /// A device joining with a copy of the person's file, made by [`crate::sync::invite`] on a device
    /// that already has it.
    pub fn join(
        dir: Option<&Path>,
        bytes: &[u8],
        ctx: &Ctx,
        device_name: &str,
        mut ids: IdGen,
    ) -> Result<Store> {
        if let Some(d) = dir {
            fs::create_dir_all(d)?;
        }
        let doc = PersonDoc::from_bytes(bytes, ids.peer())?;
        doc.check_copy(&doc.person(), doc.generation())?;
        let mut s = Store::new(dir, doc, Local::new(ctx, device_name), ids);
        s.save_local()?;
        if !s.active_devices().contains(&ctx.device) {
            s.register_self(ctx)?;
        } else {
            s.save()?;
        }
        Ok(s)
    }

    /// Register this device in the person's file (done by the application itself).
    fn register_self(&mut self, ctx: &Ctx) -> Result<()> {
        let app = Ctx::new(ctx.now, Author::App, &self.local.device);
        let r = self.execute(
            &app,
            &Request::new(
                "device.register",
                json!({"device": self.local.device, "name": self.local.device_name}),
            ),
        )?;
        debug_assert!(r.is_done(), "device registration: {r:?}");
        Ok(())
    }

    pub fn open(dir: &Path) -> Result<Store> {
        Store::open_with(dir, IdGen::from_os())
    }

    pub fn open_with(dir: &Path, mut ids: IdGen) -> Result<Store> {
        let local: Local = serde_json::from_slice(&fs::read(dir.join(LOCAL))?)?;
        let (bytes, notices) = safe_read(&dir.join(FILE), readable)?;
        let doc = PersonDoc::from_bytes(&bytes, ids.peer())?;
        // No format step exists yet: a newer file is refused, never changed.
        if doc.format() > crate::FORMAT_VERSION {
            return Err(CoreError::refused("refused-format-newer"));
        }
        let mut s = Store::new(Some(dir), doc, local, ids);
        s.notices = notices;
        s.clean();
        Ok(s)
    }

    pub fn execute(&mut self, ctx: &Ctx, req: &Request) -> Result<Response> {
        actions::execute(self, ctx, req)
    }

    pub fn path(&self) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.join(FILE))
    }

    /// Write the person's file (no-op in memory).
    pub fn save(&mut self) -> Result<()> {
        let Some(p) = self.path() else { return Ok(()) };
        let bytes = self.doc.loro.export(ExportMode::Snapshot)?;
        safe_write(&p, &bytes, readable)
    }

    pub fn save_local(&self) -> Result<()> {
        if let Some(d) = &self.dir {
            safe_write(
                &d.join(LOCAL),
                &serde_json::to_vec_pretty(&self.local)?,
                |b| serde_json::from_slice::<Local>(b).is_ok(),
            )?;
        }
        Ok(())
    }

    /// Active devices (registered, not removed), sorted.
    pub fn active_devices(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .doc
            .simple_root(DEVICES)
            .into_iter()
            .filter(|(_, d)| d.get("removed_at").is_none_or(|r| r.is_null()))
            .map(|(k, _)| k)
            .collect();
        v.sort();
        v
    }

    /// Replace the document by a trimmed version of itself.
    pub fn replace_doc(&mut self, doc: PersonDoc) -> Result<()> {
        self.doc = doc;
        self.save()
    }

    /// Take a whole new copy of the person's file (checked by the caller): note what the old
    /// one leaves behind, save the new one, register this device in it, then clean.
    pub fn adopt(&mut self, doc: PersonDoc, ctx: &Ctx, cleanup: Pending) -> Result<()> {
        self.mark(&cleanup);
        self.doc = doc;
        self.save()?;
        if !self.active_devices().contains(&self.local.device) {
            self.register_self(ctx)?;
        }
        self.clean();
        Ok(())
    }

    /// Note a cleanup for this device's folder and every backup folder (kept until done).
    pub fn mark(&mut self, cleanup: &Pending) {
        let dirs = std::iter::once(PathBuf::new()).chain(self.local.backup_dirs.clone());
        for d in dirs {
            self.local.pending.entry(d).or_default().merge(cleanup);
        }
        // Written before the change it cleans after: an interruption leaves it noted.
        let _ = self.save_local();
    }

    /// Do the cleanups noted, as far as possible; what cannot be done stays noted.
    pub fn clean(&mut self) {
        if self.local.pending.is_empty() {
            return;
        }
        crate::cleanup::run(self);
        let _ = self.save_local();
    }

    /// Cleanups still to do, as messages for the person.
    pub fn pending_messages(&self) -> Vec<Msg> {
        crate::cleanup::messages(self)
    }

    /// Save a watch recording (kept as is, outside the Loro file).
    pub fn put_watch_file(&self, activity_id: &str, bytes: &[u8]) -> Result<Option<PathBuf>> {
        let Some(d) = &self.dir else { return Ok(None) };
        let w = d.join(WATCH_DIR);
        fs::create_dir_all(&w)?;
        let p = w.join(watch_file_name(activity_id));
        safe_write(&p, bytes, |_| true)?;
        Ok(Some(p))
    }
}

impl Local {
    fn new(ctx: &Ctx, device_name: &str) -> Local {
        Local {
            device: ctx.device.clone(),
            device_name: device_name.into(),
            ..Default::default()
        }
    }
}

/// File name of a watch recording (the activity id, made safe for a file name).
pub fn watch_file_name(activity_id: &str) -> String {
    let name: String = activity_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{name}.fit")
}

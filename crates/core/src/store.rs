//! Files of one person on one device.
//!
//! ```text
//! <dir>/person.loro        the person's file (Loro snapshot)
//! <dir>/person.loro.prev   the version before (kept by safe writing)
//! <dir>/person.loro.tmp    only while writing
//! <dir>/person.format-N.loro  copy taken before a format change
//! <dir>/local.json         this device only: device id, known backup folders
//! <dir>/watch/             watch recordings (never change; not in the Loro file)
//! <dir>/cache/             recomputed data (plan, indicators): may be deleted
//! ```
//!
//! Safe writing: write the new version next to the file, flush it, read it
//! back and check it, then move the current file to `.prev` and the new one
//! in place. On opening, the first readable of current, `.tmp`, `.prev` wins.

use crate::actions::{self, Request, Response};
use crate::checks::{NoEngine, PlanChecks};
use crate::ctx::Ctx;
use crate::doc::{DEVICES, PersonDoc};
use crate::error::{CoreError, Result};
use crate::ids::IdGen;
use loro::ExportMode;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const FILE: &str = "person.loro";
pub const LOCAL: &str = "local.json";
pub const WATCH_DIR: &str = "watch";
pub const CACHE_DIR: &str = "cache";

/// What this device keeps for itself (never synced, never exported).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Local {
    pub device: String,
    #[serde(default)]
    pub device_name: String,
    /// Backup folders this device has written to (scrubbed on delete).
    #[serde(default)]
    pub backup_dirs: Vec<PathBuf>,
    /// Last version heard from each other device (hex), to send only what it lacks.
    #[serde(default)]
    pub peers: std::collections::BTreeMap<String, String>,
}

pub struct Store {
    /// `None`: kept in memory only (tests, simulations).
    pub dir: Option<PathBuf>,
    pub doc: PersonDoc,
    pub local: Local,
    pub ids: IdGen,
    pub checks: Box<dyn PlanChecks>,
    /// Person id kept while the file is empty after a reset (new generation coming).
    pub reset_person: Option<String>,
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

/// Read the first readable version among current, `.tmp`, `.prev`.
pub fn safe_read(path: &Path, check: impl Fn(&[u8]) -> bool) -> Result<Vec<u8>> {
    for p in [
        path.to_path_buf(),
        with_ext(path, ".tmp"),
        with_ext(path, ".prev"),
    ] {
        if let Ok(b) = fs::read(&p)
            && check(&b)
        {
            return Ok(b);
        }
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
        let local = Local {
            device: ctx.device.clone(),
            device_name: device_name.into(),
            backup_dirs: vec![],
            peers: Default::default(),
        };
        let mut s = Store {
            dir: dir.map(Path::to_path_buf),
            doc,
            local,
            ids,
            checks: Box::new(NoEngine),
            reset_person: None,
        };
        s.save_local()?;
        s.register_self(ctx)?;
        Ok(s)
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
        let local = Local {
            device: ctx.device.clone(),
            device_name: device_name.into(),
            backup_dirs: vec![],
            peers: Default::default(),
        };
        let mut s = Store {
            dir: dir.map(Path::to_path_buf),
            doc,
            local,
            ids,
            checks: Box::new(NoEngine),
            reset_person: None,
        };
        s.save_local()?;
        if !s.active_devices().contains(&ctx.device) {
            s.register_self(ctx)?;
        } else {
            s.save()?;
        }
        Ok(s)
    }

    fn register_self(&mut self, ctx: &Ctx) -> Result<()> {
        let r = self.execute(
            ctx,
            &Request::new(
                "device.register",
                json!({"device": ctx.device, "name": self.local.device_name}),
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
        let bytes = safe_read(&dir.join(FILE), readable)?;
        let doc = PersonDoc::from_bytes(&bytes, ids.peer())?;
        let mut s = Store {
            dir: Some(dir.to_path_buf()),
            doc,
            local,
            ids,
            checks: Box::new(NoEngine),
            reset_person: None,
        };
        s.upgrade_format(&bytes)?;
        Ok(s)
    }

    /// Bring an older file to the current format, after keeping a copy of it.
    fn upgrade_format(&mut self, original: &[u8]) -> Result<()> {
        let f = self.doc.format();
        if f == crate::FORMAT_VERSION {
            return Ok(());
        }
        if f > crate::FORMAT_VERSION {
            return Err(CoreError::refused("refused-format-newer"));
        }
        if let Some(d) = &self.dir {
            let copy = d.join(format!("person.format-{f}.loro"));
            safe_write(&copy, original, readable)?;
        }
        // Format steps, one per version. 0 -> 1: the format number itself.
        let meta = self.doc.loro.get_map(crate::doc::META);
        meta.insert("format", crate::FORMAT_VERSION)?;
        let ctx = Ctx::new(
            chrono::NaiveDateTime::default(),
            crate::Author::App,
            &self.local.device,
        );
        self.doc.commit(&ctx, "format.upgrade");
        self.save()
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

    /// Replace the document (after trimming or adopting a new generation).
    pub fn replace_doc(&mut self, doc: PersonDoc) -> Result<()> {
        self.doc = doc;
        self.save()
    }

    /// Delete every file of this person on this device, and the backups it knows.
    pub fn delete_files(&mut self) -> Result<()> {
        for b in self.local.backup_dirs.clone() {
            crate::backup::delete_person_backups(&b, &self.doc.person())?;
        }
        if let Some(d) = &self.dir {
            for name in fs::read_dir(d)?.flatten() {
                let p = name.path();
                let keep = p.file_name().is_some_and(|n| n == LOCAL);
                if keep {
                    continue;
                }
                if p.is_dir() {
                    fs::remove_dir_all(&p)?
                } else {
                    fs::remove_file(&p)?
                }
            }
        }
        Ok(())
    }

    /// Save a watch recording (kept as is, outside the Loro file).
    pub fn put_watch_file(&self, activity_id: &str, bytes: &[u8]) -> Result<Option<PathBuf>> {
        let Some(d) = &self.dir else { return Ok(None) };
        let w = d.join(WATCH_DIR);
        fs::create_dir_all(&w)?;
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
        let p = w.join(format!("{name}.fit"));
        safe_write(&p, bytes, |_| true)?;
        Ok(Some(p))
    }
}

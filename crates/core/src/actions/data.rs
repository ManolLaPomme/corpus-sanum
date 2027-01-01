//! Whole-file actions (export, import, backup, delete everything, migration
//! restore) and read actions.

use super::*;
use crate::schema::{Ty, opt, req};
use crate::settings::SettingsCatalog;

const KIND: Ty = Ty::Enum(
    "kind",
    &[
        "facts",
        "planned",
        "done",
        "checkins",
        "conditions",
        "revisions",
        "cycles",
        "messages",
    ],
);
const PATH: Ty = Ty::Text(crate::schema::Lim::No);
const PERSON: &[Author] = &[Author::Person];

pub fn register(v: &mut Vec<ActionSpec>) {
    v.push(spec(
        "data.show",
        ActionKind::Read,
        vec![
            opt("kind", KIND),
            opt("id", Ty::Id),
            opt("include_deleted", Ty::Bool),
        ],
        &[],
        show,
    ));
    v.push(spec(
        "settings.list",
        ActionKind::Read,
        vec![],
        &[],
        settings_list,
    ));
    v.push(spec(
        "conflict.list",
        ActionKind::Read,
        vec![],
        &[],
        conflict_list,
    ));
    v.push(spec(
        "data.export",
        ActionKind::Read,
        vec![opt("path", PATH)],
        &[],
        export,
    ));
    v.push(spec(
        "data.import",
        ActionKind::Write,
        vec![req("export", Ty::Json)],
        &[],
        import,
    ));
    v.push(spec(
        "backup.run",
        ActionKind::Read,
        vec![req("folder", PATH)],
        &[],
        backup,
    ));
    v.push(spec(
        "data.wipe_all",
        ActionKind::Write,
        vec![],
        PERSON,
        wipe_all,
    ));
    v.push(spec(
        "backup.forget",
        ActionKind::Write,
        vec![req("folder", PATH)],
        PERSON,
        backup_forget,
    ));
    v.push(spec(
        "record.restore",
        ActionKind::Write,
        vec![
            req("kind", KIND),
            req("id", Ty::Id),
            req("record", Ty::Json),
        ],
        &[Author::Migration],
        restore,
    ));
}

fn show(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let deleted = a
        .get("include_deleted")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let doc = x.doc();
    let kinds: Vec<Kind> = match s(a, "kind").and_then(Kind::parse) {
        Some(k) => vec![k],
        None => Kind::ALL.to_vec(),
    };
    if let (Some(id), [k]) = (s(a, "id"), kinds.as_slice()) {
        return doc
            .view(*k, id)
            .ok_or_else(|| Stop::Refused(Msg::new("refused-not-found").text("id", id)));
    }
    let mut out = Map::new();
    for k in kinds {
        let mut m = Map::new();
        let mut ids = doc.ids(k);
        ids.sort();
        for id in ids {
            if deleted || doc.live(k, &id) {
                m.insert(id.clone(), doc.view(k, &id).unwrap_or_default());
            }
        }
        out.insert(k.as_str().into(), Value::Object(m));
    }
    Ok(Value::Object(out))
}

fn settings_list(x: &mut Exec, _: &Map<String, Value>) -> Result<Value, Stop> {
    let cat = SettingsCatalog::shipped();
    let list: Vec<Value> = cat
        .items
        .iter()
        .map(|s| {
            let (v, layer) = &x.settings.values[&s.key];
            let mut d = serde_json::to_value(s).unwrap_or_default();
            d["shipped"] = d["value"].take();
            d["value"] = v.clone();
            d["layer"] = json!(layer);
            d["label"] = json!(s.label_id());
            d
        })
        .collect();
    Ok(json!({ "version": x.settings.version(), "settings": list }))
}

fn conflict_list(x: &mut Exec, _: &Map<String, Value>) -> Result<Value, Stop> {
    Ok(Value::Array(crate::conflicts::list(x.doc())))
}

fn export(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let e = crate::export::export(x.doc(), x.ctx);
    if let Some(p) = s(a, "path") {
        let bytes = serde_json::to_vec_pretty(&e).map_err(CoreError::from)?;
        crate::store::safe_write(std::path::Path::new(p), &bytes, |b| {
            serde_json::from_slice::<Value>(b).is_ok()
        })?;
        let prev = std::path::PathBuf::from(format!("{p}.prev"));
        if prev.exists() {
            std::fs::remove_file(prev).map_err(CoreError::from)?;
        }
        return Ok(json!({ "path": p }));
    }
    Ok(e)
}

fn has_records(doc: &PersonDoc) -> bool {
    Kind::ALL.iter().any(|k| doc.count(*k) > 0) || !doc.person_settings().is_empty()
}

/// Import into empty data. The device keeps its own person id and generation: an
/// export never takes a device back to an older generation.
fn import(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    if has_records(x.doc()) {
        return Err(refuse("refused-import-not-empty"));
    }
    let v = a.get("export").unwrap_or(&Value::Null);
    crate::export::check_header(v)?;
    x.gate()?;
    let data = &v["data"];
    let doc = &x.store.doc;
    for (k, m) in data[crate::doc::META].as_object().into_iter().flatten() {
        if !["person", "generation", "format"].contains(&k.as_str()) {
            doc.set_simple(crate::doc::META, k, m)?;
        }
    }
    for root in [
        crate::doc::SETTINGS,
        crate::doc::SHOWN,
        crate::doc::SET_ASIDE,
    ] {
        for (k, m) in data[root].as_object().into_iter().flatten() {
            doc.set_simple(root, k, m)?;
        }
    }
    let person = doc.person();
    for k in Kind::ALL {
        for (id, rec) in data[k.as_str()].as_object().into_iter().flatten() {
            let mut r = rec
                .as_object()
                .cloned()
                .ok_or_else(|| refuse("refused-import-not-an-export"))?;
            r.insert("person".into(), json!(person));
            x.store.doc.restore_record(k, id, &r)?;
        }
    }
    Ok(json!({ "person": person }))
}

fn backup(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let dir = std::path::PathBuf::from(s(a, "folder").unwrap_or_default());
    let files = crate::backup::run(x.store, &dir, x.ctx)?;
    Ok(json!({ "copies": files.iter().map(|p| p.display().to_string()).collect::<Vec<_>>() }))
}

/// Stop using a backup folder (and stop trying to clean it): what it holds stays there.
fn backup_forget(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let dir = std::path::PathBuf::from(s(a, "folder").unwrap_or_default());
    if !x.store.local.backup_dirs.contains(&dir) {
        return Err(Stop::Refused(
            Msg::new("refused-not-found").text("id", &dir.display().to_string()),
        ));
    }
    x.warn("backup-forget", Msg::new("warn-backup-forget"));
    x.gate()?;
    x.store.local.backup_dirs.retain(|d| *d != dir);
    x.store.local.pending.remove(&dir);
    x.store.save_local()?;
    Ok(json!({ "folder": dir.display().to_string() }))
}

/// Delete everything: a new generation, saved before the old files are deleted.
/// The devices stay paired.
fn wipe_all(x: &mut Exec, _: &Map<String, Value>) -> Result<Value, Stop> {
    x.warn("wipe-all", Msg::new("warn-wipe-all"));
    x.gate()?;
    let person = x.doc().person();
    let generation = x.doc().generation() + 1;
    let devices = x.doc().simple_root(crate::doc::DEVICES);
    let active = x.store.active_devices();
    let peer = x.ids().peer();
    let doc = PersonDoc::create(&person, generation, peer, x.ctx)?;
    for d in active {
        doc.set_simple(crate::doc::DEVICES, &d, &devices[&d])?;
    }
    doc.commit(x.ctx, "data.wipe_all");
    let cleanup = crate::cleanup::Pending::below_generation(generation);
    x.store.adopt(doc, x.ctx, cleanup)?;
    x.replaced = true;
    Ok(json!({ "generation": generation }))
}

fn restore(x: &mut Exec, a: &Map<String, Value>) -> Result<Value, Stop> {
    let k = s(a, "kind").and_then(Kind::parse).unwrap_or(Kind::Fact);
    let id = s(a, "id").unwrap_or_default().to_string();
    if x.doc().exists(k, &id) {
        return Err(refuse("refused-id-exists"));
    }
    let Some(rec) = a.get("record").and_then(Value::as_object) else {
        return Err(refuse("refused-field-type"));
    };
    x.gate()?;
    let mut r = rec.clone();
    r.entry("person").or_insert(json!(x.doc().person()));
    x.store.doc.restore_record(k, &id, &r)?;
    Ok(json!({ "id": id }))
}

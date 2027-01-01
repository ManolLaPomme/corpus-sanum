//! `corpus`: the application without a screen. Every change goes through the
//! action catalogue, with the same checks and warnings as the screens.

use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use corpus_core::actions::{Request, Response, describe_all};
use corpus_core::ids::IdGen;
use corpus_core::msg::Msg;
use corpus_core::sync::{self, Outcome, Packet};
use corpus_core::{Author, Ctx, Store};
use corpus_i18n::I18n;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const APP: &str = include_str!("../../../app.toml");
/// Exit code: nothing changed, warnings wait for a confirmation.
const EXIT_CONFIRM: u8 = 2; // fixed: exit code of the command line
const EXIT_FAIL: u8 = 1;

#[derive(Parser)]
#[command(name = "corpus", disable_help_subcommand = true)]
struct Cli {
    /// Folder holding one person's data on this device.
    #[arg(long, global = true, default_value = ".")]
    store: PathBuf,
    /// Today's date (YYYY-MM-DD); default: the system date (UTC).
    #[arg(long, global = true)]
    today: Option<NaiveDate>,
    /// Time of day (HH:MM).
    #[arg(long, global = true)]
    time: Option<NaiveTime>,
    /// Language of the messages (folder name under the language folder, or qps-ploc).
    #[arg(long, global = true)]
    lang: Option<String>,
    /// Folder of the language folders.
    #[arg(long, global = true)]
    locales: Option<PathBuf>,
    /// Who acts: person, ai_approved, connector, migration, app.
    #[arg(long, global = true, default_value = "person")]
    author: String,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Create a person in the store folder.
    Init {
        #[arg(long, default_value = "device-1")]
        device: String,
        #[arg(long, default_value = "")]
        name: String,
    },
    /// List the actions.
    Actions,
    /// Self-description of the actions (JSON): fields, limits, labels.
    Describe { action: Option<String> },
    /// Run an action: `corpus do goal.add title=Trail deadline=2027-06-12`.
    Do {
        action: String,
        /// Fields as name=value (value read as JSON when it is valid JSON, else as text).
        fields: Vec<String>,
        /// All fields as one JSON object.
        #[arg(long)]
        json: Option<String>,
        /// Accept these warnings (keys shown by a first run).
        #[arg(long)]
        confirm: Vec<String>,
        /// Accept the warnings shown (they are still printed).
        #[arg(long)]
        yes: bool,
    },
    /// Show the data (all, one kind, or one record).
    Show {
        kind: Option<String>,
        id: Option<String>,
    },
    /// Show the settings and where each value comes from.
    Settings,
    /// Pending choices (changed on two devices at once).
    Conflicts,
    /// Export everything to a readable JSON file.
    Export { file: PathBuf },
    /// Import an export (into empty data).
    Import { file: PathBuf },
    /// Write today's dated copy in a folder.
    Backup { folder: PathBuf },
    /// Delete everything.
    Wipe {
        #[arg(long)]
        yes: bool,
    },
    /// Erase something for good.
    Erase {
        kind: String,
        id: String,
        #[arg(long)]
        yes: bool,
    },
    /// Pair a new device: create its store folder from this one.
    Invite {
        folder: PathBuf,
        #[arg(long)]
        device: String,
        #[arg(long, default_value = "")]
        name: String,
    },
    /// Write the changes another device lacks to a file.
    SyncOut {
        file: PathBuf,
        /// The device the file is for.
        #[arg(long = "for")]
        for_device: Option<String>,
    },
    /// Read a file written by another device's sync-out.
    SyncIn {
        file: PathBuf,
        /// Accept a "delete everything" made on the other device.
        #[arg(long)]
        yes: bool,
    },
    /// Stop using a backup folder (what it holds stays there).
    ForgetBackup { folder: PathBuf },
    /// Look for a text in every file of the store, raw and decoded.
    Audit { text: String },
    /// Languages available.
    Languages,
}

struct Env {
    i18n: I18n,
    ctx: Ctx,
}

fn app_name() -> String {
    APP.parse::<toml::Table>()
        .ok()
        .and_then(|t| t.get("name").and_then(|v| v.as_str().map(String::from)))
        .unwrap_or_default()
}

fn locales_dir(cli: &Cli) -> PathBuf {
    if let Some(d) = &cli.locales {
        return d.clone();
    }
    if let Ok(d) = std::env::var("CORPUS_LOCALES") {
        return d.into();
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
        && dir.join("locales").is_dir()
    {
        return dir.join("locales");
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../locales")
}

fn lang(cli: &Cli) -> String {
    cli.lang
        .clone()
        .or_else(|| std::env::var("CORPUS_LANG").ok())
        .or_else(|| {
            std::env::var("LANG")
                .ok()
                .and_then(|l| l.split(['.', '_']).next().map(String::from))
                .filter(|l| !l.is_empty() && l != "C")
        })
        .unwrap_or_else(fallback)
}

fn fallback() -> String {
    corpus_core::settings::SettingsCatalog::shipped()
        .resolve(&Default::default())
        .text("i18n.fallback_language")
}

/// The command line is an envelope: it may read the clock to give the core its date.
#[allow(clippy::disallowed_methods)]
fn now(cli: &Cli) -> NaiveDateTime {
    let sys = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default();
    let sys = chrono::DateTime::from_timestamp(sys, 0)
        .map(|d| d.naive_utc())
        .unwrap_or_default();
    let date = cli.today.unwrap_or(sys.date());
    let time = cli.time.unwrap_or(if cli.today.is_some() {
        NaiveTime::default()
    } else {
        sys.time()
    });
    date.and_time(time)
}

fn device_of(store: &Path) -> String {
    std::fs::read(store.join(corpus_core::store::LOCAL))
        .ok()
        .and_then(|b| serde_json::from_slice::<corpus_core::store::Local>(&b).ok())
        .map(|l| l.device)
        .unwrap_or_default()
}

fn say(e: &Env, m: &Msg) {
    println!("{}", e.i18n.render(m));
}

fn print_json(v: &Value) {
    if !v.is_null() {
        println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
    }
}

fn parse_fields(fields: &[String], json: &Option<String>) -> Result<Map<String, Value>, Msg> {
    let mut m = match json {
        Some(j) => serde_json::from_str::<Value>(j)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .ok_or_else(|| Msg::new("cli-bad-json"))?,
        None => Map::new(),
    };
    for f in fields {
        let (k, v) = f
            .split_once('=')
            .ok_or_else(|| Msg::new("cli-bad-field").text("text", f))?;
        let value =
            serde_json::from_str::<Value>(v).unwrap_or_else(|_| Value::String(v.to_string()));
        m.insert(k.to_string(), value);
    }
    Ok(m)
}

fn open(cli: &Cli, e: &Env) -> Result<Store, Msg> {
    let s = Store::open(&cli.store).map_err(|e| e.to_msg())?;
    for n in &s.notices {
        say(e, &Msg::new("cli-notice").msg("detail", n.clone()));
    }
    Ok(s)
}

/// What is still to clean (missing backup folder, damaged copy): said after every command.
fn tell_pending(e: &Env, s: &Store) {
    for m in s.pending_messages() {
        say(e, &Msg::new("cli-warning-plain").msg("detail", m));
    }
}

/// Run one action and print what happened. Returns the result when done.
fn run(
    e: &Env,
    store: &mut Store,
    action: &str,
    args: Map<String, Value>,
    confirm: Vec<String>,
    yes: bool,
) -> Result<Value, u8> {
    let mut req = Request {
        action: action.to_string(),
        args,
        confirm,
    };
    loop {
        match store.execute(&e.ctx, &req) {
            Err(err) => {
                say(e, &Msg::new("cli-error").msg("detail", err.to_msg()));
                return Err(EXIT_FAIL);
            }
            Ok(Response::Refused { msg }) => {
                say(e, &Msg::new("cli-refused").msg("detail", msg));
                return Err(EXIT_FAIL);
            }
            Ok(Response::NeedsConfirmation { warnings }) => {
                for w in &warnings {
                    say(
                        e,
                        &Msg::new("cli-warning")
                            .msg("detail", w.msg.clone())
                            .text("key", &w.key),
                    );
                }
                if !yes {
                    say(e, &Msg::new("cli-confirm-hint"));
                    return Err(EXIT_CONFIRM);
                }
                req.confirm.extend(warnings.into_iter().map(|w| w.key));
            }
            Ok(Response::Done { result, notices }) => {
                for n in &notices {
                    say(e, &Msg::new("cli-notice").msg("detail", n.clone()));
                }
                say(
                    e,
                    &Msg::new("cli-done")
                        .with_ref("action", &format!("action-{}", action.replace('.', "-"))),
                );
                return Ok(result);
            }
        }
    }
}

fn hex(b: &[u8]) -> String {
    corpus_core::hex::encode(b)
}

fn unhex(s: &str) -> Vec<u8> {
    corpus_core::hex::decode(s).unwrap_or_default()
}

fn packet_to_json(p: &Packet) -> Value {
    json!({"person": p.person, "generation": p.generation, "from": p.from, "version": hex(&p.version), "data": hex(&p.data), "active": p.active})
}

fn packet_from_json(v: &Value) -> Option<Packet> {
    Some(Packet {
        person: v["person"].as_str()?.into(),
        generation: v["generation"].as_i64()?,
        from: v["from"].as_str()?.into(),
        version: unhex(v["version"].as_str()?),
        data: unhex(v["data"].as_str()?),
        active: serde_json::from_value(v["active"].clone()).unwrap_or_default(),
    })
}

/// Value of `--name value` or `--name=value` in the raw arguments (read before parsing, for the help texts).
fn raw_arg(name: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    let flag = format!("--{name}");
    args.iter().enumerate().find_map(|(i, a)| {
        if *a == flag {
            args.get(i + 1).cloned()
        } else {
            a.strip_prefix(&format!("{flag}=")).map(String::from)
        }
    })
}

/// The command with its help texts in the chosen language.
fn localized_command(i: &I18n) -> clap::Command {
    let mut cmd = Cli::command().about(i.text("cli-help-about"));
    for a in ["store", "today", "time", "lang", "locales", "author"] {
        let t = i.text(&format!("cli-help-arg-{a}"));
        cmd = cmd.mut_arg(a, |x| x.help(t));
    }
    let names: Vec<String> = cmd
        .get_subcommands()
        .map(|c| c.get_name().to_string())
        .collect();
    for n in names {
        let t = i.text(&format!("cli-help-{n}"));
        cmd = cmd.mut_subcommand(&n, |c| c.about(t));
    }
    cmd
}

fn main() -> ExitCode {
    let pre_lang = raw_arg("lang").or_else(|| std::env::var("CORPUS_LANG").ok());
    let pre_dir = raw_arg("locales").map(PathBuf::from);
    let pre = Cli {
        store: ".".into(),
        today: None,
        time: None,
        lang: pre_lang,
        locales: pre_dir,
        author: String::new(),
        cmd: Cmd::Languages,
    };
    let i18n = match I18n::load(&locales_dir(&pre), &lang(&pre), &fallback(), &app_name()) {
        Ok(i) => i,
        Err(err) => {
            // No language files at all: nothing can be said in words.
            eprintln!("{err}");
            return ExitCode::from(EXIT_FAIL);
        }
    };
    let cli = match localized_command(&i18n)
        .try_get_matches()
        .and_then(|m| Cli::from_arg_matches(&m))
    {
        Ok(c) => c,
        Err(err) => err.exit(),
    };
    let author = Author::parse(&cli.author).unwrap_or(Author::Person);
    let device = match &cli.cmd {
        Cmd::Init { device, .. } => device.clone(),
        _ => device_of(&cli.store),
    };
    let e = Env {
        i18n,
        ctx: Ctx::new(now(&cli), author, &device),
    };
    match command(&cli, &e) {
        Ok(()) => ExitCode::SUCCESS,
        Err(code) => ExitCode::from(code),
    }
}

fn command(cli: &Cli, e: &Env) -> Result<(), u8> {
    let fail = |m: Msg| {
        say(e, &Msg::new("cli-error").msg("detail", m));
        EXIT_FAIL
    };
    match &cli.cmd {
        Cmd::Init { name, .. } => {
            let mut s = Store::create(Some(&cli.store), &e.ctx, name, IdGen::from_os())
                .map_err(|x| fail(x.to_msg()))?;
            say(
                e,
                &Msg::new("cli-created").text("path", &cli.store.display().to_string()),
            );
            run(e, &mut s, "person.welcome", Map::new(), vec![], false)?;
        }
        Cmd::Actions => {
            let s = open(cli, e).map_err(fail)?;
            for a in describe_all(&s).as_array().into_iter().flatten() {
                let (id, label) = (
                    a["id"].as_str().unwrap_or_default(),
                    a["label"].as_str().unwrap_or_default(),
                );
                say(
                    e,
                    &Msg::new("cli-action-line")
                        .text("id", id)
                        .msg("label", Msg::new(label))
                        .msg("help", Msg::new(&format!("{label}.help"))),
                );
            }
        }
        Cmd::Describe { action } => {
            let s = open(cli, e).map_err(fail)?;
            let all = describe_all(&s);
            match action {
                Some(a) => print_json(
                    all.as_array()
                        .into_iter()
                        .flatten()
                        .find(|x| x["id"] == a.as_str())
                        .ok_or_else(|| {
                            fail(Msg::new("refused-action-unknown").text("action", a))
                        })?,
                ),
                None => print_json(&all),
            }
        }
        Cmd::Do {
            action,
            fields,
            json,
            confirm,
            yes,
        } => {
            let mut s = open(cli, e).map_err(fail)?;
            let args = parse_fields(fields, json).map_err(fail)?;
            let r = run(e, &mut s, action, args, confirm.clone(), *yes);
            tell_pending(e, &s);
            print_json(&r?);
        }
        Cmd::Show { kind, id } => {
            let mut s = open(cli, e).map_err(fail)?;
            let mut a = Map::new();
            if let Some(k) = kind {
                a.insert("kind".into(), json!(k));
            }
            if let Some(i) = id {
                a.insert("id".into(), json!(i));
            }
            let r = read(e, &mut s, "data.show", a)?;
            print_json(&r);
        }
        Cmd::Settings => {
            let mut s = open(cli, e).map_err(fail)?;
            let r = read(e, &mut s, "settings.list", Map::new())?;
            for st in r["settings"].as_array().into_iter().flatten() {
                let unit = format!(
                    "unit-{}",
                    st["unit"].as_str().unwrap_or_default().replace('_', "-")
                );
                let line = Msg::new("cli-setting-line");
                let line = match (st["value"].as_f64(), st["value"].as_bool()) {
                    (Some(x), _) => line.num("value", x),
                    (_, Some(b)) => {
                        line.with_ref("value", if b { "cli-value-yes" } else { "cli-value-no" })
                    }
                    _ => line.text(
                        "value",
                        st["value"]
                            .as_str()
                            .map(String::from)
                            .unwrap_or_else(|| st["value"].to_string())
                            .as_str(),
                    ),
                };
                say(
                    e,
                    &line
                        .text("id", st["key"].as_str().unwrap_or_default())
                        .msg("label", Msg::new(st["label"].as_str().unwrap_or_default()))
                        .msg("unit", Msg::new(&unit))
                        .msg(
                            "layer",
                            Msg::new(&format!(
                                "cli-layer-{}",
                                st["layer"].as_str().unwrap_or_default()
                            )),
                        ),
                );
            }
            say(
                e,
                &Msg::new("cli-settings-version")
                    .text("value", r["version"].as_str().unwrap_or_default()),
            );
        }
        Cmd::Conflicts => {
            let mut s = open(cli, e).map_err(fail)?;
            let r = read(e, &mut s, "conflict.list", Map::new())?;
            say(
                e,
                &Msg::new("cli-conflicts").num(
                    "count",
                    r.as_array().map(Vec::len).unwrap_or_default() as f64,
                ),
            );
            print_json(&r);
        }
        Cmd::Export { file } => {
            let mut s = open(cli, e).map_err(fail)?;
            let mut a = Map::new();
            a.insert("path".into(), json!(file.display().to_string()));
            read(e, &mut s, "data.export", a)?;
        }
        Cmd::Import { file } => {
            let mut s = open(cli, e).map_err(fail)?;
            let text =
                std::fs::read(file).map_err(|x| fail(corpus_core::CoreError::Io(x).to_msg()))?;
            let v: Value = serde_json::from_slice(&text)
                .map_err(|_| fail(Msg::new("refused-import-not-an-export")))?;
            let mut a = Map::new();
            a.insert("export".into(), v);
            run(e, &mut s, "data.import", a, vec![], false)?;
        }
        Cmd::Backup { folder } => {
            let mut s = open(cli, e).map_err(fail)?;
            let mut a = Map::new();
            a.insert("folder".into(), json!(folder.display().to_string()));
            let r = read(e, &mut s, "backup.run", a)?;
            print_json(&r);
        }
        Cmd::Wipe { yes } => {
            let mut s = open(cli, e).map_err(fail)?;
            run(e, &mut s, "data.wipe_all", Map::new(), vec![], *yes)?;
            tell_pending(e, &s);
        }
        Cmd::Erase { kind, id, yes } => {
            let mut s = open(cli, e).map_err(fail)?;
            let mut a = Map::new();
            a.insert("kind".into(), json!(kind));
            a.insert("id".into(), json!(id));
            run(e, &mut s, "item.erase", a, vec![], *yes)?;
            tell_pending(e, &s);
        }
        Cmd::ForgetBackup { folder } => {
            let mut s = open(cli, e).map_err(fail)?;
            let mut a = Map::new();
            a.insert("folder".into(), json!(folder.display().to_string()));
            run(e, &mut s, "backup.forget", a, vec![], true)?;
        }
        Cmd::Invite {
            folder,
            device,
            name,
        } => {
            let mut s = open(cli, e).map_err(fail)?;
            let copy = sync::invite(&mut s, &e.ctx, device, name).map_err(|x| fail(x.to_msg()))?;
            let ctx = Ctx::new(e.ctx.now, e.ctx.author, device);
            Store::join(Some(folder), &copy, &ctx, name, IdGen::from_os())
                .map_err(|x| fail(x.to_msg()))?;
            say(
                e,
                &Msg::new("cli-created").text("path", &folder.display().to_string()),
            );
        }
        Cmd::SyncOut { file, for_device } => {
            let s = open(cli, e).map_err(fail)?;
            let known = for_device
                .as_ref()
                .and_then(|d| s.local.peers.get(d))
                .map(|h| unhex(h));
            let p = sync::packet_for(&s, known.as_deref()).map_err(|x| fail(x.to_msg()))?;
            let bytes = serde_json::to_vec(&packet_to_json(&p)).unwrap_or_default();
            corpus_core::store::safe_write(file, &bytes, |_| true).map_err(|x| fail(x.to_msg()))?;
            say(
                e,
                &Msg::new("cli-sync-written").text("path", &file.display().to_string()),
            );
            if sync::holds_erased_text(&s) {
                say(
                    e,
                    &Msg::new("cli-warning-plain").msg("detail", Msg::new("warn-sync-file-erased")),
                );
            }
        }
        Cmd::SyncIn { file, yes } => {
            let mut s = open(cli, e).map_err(fail)?;
            let text =
                std::fs::read(file).map_err(|x| fail(corpus_core::CoreError::Io(x).to_msg()))?;
            let p = serde_json::from_slice::<Value>(&text)
                .ok()
                .as_ref()
                .and_then(packet_from_json)
                .ok_or_else(|| fail(Msg::new("cli-bad-sync-file")))?;
            let mut out = sync::receive(&mut s, &e.ctx, &p).map_err(|x| fail(x.to_msg()))?;
            if out == Outcome::ConfirmWipe {
                say(
                    e,
                    &Msg::new("cli-warning")
                        .msg("detail", Msg::new("warn-wipe-received"))
                        .text("key", "wipe-received"),
                );
                if !*yes {
                    say(e, &Msg::new("cli-confirm-hint"));
                    return Err(EXIT_CONFIRM);
                }
                out = sync::accept_wipe(&mut s, &e.ctx, &p).map_err(|x| fail(x.to_msg()))?;
            }
            s.local.peers.insert(p.from.clone(), hex(&p.version));
            s.save_local().map_err(|x| fail(x.to_msg()))?;
            let id = match out {
                Outcome::Ok => "cli-sync-ok",
                Outcome::Resend => "cli-sync-resend",
                Outcome::SenderObsolete => "cli-sync-sender-obsolete",
                Outcome::ConfirmWipe | Outcome::Wiped => "cli-sync-wiped",
                Outcome::SenderMustRejoin => "cli-sync-sender-must-rejoin",
                Outcome::Removed => "cli-sync-removed",
            };
            say(e, &Msg::new(id));
            tell_pending(e, &s);
        }
        Cmd::Audit { text } => {
            let mut found = 0;
            for p in files(&cli.store) {
                let b = std::fs::read(&p).unwrap_or_default();
                if corpus_core::audit::contains_text(&b, text) {
                    found += 1;
                    say(
                        e,
                        &Msg::new("cli-audit-found").text("path", &p.display().to_string()),
                    );
                }
            }
            say(e, &Msg::new("cli-audit-count").num("count", found as f64));
        }
        Cmd::Languages => {
            for l in corpus_i18n::available(&locales_dir(cli)) {
                println!("{l}");
            }
        }
    }
    Ok(())
}

/// A read (or whole-file) action: no "done" line, just the result.
fn read(e: &Env, s: &mut Store, action: &str, args: Map<String, Value>) -> Result<Value, u8> {
    match s.execute(
        &e.ctx,
        &Request {
            action: action.into(),
            args,
            confirm: vec![],
        },
    ) {
        Ok(Response::Done { result, .. }) => Ok(result),
        Ok(Response::Refused { msg }) => {
            say(e, &Msg::new("cli-refused").msg("detail", msg));
            Err(EXIT_FAIL)
        }
        Ok(Response::NeedsConfirmation { .. }) => Err(EXIT_CONFIRM),
        Err(err) => {
            say(e, &Msg::new("cli-error").msg("detail", err.to_msg()));
            Err(EXIT_FAIL)
        }
    }
}

fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(files(&p))
        } else {
            out.push(p)
        }
    }
    out.sort();
    out
}

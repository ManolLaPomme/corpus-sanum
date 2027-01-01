//! `corpus-migrate run <dump.sql> <out-folder>`: one person file per person of the
//! previous application's database, with counts on both sides and the list of
//! what is not taken. `corpus-migrate fake <file>`: write a fictitious database to try it.

use chrono::NaiveDate;
use corpus_core::msg::Msg;
use corpus_i18n::I18n;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const APP: &str = include_str!("../../../app.toml");
/// People in a fictitious database when not given.
const FAKE_PEOPLE: usize = 2; // fixed: default of a test command, not a setting of the app

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let locales = arg(&args, "--locales")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../locales"));
    let fallback = corpus_core::settings::SettingsCatalog::shipped()
        .resolve(&Default::default())
        .text("i18n.fallback_language");
    let lang = arg(&args, "--lang").unwrap_or_else(|| fallback.clone());
    let app = APP
        .parse::<toml::Table>()
        .ok()
        .and_then(|t| t.get("name").and_then(|v| v.as_str().map(String::from)))
        .unwrap_or_default();
    let i = match I18n::load(&locales, &lang, &fallback, &app) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };
    let say = |m: Msg| println!("{}", i.render(&m));
    let mut words = args.iter().skip(1);
    match (words.next().map(String::as_str), words.next(), words.next()) {
        (Some("fake"), Some(file), _) => {
            let people = arg(&args, "--people")
                .and_then(|v| v.parse().ok())
                .unwrap_or(FAKE_PEOPLE);
            let seed = arg(&args, "--seed")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1);
            let (sql, _) = corpus_migrate::fake::generate(people, seed);
            if let Err(e) = std::fs::write(file, sql) {
                say(Msg::new("migrate-error").text("detail", &e.to_string()));
                return ExitCode::from(1);
            }
            say(Msg::new("migrate-fake-written")
                .text("path", file)
                .num("count", people as f64));
        }
        (Some("run"), Some(dump), Some(out)) => {
            let today = arg(&args, "--today")
                .and_then(|d| NaiveDate::parse_from_str(&d, "%Y-%m-%d").ok())
                .unwrap_or_default();
            let device = arg(&args, "--device").unwrap_or_else(|| "migration".into());
            let text = match std::fs::read_to_string(dump) {
                Ok(t) => t,
                Err(e) => {
                    say(Msg::new("migrate-error").text("detail", &e.to_string()));
                    return ExitCode::from(1);
                }
            };
            let zone = match arg(&args, "--timezone") {
                None => Ok(corpus_migrate::tz::Zone::default()),
                Some(z) => {
                    let dir = arg(&args, "--zoneinfo")
                        .unwrap_or_else(|| corpus_migrate::tz::ZONEINFO.into());
                    corpus_migrate::tz::Zone::load(&z, Path::new(&dir))
                }
            };
            let opts = zone.map(|zone| corpus_migrate::migrate::Options {
                now: today.and_hms_opt(0, 0, 0).unwrap_or_default(),
                device,
                seed: None,
                zone,
            });
            let report = opts.and_then(|opts| {
                corpus_migrate::dump::parse(&text)
                    .and_then(|t| corpus_migrate::migrate::migrate(&t, Path::new(out), &opts))
            });
            let report = match report {
                Ok(r) => r,
                Err(e) => {
                    say(Msg::new("migrate-error").text("detail", &e));
                    return ExitCode::from(1);
                }
            };
            for p in &report.people {
                say(Msg::new("migrate-person")
                    .text("id", &p.legacy_id)
                    .text("path", &p.folder)
                    .num("count", p.watch_files as f64));
                for (k, n) in &p.written {
                    say(Msg::new("migrate-written")
                        .with_ref("kind", &format!("enum-kind-{k}"))
                        .num("count", *n as f64));
                }
            }
            for (t, r) in &report.tables {
                let m = Msg::new("migrate-table")
                    .text("table", t)
                    .num("read", r.read as f64)
                    .num("written", r.taken as f64);
                let m = if r.not_taken_reason.is_empty() {
                    m.with_ref("reason", "migrate-why-none")
                } else {
                    m.with_ref("reason", &r.not_taken_reason)
                };
                say(m);
            }
            for (field, reasons) in &report.extra {
                for kept in reasons.values() {
                    say(Msg::new("migrate-extra")
                        .text("field", field)
                        .num("count", kept.count as f64)
                        .msg("reason", kept.reason.clone()));
                }
            }
            for (field, why) in &report.not_taken {
                say(Msg::new("migrate-not-taken")
                    .text("field", field)
                    .with_ref("reason", why));
            }
            for a in &report.set_aside {
                say(Msg::new("migrate-set-aside")
                    .text("table", &a.table)
                    .text("id", &a.id)
                    .msg("reason", a.reason.clone()));
            }
            for p in report
                .people
                .iter()
                .filter(|p| !p.zones_not_recognised.is_empty())
            {
                say(Msg::new("migrate-zones-not-recognised")
                    .text("id", &p.legacy_id)
                    .text("row", &p.zones_not_recognised.join(", ")));
            }
            for (t, ids) in &report.knowledge_missing {
                say(Msg::new("migrate-knowledge-missing")
                    .text("table", t)
                    .text("id", &ids.join(", ")));
            }
            let json = serde_json::to_vec_pretty(&report).unwrap_or_default();
            let path = Path::new(out).join("migration-report.json");
            if std::fs::write(&path, json).is_ok() {
                say(Msg::new("migrate-report-written").text("path", &path.display().to_string()));
            }
        }
        _ => say(Msg::new("migrate-usage")),
    }
    ExitCode::SUCCESS
}

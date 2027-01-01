//! The command line can make the app do everything, through the action catalogue.

use std::path::Path;
use std::process::Command;

fn corpus(store: &Path, lang: &str, args: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_corpus"))
        .args([
            "--store",
            store.to_str().unwrap(),
            "--today",
            "2027-01-04",
            "--lang",
            lang,
        ])
        .args(args)
        .output()
        .unwrap();
    let text =
        String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    (out.status.code().unwrap_or(-1), text)
}

fn ok(store: &Path, args: &[&str]) -> String {
    let (code, out) = corpus(store, "en", args);
    assert_eq!(code, 0, "{args:?}: {out}");
    out
}

fn json_tail(out: &str) -> serde_json::Value {
    let start = out
        .find(['{', '['])
        .unwrap_or_else(|| panic!("no JSON in {out}"));
    serde_json::from_str(&out[start..]).unwrap()
}

#[test]
fn everything_through_the_command_line() {
    let t = tempfile::tempdir().unwrap();
    let (a, b, backups) = (
        t.path().join("a"),
        t.path().join("b"),
        t.path().join("backups"),
    );
    ok(&a, &["init", "--device", "phone-a"]);
    let g = json_tail(&ok(
        &a,
        &[
            "do",
            "goal.add",
            "title=Trail des crêtes",
            "deadline=2027-06-12",
            "distance_km=32.5",
            "activity=trail",
        ],
    ));
    ok(
        &a,
        &[
            "do",
            "goal.change",
            &format!("id={}", g["id"].as_str().unwrap()),
            "deadline=2027-06-19",
        ],
    );
    ok(
        &a,
        &[
            "do",
            "availability.set",
            r#"slots=[{"day":2,"start":"18:00","end":"19:30","taste":"like"}]"#,
            "max_sessions=4",
        ],
    );
    ok(
        &a,
        &[
            "do",
            "done.record",
            "day=2027-01-03",
            "minutes=42",
            "activity=running",
            "remark=vent-secret",
        ],
    );
    // The impossible is refused (exit 1); a warning asks first (exit 2), then runs with --yes.
    assert_eq!(
        corpus(
            &a,
            "en",
            &["do", "done.record", "day=2027-02-01", "minutes=30"]
        )
        .0,
        1
    );
    assert_eq!(
        corpus(
            &a,
            "en",
            &["do", "setting.set", "key=backup.daily_copies", "value=60"]
        )
        .0,
        2
    );
    ok(
        &a,
        &[
            "do",
            "setting.set",
            "key=backup.daily_copies",
            "value=60",
            "--yes",
        ],
    );
    let describe = json_tail(&ok(&a, &["describe", "done.record"]));
    assert_eq!(
        describe["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == "minutes")
            .unwrap()["max"],
        1440.0
    );
    assert!(ok(&a, &["settings"]).contains("backup.daily_copies"));
    // Export, then import on another store: same data (under that store's person id).
    let file = t.path().join("export.json");
    ok(&a, &["export", file.to_str().unwrap()]);
    let c = t.path().join("c");
    ok(&c, &["init", "--device", "laptop"]);
    ok(&c, &["import", file.to_str().unwrap()]);
    let without_person = |mut v: serde_json::Value| {
        for kind in v.as_object_mut().unwrap().values_mut() {
            for r in kind.as_object_mut().unwrap().values_mut() {
                r.as_object_mut().unwrap().remove("person");
            }
        }
        v
    };
    let (sa, sc) = (json_tail(&ok(&a, &["show"])), json_tail(&ok(&c, &["show"])));
    assert_eq!(without_person(sa), without_person(sc));
    ok(&a, &["backup", backups.to_str().unwrap()]);
    // Pair a second device and exchange files both ways.
    ok(&a, &["invite", b.to_str().unwrap(), "--device", "phone-b"]);
    ok(&b, &["do", "note.add", "text=written on b"]);
    let (ab, ba) = (t.path().join("a-to-b.json"), t.path().join("b-to-a.json"));
    ok(&b, &["sync-out", ba.to_str().unwrap(), "--for", "phone-a"]);
    ok(&a, &["sync-in", ba.to_str().unwrap()]);
    ok(&a, &["sync-out", ab.to_str().unwrap(), "--for", "phone-b"]);
    ok(&b, &["sync-in", ab.to_str().unwrap()]);
    assert_eq!(json_tail(&ok(&a, &["show"])), json_tail(&ok(&b, &["show"])));
    // Erase the noted session for good: the audit finds its text nowhere (a alone, b removed first).
    let done = json_tail(&ok(&a, &["show", "done"]));
    let id = done["done"]
        .as_object()
        .unwrap()
        .keys()
        .next()
        .unwrap()
        .clone();
    // While phone-b has not confirmed an erasure, an exchange file says it may hold the text.
    let n = json_tail(&ok(&a, &["do", "note.add", "text=short-lived"]));
    ok(&a, &["erase", "facts", n["id"].as_str().unwrap(), "--yes"]);
    let warned = ok(&a, &["sync-out", ab.to_str().unwrap()]);
    assert!(warned.contains("erased"), "{warned}");
    ok(&a, &["do", "device.remove", "device=phone-b"]);
    assert_eq!(corpus(&a, "en", &["erase", "done", &id]).0, 2);
    ok(&a, &["erase", "done", &id, "--yes"]);
    assert!(ok(&a, &["audit", "vent-secret"]).contains("not found"));
    assert!(ok(&a, &["audit", "Trail des crêtes"]).contains("Text found"));
    ok(&a, &["wipe", "--yes"]);
    assert!(ok(&a, &["audit", "Trail des crêtes"]).contains("not found"));
    let (_, langs) = corpus(&a, "en", &["languages"]);
    assert!(langs.contains("fr") && langs.contains("en"));
}

#[test]
fn fake_language_leaves_no_plain_text_on_the_command_line() {
    let t = tempfile::tempdir().unwrap();
    let a = t.path().join("a");
    let all: String = ('a'..='z').chain('A'..='Z').collect();
    let kept: Vec<char> = all
        .chars()
        .zip(fluent_pseudo::transform(&all, false, false).chars())
        .filter(|(x, y)| x == y)
        .map(|x| x.0)
        .collect();
    let runs: Vec<Vec<&str>> = vec![
        vec!["init", "--device", "d1"],
        vec!["actions"],
        vec!["settings"],
        vec!["conflicts"],
        vec!["do", "goal.add", "title=#1", "deadline=2026-01-01"],
        vec!["do", "goal.add", "title=#1", "deadline=2026-01-01", "--yes"],
        vec!["do", "done.record", "day=2030-01-01"],
        vec!["do", "#9"],
        vec!["do", "health.add", "zone=knee"],
        vec!["do", "checkin.record", "date=2027-01-04", "general_pain=7"],
        vec!["wipe"],
        vec!["audit", "#1"],
    ];
    for r in runs {
        let (_, out) = corpus(&a, corpus_i18n::PSEUDO, &r);
        // File paths are data, not words.
        let out = out.replace(t.path().to_str().unwrap(), "");
        // The value of the fallback-language setting is a language code (data).
        let out = out.replace(": en ", ": ");
        for line in out.lines() {
            // Identifiers (ids, fingerprints) are data: hexadecimal words of 8 characters or more.
            // Warning keys (typed after --confirm) are identifiers too: lowercase words joined by dashes.
            let is_id = |w: &str| {
                let w = w.trim_end_matches([')', '.', ',']);
                w.contains('/')
                    || (w.len() >= 8 && w.chars().all(|c| c.is_ascii_hexdigit() || c == '-'))
                    || (w.contains('-')
                        && w.chars()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))
            };
            let cleaned: Vec<&str> = line.split_whitespace().filter(|w| !is_id(w)).collect();
            let cleaned = cleaned.join(" ");
            let l = cleaned.trim_start();
            // JSON results are data (identifiers), not words.
            if l.starts_with(['{', '}', '[', ']', '"']) || l.is_empty() {
                continue;
            }
            let plain: String = l
                .replace("Corpus sanum", "")
                .chars()
                .filter(|c| c.is_ascii_alphabetic() && !kept.contains(c))
                .collect();
            let ids_only = l.split_whitespace().next().is_some_and(|w| {
                w.contains('.')
                    && w.chars().all(|c| {
                        c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '_'
                    })
            });
            // `actions` and `settings` start each line with the identifier (data); check the rest.
            let rest: String = if ids_only {
                l.split_once(' ')
                    .map(|x| x.1)
                    .unwrap_or("")
                    .chars()
                    .filter(|c| c.is_ascii_alphabetic() && !kept.contains(c))
                    .collect()
            } else {
                plain
            };
            assert!(rest.is_empty(), "{r:?}: plain text left: {line}");
        }
    }
}

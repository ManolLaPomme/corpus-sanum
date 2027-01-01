//! Criteria: a language added by a folder works without code change; a fake
//! language shows no forgotten text; French and English have the same messages.

use corpus_core::msg::Msg;
use corpus_i18n::{I18n, PSEUDO, folder_entries, required::required_ids};
use std::path::{Path, PathBuf};

fn locales() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../locales")
}

fn load(lang: &str) -> I18n {
    I18n::load(&locales(), lang, "en", "Corpus sanum").unwrap()
}

/// Message ids written as string literals in the code (refusals, warnings, notices, errors, screens).
fn literal_ids() -> Vec<String> {
    let mut out = vec![];
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    fn walk(p: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(p).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                if !p.ends_with("tests") {
                    walk(&p, out);
                }
            } else if p.extension().is_some_and(|x| x == "rs") {
                let text = std::fs::read_to_string(&p).unwrap();
                for prefix in ["refused-", "warn-", "notice-", "error-", "cli-", "migrate-"] {
                    for (i, _) in text.match_indices(&format!("\"{prefix}")) {
                        let rest = &text[i + 1..];
                        let end = rest.find('"').unwrap();
                        let id = &rest[..end];
                        if id.chars().all(|c| {
                            c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.'
                        }) && !id.ends_with('-')
                        {
                            out.push(id.to_string());
                        }
                    }
                }
            }
        }
    }
    walk(&root, &mut out);
    out.sort();
    out.dedup();
    out
}

fn all_ids() -> Vec<String> {
    let mut v = required_ids();
    v.extend(literal_ids());
    v.sort();
    v.dedup();
    v
}

#[test]
fn french_and_english_have_the_same_messages_and_values() {
    let fr = folder_entries(&locales(), "fr").unwrap();
    let en = folder_entries(&locales(), "en").unwrap();
    let only_fr: Vec<_> = fr.iter().filter(|e| !en.contains(e)).collect();
    let only_en: Vec<_> = en.iter().filter(|e| !fr.contains(e)).collect();
    assert!(
        only_fr.is_empty() && only_en.is_empty(),
        "differences:\nfr only {only_fr:?}\nen only {only_en:?}"
    );
}

#[test]
fn every_message_the_code_uses_exists_in_both_languages() {
    let ids = all_ids();
    assert!(
        ids.len() > 800,
        "only {} ids found: the scan is broken",
        ids.len()
    );
    for lang in ["fr", "en"] {
        let i = load(lang);
        let missing: Vec<&String> = ids.iter().filter(|id| !i.has_own(id)).collect();
        assert!(missing.is_empty(), "{lang}: missing {missing:?}");
    }
}

fn sample(id: &str) -> Msg {
    // Values of every kind a message may receive.
    let mut m = Msg::new(id);
    for k in [
        "min", "max", "got", "current", "n", "count", "read", "written",
    ] {
        m = m.num(k, 12.5);
    }
    for k in [
        "field", "setting", "unit", "activity", "action", "kind", "label", "help", "layer",
        "detail", "reason",
    ] {
        m = m.msg(k, Msg::new("field-day"));
    }
    for k in [
        "value", "id", "key", "name", "text", "path", "row", "table", "folder",
    ] {
        m = m.text(k, "#42");
    }
    for k in ["day", "deadline", "date"] {
        m = m.date(k, chrono::NaiveDate::from_ymd_opt(2027, 1, 4).unwrap());
    }
    m
}

#[test]
fn fake_language_reveals_no_forgotten_text() {
    let i = load(PSEUDO);
    // Letters the fake language keeps as they are (it doubles some vowels).
    let all: String = ('a'..='z').chain('A'..='Z').collect();
    let kept: Vec<char> = all
        .chars()
        .zip(fluent_pseudo::transform(&all, false, false).chars())
        .filter(|(a, b)| a == b)
        .map(|x| x.0)
        .collect();
    assert!(
        kept.len() < 12,
        "the fake language keeps too many letters: {kept:?}"
    );
    let mut plain = vec![];
    for id in all_ids() {
        let out = i.render(&sample(&id));
        // The fake language replaces every ASCII letter; any left comes from outside the language files.
        let left: String = out
            .replace("Corpus sanum", "")
            .chars()
            .filter(|c| c.is_ascii_alphabetic() && !kept.contains(c))
            .collect();
        if !left.is_empty() || out == format!("[{id}]") {
            plain.push(format!("{id}: {out} <{left}>"));
        }
    }
    assert!(plain.is_empty(), "plain text:\n{}", plain.join("\n"));
}

#[test]
fn numbers_dates_and_plurals_follow_the_language() {
    let (fr, en) = (load("fr"), load("en"));
    let m = Msg::new("refused-content-too-long").num("max", 1.5);
    assert!(fr.render(&m).contains("1,5"), "{}", fr.render(&m));
    assert!(en.render(&m).contains("1.5"), "{}", en.render(&m));
    let d = chrono::NaiveDate::from_ymd_opt(2027, 1, 4).unwrap();
    assert_eq!(fr.date(d), "4 janv. 2027");
    assert_eq!(en.date(d), "Jan 4, 2027");
    assert_eq!(fr.direction(), corpus_i18n::Direction::LeftToRight);
}

#[test]
fn a_language_added_as_a_folder_works_without_code_change() {
    let tmp = tempfile::tempdir().unwrap();
    for lang in ["fr", "en"] {
        let dst = tmp.path().join(lang);
        std::fs::create_dir_all(&dst).unwrap();
        for e in std::fs::read_dir(locales().join(lang)).unwrap().flatten() {
            std::fs::copy(e.path(), dst.join(e.file_name())).unwrap();
        }
    }
    // A new language: a folder with one file, only partly translated.
    std::fs::create_dir_all(tmp.path().join("de")).unwrap();
    std::fs::write(tmp.path().join("de/core.ftl"), "action-goal-add = Ziel hinzufügen\n    .help = Fügt ein datiertes Ziel hinzu.\nrefused-content-too-long = Zu viele Elemente (höchstens { $max }).\n").unwrap();
    // And a right-to-left one.
    std::fs::create_dir_all(tmp.path().join("ar")).unwrap();
    std::fs::write(
        tmp.path().join("ar/core.ftl"),
        "action-goal-add = إضافة هدف\n",
    )
    .unwrap();
    assert_eq!(
        corpus_i18n::available(tmp.path()),
        vec!["ar", "de", "en", "fr"]
    );
    let de = I18n::load(tmp.path(), "de-CH", "en", "Corpus sanum").unwrap();
    assert_eq!(de.text("action-goal-add"), "Ziel hinzufügen");
    assert_eq!(
        de.text("action-goal-add.help"),
        "Fügt ein datiertes Ziel hinzu."
    );
    // Numbers and dates in German come from Unicode data, not from us
    // (Swiss German writes 2.5, German writes 2,5).
    assert!(
        de.render(&Msg::new("refused-content-too-long").num("max", 2.5))
            .contains("2.5")
    );
    let de_de = I18n::load(tmp.path(), "de", "en", "Corpus sanum").unwrap();
    let out = de_de.render(&Msg::new("refused-content-too-long").num("max", 2.5));
    assert!(out.contains("2,5"), "{out}");
    assert!(
        de.date(chrono::NaiveDate::from_ymd_opt(2027, 1, 4).unwrap())
            .contains("2027")
    );
    // Missing words fall back to English.
    assert_eq!(de.text("action-data-export"), "Export everything");
    let ar = I18n::load(tmp.path(), "ar", "en", "Corpus sanum").unwrap();
    assert_eq!(ar.direction(), corpus_i18n::Direction::RightToLeft);
}

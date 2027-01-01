//! Criterion: 50 brutal stops (SIGKILL) while writing leave 50 readable files,
//! and no change that was confirmed (the action answered "done") is lost.
//! Also while deleting everything: the file opens, in the last confirmed
//! generation or a later one, and no trace of an older generation is left
//! once the cleanups noted before the kill are done.

use corpus_core::Kind;
use rand::{RngExt, SeedableRng};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

struct Killed {
    /// Lines printed by the writer: one per confirmed change.
    lines: Vec<String>,
    mid_write: bool,
}

fn write_then_kill(dir: &Path, mode: &str, wait_ms: u64) -> Killed {
    let exe = env!("CARGO_BIN_EXE_crash-writer");
    let mut child = Command::new(exe)
        .arg(dir)
        .arg("2027-01-04")
        .arg(mode)
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    out.read_line(&mut line).unwrap();
    assert_eq!(line.trim(), "ready");
    // Let it write for a random time, then kill it without warning.
    std::thread::sleep(Duration::from_millis(wait_ms));
    child.kill().unwrap();
    child.wait().unwrap();
    let lines: Vec<String> = out.lines().map_while(Result::ok).collect();
    let mid_write = dir.join("person.loro.tmp").exists() || !dir.join("person.loro").exists();
    Killed { lines, mid_write }
}

fn notes(s: &corpus_core::Store) -> Vec<String> {
    let mut v = vec![];
    s.doc.each(Kind::Fact, |_, f| {
        v.push(f["text"].as_str().unwrap_or_default().to_string())
    });
    v
}

#[test]
fn fifty_kills_leave_fifty_readable_files_and_lose_no_confirmed_change() {
    let mut rng = rand_chacha::ChaCha8Rng::seed_from_u64(50);
    let root = tempfile::tempdir().unwrap();
    let (mut readable, mut mid_write, mut confirmed) = (0, 0, 0usize);
    for k in 0..50 {
        let dir = root.path().join(format!("p{k}"));
        let killed = write_then_kill(&dir, "notes", rng.random_range(5..400));
        mid_write += killed.mid_write as usize;
        let s =
            corpus_core::Store::open(&dir).unwrap_or_else(|e| panic!("file {k} unreadable: {e}"));
        assert!(!s.doc.person().is_empty());
        readable += 1;
        // Every confirmed note is there.
        let texts = notes(&s);
        for l in &killed.lines {
            let n = l.split(' ').nth(2).unwrap();
            let marker = format!("-n{n}-end");
            assert!(
                texts.iter().any(|t| t.contains(&marker)),
                "kill {k}: confirmed note {n} lost"
            );
            confirmed += 1;
        }
    }
    println!(
        "50 kills: {readable} readable files, {mid_write} killed in the middle of a write, {confirmed} confirmed changes checked"
    );
    assert_eq!(readable, 50);
    assert!(
        mid_write > 0,
        "no kill landed during a write: the test proves nothing"
    );
}

#[test]
fn fifty_kills_while_deleting_everything() {
    let mut rng = rand_chacha::ChaCha8Rng::seed_from_u64(51);
    let root = tempfile::tempdir().unwrap();
    let mut wipes = 0;
    for k in 0..50 {
        let dir = root.path().join(format!("w{k}"));
        let backups = root.path().join(format!("w{k}-backups"));
        let killed = write_then_kill(&dir, "wipe", rng.random_range(50..1500));
        let s = corpus_core::Store::open(&dir)
            .unwrap_or_else(|e| panic!("kill {k}: file unreadable after a kill: {e}"));
        let generation = s.doc.generation();
        // The last confirmed deletion holds, and the notes confirmed after it are there.
        let mut last_gen = 1;
        let mut since: Vec<String> = vec![];
        for l in &killed.lines {
            let w: Vec<&str> = l.split(' ').collect();
            match w[0] {
                "wiped" => {
                    last_gen = w[1].parse().unwrap();
                    since.clear();
                    wipes += 1;
                }
                _ => since.push(format!("-n{}-end", w[2])),
            }
        }
        assert!(
            generation >= last_gen,
            "kill {k}: generation {generation}, confirmed {last_gen}"
        );
        if generation == last_gen {
            let texts = notes(&s);
            for m in &since {
                assert!(texts.iter().any(|t| t.contains(m)), "kill {k}: {m} lost");
            }
        }
        // Nothing of an older generation anywhere (the cleanups were resumed on opening).
        let mut files = corpus_core::audit::files_under(&dir);
        files.extend(corpus_core::audit::files_under(&backups));
        for old in 1..generation {
            let marker = format!("g{old}-n");
            for f in &files {
                let bytes = std::fs::read(f).unwrap_or_default();
                assert!(
                    !corpus_core::audit::contains_text(&bytes, &marker),
                    "kill {k}: generation {old} still in {}",
                    f.display()
                );
            }
        }
    }
    println!("50 kills while deleting everything: {wipes} confirmed deletions checked");
    assert!(wipes > 0);
}

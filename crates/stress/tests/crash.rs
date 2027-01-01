//! Criterion: 50 brutal stops (SIGKILL) while writing leave 50 readable files.

use rand::{RngExt, SeedableRng};
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::Duration;

#[test]
fn fifty_kills_leave_fifty_readable_files() {
    let exe = env!("CARGO_BIN_EXE_crash-writer");
    let mut rng = rand_chacha::ChaCha8Rng::seed_from_u64(50);
    let root = tempfile::tempdir().unwrap();
    let (mut readable, mut mid_write, mut writes) = (0, 0, 0u64);
    for k in 0..50 {
        let dir = root.path().join(format!("p{k}"));
        let mut child = Command::new(exe)
            .arg(&dir)
            .arg("2027-01-04")
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "ready");
        // Let it write for a random time, then kill it without warning.
        std::thread::sleep(Duration::from_millis(rng.random_range(5..400)));
        child.kill().unwrap();
        child.wait().unwrap();
        let rest: Vec<String> = out.lines().map_while(Result::ok).collect();
        writes += rest.last().and_then(|l| l.parse::<u64>().ok()).unwrap_or(0);
        if dir.join("person.loro.tmp").exists() || !dir.join("person.loro").exists() {
            mid_write += 1;
        }
        let s =
            corpus_core::Store::open(&dir).unwrap_or_else(|e| panic!("file {k} unreadable: {e}"));
        assert!(!s.doc.person().is_empty());
        readable += 1;
    }
    println!(
        "50 kills: {readable} readable files, {mid_write} killed in the middle of a write, {writes} writes in total"
    );
    assert_eq!(readable, 50);
    assert!(
        mid_write > 0,
        "no kill landed during a write: the test proves nothing"
    );
}

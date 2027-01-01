//! Writes into a person's file without stopping, until it is killed.
//! Usage: crash-writer <folder> <day YYYY-MM-DD> [notes|wipe]
//! Prints "ready" once the file exists, then one line per change confirmed
//! (the action answered "done"): `note <generation> <n>`, or `wiped <generation>`.
//! In `wipe` mode it also makes a backup copy and deletes everything now and then.

use chrono::NaiveDate;
use corpus_core::actions::Request;
use corpus_core::ids::IdGen;
use corpus_core::{Author, Ctx, Store};
use serde_json::json;
use std::io::Write;
use std::path::{Path, PathBuf};

/// In `wipe` mode: notes written between two deletions.
const NOTES_PER_GENERATION: u64 = 2; // fixed: test program, not the app

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (dir, day) = (
        Path::new(&args[1]),
        NaiveDate::parse_from_str(&args[2], "%Y-%m-%d").expect("day"),
    );
    let wipe = args.get(3).is_some_and(|m| m == "wipe");
    let c = Ctx::new(
        day.and_hms_opt(8, 0, 0).expect("time"),
        Author::Person,
        "writer",
    );
    let mut s = if dir.join(corpus_core::store::FILE).exists() {
        Store::open(dir).expect("open")
    } else {
        Store::create(Some(dir), &c, "writer", IdGen::from_os()).expect("create")
    };
    let backups = PathBuf::from(format!("{}-backups", dir.display()));
    println!("ready");
    let mut i: u64 = 0;
    let say = |line: String| {
        println!("{line}");
        let _ = std::io::stdout().flush();
    };
    loop {
        i += 1;
        let g = s.doc.generation();
        let text = format!("g{g}-n{i}-end {}", "x".repeat((i % 97) as usize));
        let r = s
            .execute(&c, &Request::new("note.add", json!({"text": text})))
            .expect("write");
        assert!(r.is_done());
        say(format!("note {g} {i}"));
        if !wipe {
            let r = s
                .execute(
                    &c,
                    &Request::new(
                        "done.record",
                        json!({"day": day.to_string(), "minutes": 30, "remark": text}),
                    ),
                )
                .expect("write");
            assert!(r.is_done());
        } else if i.is_multiple_of(NOTES_PER_GENERATION) {
            let folder = json!({"folder": backups.display().to_string()});
            let r = s
                .execute(&c, &Request::new("backup.run", folder))
                .expect("backup");
            assert!(r.is_done());
            let r = s
                .execute(
                    &c,
                    &Request::new("data.wipe_all", json!({})).confirmed(&["wipe-all".into()]),
                )
                .expect("wipe");
            assert!(r.is_done());
            say(format!("wiped {}", s.doc.generation()));
        }
    }
}

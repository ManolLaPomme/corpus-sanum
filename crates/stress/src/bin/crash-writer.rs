//! Writes into a person's file without stopping, until it is killed.
//! Usage: crash-writer <folder> <day YYYY-MM-DD>
//! Prints "ready" once the file exists, then one line per write.

use chrono::NaiveDate;
use corpus_core::actions::Request;
use corpus_core::ids::IdGen;
use corpus_core::{Author, Ctx, Store};
use serde_json::json;
use std::io::Write;
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (dir, day) = (
        Path::new(&args[1]),
        NaiveDate::parse_from_str(&args[2], "%Y-%m-%d").expect("day"),
    );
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
    println!("ready");
    let mut i: u64 = 0;
    loop {
        i += 1;
        let text = format!("note {i} {}", "x".repeat((i % 97) as usize));
        let r = s
            .execute(&c, &Request::new("note.add", json!({"text": text})))
            .expect("write");
        assert!(r.is_done());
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
        println!("{i}");
        let _ = std::io::stdout().flush();
    }
}

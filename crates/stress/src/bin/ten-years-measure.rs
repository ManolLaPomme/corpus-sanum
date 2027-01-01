//! Opens a person's file and notes a session, in a fresh process, and prints
//! the times and the memory used. Usage: ten-years-measure <folder> <runs>

use chrono::NaiveDate;
use corpus_core::actions::Request;
use corpus_core::{Author, Ctx, Store};
use serde_json::json;
use std::path::Path;
use std::time::Instant;

fn rss_kib(key: &str) -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with(key))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse().ok())
        })
        .unwrap_or_default()
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

#[allow(clippy::disallowed_methods)] // measuring time is the point of this tool
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let dir = Path::new(&args[1]);
    let runs: usize = args[2].parse().expect("runs");
    let before = rss_kib("VmRSS:");
    let (mut open, mut note) = (vec![], vec![]);
    let day = NaiveDate::from_ymd_opt(2027, 1, 1).expect("day");
    let c = Ctx::new(
        day.and_hms_opt(19, 0, 0).expect("time"),
        Author::Person,
        "writer",
    );
    let mut after_open = 0;
    for i in 0..runs {
        let t = Instant::now();
        let mut s = Store::open(dir).expect("open");
        open.push(t.elapsed().as_secs_f64());
        after_open = after_open.max(rss_kib("VmRSS:"));
        let t = Instant::now();
        let r = s.execute(&c, &Request::new("done.record", json!({"day": "2027-01-01", "activity": "running", "minutes": 30 + i, "difficulty": 4, "pleasure": 7, "remark": "measure"}))).expect("note");
        note.push(t.elapsed().as_secs_f64());
        assert!(r.is_done());
    }
    println!(
        "{}",
        json!({"open_seconds_median": median(open), "note_seconds_median": median(note), "rss_before_kib": before, "rss_after_open_kib": after_open, "peak_kib": rss_kib("VmHWM:")})
    );
}

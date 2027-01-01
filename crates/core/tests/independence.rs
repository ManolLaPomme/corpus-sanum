//! The core depends on no screen, no network, no server and not on the
//! system clock ("today" is an input). Checked on its dependency tree and
//! on its source code.

use std::path::Path;
use std::process::Command;

const FORBIDDEN_CRATES: &[&str] = &[
    // screens
    "dioxus",
    "tauri",
    "leptos",
    "winit",
    "egui",
    "iced",
    "slint",
    "gtk",
    "wgpu",
    "druid",
    "makepad",
    // network and servers
    "reqwest",
    "hyper",
    "ureq",
    "tokio",
    "async-std",
    "mio",
    "socket2",
    "tungstenite",
    "rustls",
    "native-tls",
    "openssl",
    "curl",
    "isahc",
    "surf",
    "h2",
    "axum",
    "actix-web",
    "warp",
    "tonic",
];

const FORBIDDEN_CODE: &[&str] = &[
    "SystemTime",
    "Instant::now",
    "Utc::now",
    "Local::now",
    "std::net",
    "TcpStream",
    "UdpSocket",
    "thread::sleep",
];

fn cargo() -> String {
    std::env::var("CARGO").unwrap_or_else(|_| "cargo".into())
}

/// Packages the core is built with (normal dependencies), with their features.
fn core_tree() -> String {
    let out = Command::new(cargo())
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "tree",
            "-p",
            "corpus-core",
            "-e",
            "normal",
            "--prefix",
            "none",
            "--format",
            "{p} [{f}]",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

/// Forbidden calls found in the core's sources.
fn forbidden_in(src: &Path) -> Vec<String> {
    let mut found = vec![];
    for e in std::fs::read_dir(src).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            found.extend(forbidden_in(&p));
        } else if p.extension().is_some_and(|x| x == "rs") {
            let text = std::fs::read_to_string(&p).unwrap();
            for f in FORBIDDEN_CODE {
                if text.contains(f) {
                    found.push(format!("{}: {f}", p.display()));
                }
            }
        }
    }
    found
}

#[test]
fn no_screen_no_network_crate_in_the_core() {
    let tree = core_tree();
    assert!(tree.contains("loro"), "the tree was not read: {tree}");
    for line in tree.lines() {
        let name = line.split_whitespace().next().unwrap_or_default();
        assert!(
            !FORBIDDEN_CRATES.contains(&name),
            "the core depends on {name}"
        );
    }
}

#[test]
fn the_core_cannot_read_the_clock() {
    // chrono is built without its clock: `Utc::now()` does not even exist in the core.
    let tree = core_tree();
    let chrono = tree
        .lines()
        .find(|l| l.starts_with("chrono "))
        .expect("chrono in the tree");
    assert!(
        !chrono.contains("clock") && !chrono.contains("now"),
        "chrono has its clock: {chrono}"
    );
    let found = forbidden_in(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
    assert!(
        found.is_empty(),
        "the core reads the clock or the network: {found:?}"
    );
}

#[test]
fn the_check_sees_a_clock_call() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("x.rs"),
        "fn f() { let _ = std::time::SystemTime::now(); }",
    )
    .unwrap();
    assert_eq!(forbidden_in(tmp.path()).len(), 1);
}

//! Need 47: no setting is written in the code. Every number literal in the
//! code of the application (outside tests) must be 0 or 1, or sit on a line
//! marked `// fixed: <reason>` (calendar, data format scale, byte layout...),
//! never a tuning value: those live in settings/catalog.toml.

use proc_macro2::LineColumn;
use std::path::{Path, PathBuf};
use syn::visit::Visit;

struct Finder<'a> {
    lines: &'a [&'a str],
    found: Vec<(usize, String)>,
}

impl Finder<'_> {
    fn check(&mut self, text: String, at: LineColumn) {
        let allowed = ["0", "1", "0.0", "1.0"].contains(&text.as_str());
        let line = at.line.saturating_sub(1);
        let marked = |i: usize| self.lines.get(i).is_some_and(|l| l.contains("// fixed:"));
        if !allowed
            && !marked(line)
            && !(line > 0
                && marked(line - 1)
                && self.lines[line - 1].trim_start().starts_with("//"))
        {
            self.found.push((at.line, text));
        }
    }
}

impl<'ast> Visit<'ast> for Finder<'_> {
    fn visit_lit_int(&mut self, i: &'ast syn::LitInt) {
        self.check(i.base10_digits().to_string(), i.span().start());
    }
    fn visit_lit_float(&mut self, f: &'ast syn::LitFloat) {
        self.check(f.base10_digits().to_string(), f.span().start());
    }
    fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
        // `#[cfg(test)] mod tests` is test code.
        if !m
            .attrs
            .iter()
            .any(|a| a.path().is_ident("cfg") && a.meta.to_token_stream_string().contains("test"))
        {
            syn::visit::visit_item_mod(self, m);
        }
    }
}

trait TokenString {
    fn to_token_stream_string(&self) -> String;
}
impl TokenString for syn::Meta {
    fn to_token_stream_string(&self) -> String {
        quote_like(self)
    }
}
fn quote_like(m: &syn::Meta) -> String {
    match m {
        syn::Meta::List(l) => l.tokens.to_string(),
        _ => String::new(),
    }
}

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n != "tests") {
                sources(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Numbers written in the code, outside tests and marked lines.
pub fn numbers_in(root: &Path) -> Vec<String> {
    let mut files = vec![];
    for c in ["core", "i18n", "cli", "migrate"] {
        sources(&root.join(c).join("src"), &mut files);
    }
    let mut bad = vec![];
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        // A whole file of fictitious test data may opt out, saying so on its first line.
        if lines
            .first()
            .is_some_and(|l| l.contains("fixed-file: fictitious test data"))
        {
            continue;
        }
        let ast = syn::parse_file(&text).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
        let mut v = Finder {
            lines: &lines,
            found: vec![],
        };
        v.visit_file(&ast);
        for (line, lit) in v.found {
            bad.push(format!("{}:{line}: {lit}", f.display()));
        }
    }
    bad
}

#[test]
fn no_setting_number_in_the_code() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let bad = numbers_in(&root);
    assert!(
        bad.is_empty(),
        "numbers written in the code (move them to settings/catalog.toml, or mark a structural constant `// fixed: <reason>`):\n{}",
        bad.join("\n")
    );
}

#[test]
fn the_check_sees_a_number() {
    // The check itself must catch a planted number.
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("core/src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("lib.rs"), "pub fn limit() -> f64 { 1.25 }\npub fn ok() -> usize { 1 } // fixed: reason\npub fn marked() -> u8 { 7 } // fixed: calendar\n").unwrap();
    let bad = numbers_in(tmp.path());
    assert_eq!(bad.len(), 1, "{bad:?}");
    assert!(bad[0].ends_with("1.25"));
}

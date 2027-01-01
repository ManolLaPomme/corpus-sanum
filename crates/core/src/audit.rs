//! Look inside a file the way an attacker would: raw bytes, and, when it is a
//! Loro file, its whole decoded history (Loro compresses its files, so a raw
//! search alone could miss a text). Used to prove that erased text is gone.

use loro::{LoroDoc, VersionVector};

/// Raw bytes, followed by the decoded history and state when the bytes are a Loro file.
pub fn readable_forms(bytes: &[u8]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    let d = LoroDoc::new();
    if d.import(bytes).is_ok() {
        if let Ok(h) = d.export_json_updates(&VersionVector::default(), &d.oplog_vv())
            && let Ok(j) = serde_json::to_vec(&h)
        {
            out.extend(j);
        }
        if let Ok(j) = serde_json::to_vec(&crate::json::from_loro(&d.get_deep_value())) {
            out.extend(j);
        }
    }
    out
}

/// Does the text appear in these bytes, raw or decoded?
pub fn contains_text(bytes: &[u8], text: &str) -> bool {
    let n = text.as_bytes();
    let hay = readable_forms(bytes);
    !n.is_empty() && hay.windows(n.len()).any(|w| w == n)
}

/// Every file under a folder (none if it does not exist), sorted.
pub fn files_under(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(files_under(&p))
        } else {
            out.push(p)
        }
    }
    out.sort();
    out
}

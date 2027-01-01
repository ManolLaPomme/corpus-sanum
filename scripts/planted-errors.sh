#!/bin/sh
# Plant known errors one at a time and check that the tests catch each one.
# Every planted error is undone (git checkout) before the next. Run on a clean tree.
set -u
cd "$(dirname "$0")/.."
if ! git diff --quiet; then echo "the working tree is not clean"; exit 1; fi

caught=0
missed=0
plant() {
    name=$1; file=$2; from=$3; to=$4; shift 4
    if ! grep -qF -- "$from" "$file"; then echo "SETUP ERROR: $name: text not found in $file"; missed=$((missed+1)); return; fi
    python3 - "$file" "$from" "$to" <<'PY'
import sys
p, a, b = sys.argv[1:4]
s = open(p).read()
open(p, 'w').write(s.replace(a, b, 1))
PY
    if "$@" >/dev/null 2>&1; then
        echo "MISSED: $name"; missed=$((missed+1))
    else
        echo "caught: $name"; caught=$((caught+1))
    fi
    git checkout -q -- "$file"
}

T="cargo test -q"
plant "previous file version kept after erase" crates/core/src/purge.rs \
    'std::fs::remove_file(&prev)?;' 'let _ = &prev;' $T -p corpus-core --test delete
plant "older generation accepted" crates/core/src/sync.rs \
    'if !blank && p.generation < mine {' 'if false && p.generation < mine {' $T -p corpus-core --test delete
plant "history trimmed without waiting for every device" crates/core/src/purge.rs \
    'active.iter().all(|d| r.acks.contains(d))' 'true' env SYNC_SCENARIOS=300 $T -p corpus-core --test sync_sim
plant "concurrent days not kept (last writer wins)" crates/core/src/doc.rs \
    'if is_mv(kind, k) {' 'if false && is_mv(kind, k) {' $T -p corpus-core --test conflicts
plant "goal replaced twice not reported" crates/core/src/conflicts.rs \
    'if ids.len() > 1 {' 'if ids.len() > 99 {' $T -p corpus-core --test conflicts
plant "warnings skipped" crates/core/src/actions/mod.rs \
    'if open.is_empty() { Ok(()) } else { Err(Stop::Confirm(open)) }' 'let _ = open; Ok(())' $T -p corpus-core --test actions
plant "import forgets the notices already given" crates/core/src/export.rs \
    '(SHOWN, &data[SHOWN])' '(SHOWN, &serde_json::Value::Null)' $T -p corpus-core --test export_import
plant "file written in place (no temporary file)" crates/core/src/store.rs \
    'let tmp = with_ext(path, ".tmp");' 'let tmp = path.to_path_buf();' $T -p corpus-stress --test crash
plant "migration skips a row" crates/migrate/src/migrate.rs \
    'for r in rows("realises") {' 'for r in rows("realises").into_iter().skip(1) {' $T -p corpus-migrate --test migration
plant "English message missing" locales/en/core.ftl \
    'warn-wipe-all = ' 'warn-wipe-all-typo = ' $T -p corpus-i18n --test languages
plant "text written in the code" crates/cli/src/main.rs \
    'say(e, &Msg::new("cli-confirm-hint"));' 'println!("Nothing changed, use --yes");' $T -p corpus-cli --test cli
plant "setting number written in the code" crates/core/src/actions/sessions.rs \
    'x.settings.i64("done.notable_previous_weeks")' '3' $T -p corpus-core --test no_numbers_in_code
plant "core reads the system clock" crates/core/src/ctx.rs \
    'pub fn today(&self) -> NaiveDate {' 'pub fn today(&self) -> NaiveDate { let _ = std::time::SystemTime::now();' $T -p corpus-core --test independence
plant "erased text left in backups" crates/core/src/purge.rs \
    'crate::backup::scrub_backups(&b, &store.doc.person(), &erased, store.ids.peer(), &ctx)?;' 'let _ = (&b, &erased);' $T -p corpus-core --test delete

echo "planted errors: $caught caught, $missed missed"
[ "$missed" -eq 0 ]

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
# Deletion and backups
plant "older generation accepted" crates/core/src/sync.rs \
    'if p.generation < mine {' 'if false && p.generation < mine {' $T -p corpus-core --test delete
plant "history trimmed without waiting for every device" crates/core/src/purge.rs \
    'active.iter().chain(&r.devices).all(|d| r.acks.contains(d))' 'true' env SYNC_SCENARIOS=300 $T -p corpus-core --test sync_sim
plant "erased text left in backups" crates/core/src/backup.rs \
    'let written = clean.and_then(|c| safe_write(&f, &c, |_| true));' 'let written = clean.map(|_| ());' $T -p corpus-core --test delete
plant "a damaged backup copy stops the cleanup" crates/core/src/backup.rs \
    'None => left.push(f),' 'None => return vec![f],' $T -p corpus-core --test delete
plant "cleanup not noted before the change" crates/core/src/store.rs \
    'self.mark(&cleanup);' 'let _ = &cleanup;' $T -p corpus-core --test delete
plant "erasing loses to a change made elsewhere" crates/core/src/purge.rs \
    'if found.is_empty() {' 'if true {' $T -p corpus-core --test delete
plant "an assistant may erase for good" crates/core/src/actions/misc.rs \
    'const PERSON: &[Author] = &[Author::Person];' 'const PERSON: &[Author] = &[];' $T -p corpus-core --test delete
plant "a wrong clock shortens the days before erasing" crates/core/src/actions/misc.rs \
    'if ok(first) && ok(at) {' 'if ok(at) {' $T -p corpus-core --test delete
# Generations and exchanges
plant "delete everything received without the person" crates/core/src/sync.rs \
    'if !wipe {' 'if false {' $T -p corpus-core --test generations
plant "import takes the generation of the file" crates/core/src/actions/data.rs \
    '"person", "generation", "format"' '"person", "format"' $T -p corpus-core --test generations
plant "newer format received" crates/core/src/doc.rs \
    'if self.format() > crate::FORMAT_VERSION {' 'if false {' $T -p corpus-core --test generations
plant "a removed device is never told" crates/core/src/sync.rs \
    'if !covered && !p.active.is_empty() && !p.active.contains(&store.local.device) {' 'if false {' $T -p corpus-core --test delete
plant "a removed device keeps sending its changes" crates/core/src/sync.rs \
    '.is_some_and(|d| d.get("removed_at").is_some_and(|r| !r.is_null()))' '.is_some_and(|_| false)' $T -p corpus-core --test delete
# Files
plant "file written in place (no temporary file)" crates/core/src/store.rs \
    'let tmp = with_ext(path, ".tmp");' 'let tmp = path.to_path_buf();' $T -p corpus-stress --test crash
plant "a change confirmed before it is written" crates/core/src/actions/mod.rs \
    'if spec.kind == ActionKind::Write {' 'if spec.kind == ActionKind::Write && spec.id != "note.add" {' $T -p corpus-stress --test crash
plant "a damaged file replaces the version before" crates/core/src/store.rs \
    'fs::rename(path, &aside)?;' 'let _ = &aside;' $T -p corpus-core --test storage
# Conflicts, actions, export
plant "concurrent days not kept (last writer wins)" crates/core/src/doc.rs \
    'if is_mv(kind, k) {' 'if false && is_mv(kind, k) {' $T -p corpus-core --test conflicts
plant "goal replaced twice not reported" crates/core/src/conflicts.rs \
    'if ids.len() > 1 {' 'if ids.len() > 99 {' $T -p corpus-core --test conflicts
plant "warnings skipped" crates/core/src/actions/mod.rs \
    'Err(Stop::Confirm(open))' 'Ok(())' $T -p corpus-core --test actions
plant "import forgets the notices already given" crates/core/src/actions/data.rs \
    'for root in [crate::doc::SHOWN, crate::doc::SET_ASIDE] {' 'for root in [crate::doc::SET_ASIDE] {' $T -p corpus-core --test export_import
plant "imported records not checked" crates/core/src/actions/restore.rs \
    'Err(m) => moved.push((k.clone(), v.clone(), m)),' 'Err(_) => { out.insert(k.clone(), v.clone()); }' $T -p corpus-core --test export_import
# Migration: fields swapped, renamed or moved, rows skipped, answers, days
plant "migration: minutes taken from the pleasure" crates/migrate/src/migrate.rs \
    'put(&mut rec, "minutes", r.int("duree_min")' 'put(&mut rec, "minutes", r.int("plaisir")' $T -p corpus-migrate --test migration
plant "migration: difficulty renamed" crates/migrate/src/migrate.rs \
    'put(&mut rec, "difficulty", r.int("ressenti")' 'put(&mut rec, "pleasure_x", r.int("ressenti")' $T -p corpus-migrate --test migration
plant "migration: remark moved apart" crates/migrate/src/migrate.rs \
    'put(&mut rec, "remark", r.get("remarque")' 'put(&mut rec, "remarque", r.get("remarque")' $T -p corpus-migrate --test migration
plant "migration skips a row" crates/migrate/src/migrate.rs \
    'for r in rows("realises") {' 'for r in rows("realises").into_iter().skip(1) {' $T -p corpus-migrate --test migration
plant "migration: answers not translated" crates/migrate/src/migrate.rs \
    'const HOW_ARE_YOU_KIND: &str = "nouvelles";' 'const HOW_ARE_YOU_KIND: &str = "none";' $T -p corpus-migrate --test migration
plant "migration: day taken in universal time" crates/migrate/src/migrate.rs \
    '.and_then(|v| self.zone.local(v))
            .map(|t| t.date().to_string())' '.and_then(|v| v.get(..10).map(String::from))' $T -p corpus-migrate --test migration
# Languages, numbers, independence
plant "English message missing" locales/en/core.ftl \
    'warn-wipe-all = ' 'warn-wipe-all-typo = ' $T -p corpus-i18n --test languages
plant "text written in the code" crates/cli/src/main.rs \
    'say(e, &Msg::new("cli-confirm-hint"));' 'println!("Nothing changed, use --yes");' $T -p corpus-cli --test cli
plant "setting number written in the code" crates/core/src/actions/sessions.rs \
    'x.settings.i64("done.notable_previous_weeks")' '3' $T -p corpus-core --test no_numbers_in_code
plant "core reads the system clock" crates/core/src/ctx.rs \
    'pub fn today(&self) -> NaiveDate {' 'pub fn today(&self) -> NaiveDate { let _ = std::time::SystemTime::now();' $T -p corpus-core --test independence

echo "planted errors: $caught caught, $missed missed"
[ "$missed" -eq 0 ]

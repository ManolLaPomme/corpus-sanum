# Corpus sanum — core

Corpus sanum is a training app for iPhone and Android: it follows what a person
really does (sessions, goals, availability, discomfort) and, later, builds a plan
that fits. It works without a server, without an account and without AI.

This repository holds **step 1: the core, without any screen**. It contains:

- **the person's data**: one Loro file per person. Loro is a
  library that merges changes made on several devices;
- **the action catalogue**: the only way to change the data. Screens, the AI and
  the connector will all use it;
- **the settings catalogue**: every number the app uses, in one file;
- **sync** between devices, real **deletion**, **delete everything**, **export**,
  **import** and **dated backups**;
- the **migration tool**, which reads a copy of the previous database;
- **languages**: French and English. Adding one is adding a folder;
- a **command-line program** that can make the app do everything.

The visible name of the app is set in one place: [`app.toml`](app.toml).
The code is under the MIT licence ([LICENSE](LICENSE)). The libraries it uses are
listed in [ATTRIBUTIONS.md](ATTRIBUTIONS.md).

## Build

You need Rust (stable, edition 2024).

```sh
cargo build --release
./target/release/corpus --help            # the command-line program
```

The core also builds for phones:

```sh
rustup target add aarch64-linux-android aarch64-apple-ios
cargo check -p corpus-core -p corpus-i18n --target aarch64-linux-android
cargo check -p corpus-core -p corpus-i18n --target aarch64-apple-ios
```

## Try it

```sh
corpus --store ./me --today 2027-01-04 --lang en init --device phone-1
corpus --store ./me do goal.add title="Half marathon" deadline=2027-04-18 distance_km=21.1
corpus --store ./me do done.record day=2027-01-03 minutes=40 difficulty=5 pleasure=8
corpus --store ./me show
corpus --store ./me describe done.record     # what the action accepts (JSON)
corpus --store ./me settings
corpus --store ./me export me.json
```

- **Warnings.** A risky action prints a warning, changes nothing and exits with
  code 2. Run it again with `--yes`, or with `--confirm <key>`, to go ahead.
- **Refusals.** Only the impossible is refused, for example a past day or two
  sessions at the same time. The program exits with code 1.
- **The date.** `--today` gives the date. The core never reads the system clock;
  only the command-line program does, when `--today` is missing.

Two devices without a server exchange files:

```sh
corpus --store ./me invite ./me-tablet --device tablet      # pair a new device
corpus --store ./me-tablet sync-out to-phone.json --for phone-1
corpus --store ./me sync-in to-phone.json
```

If the other device deleted everything, `sync-in` asks first and changes
nothing; run it again with `--yes` to delete everything here too. While a
deletion waits for another device's confirmation, `sync-out` says that the file
may still hold the erased text.

## Tests

```sh
scripts/check.sh      # everything: format, lints, tests, licences, phone targets
cargo test --workspace --exclude corpus-stress       # the quick part
```

Each requirement has its own test:

| Requirement | Test |
|---|---|
| two or three devices, with cuts, disorder, wrong clocks, "delete everything" and a removed device, end identical (1 000 random scenarios) | `crates/core/tests/sync_sim.rs` |
| erased text is in no file, read byte by byte and decoded; erasing wins over a change made elsewhere | `crates/core/tests/delete.rs`, `sync_sim.rs` |
| a device that was off during "delete everything" brings nothing back; nothing is deleted before the new copy is saved; a deletion received by file waits for the person | `crates/core/tests/delete.rs`, `generations.rs` |
| cleanups that cannot be done yet (missing backup folder, damaged copy) wait and are said | `crates/core/tests/delete.rs` |
| 50 brutal stops while writing leave 50 readable files and lose no confirmed change, also while deleting everything | `crates/stress/tests/crash.rs` |
| a damaged file is set aside and said, never put in place of the version before | `crates/core/tests/storage.rs` |
| export then import loses nothing (compared field by field); imported records go through the checks | `crates/core/tests/export_import.rs` |
| a date or a goal changed on two devices: both kept, the person chooses | `crates/core/tests/conflicts.rs` |
| actions describe themselves; warn once then run; only the impossible is refused | `crates/core/tests/actions.rs` |
| no setting number written in the code | `crates/core/tests/no_numbers_in_code.rs` |
| the core depends on no screen, network or system clock | `crates/core/tests/independence.rs` |
| licences compatible with MIT, listed in ATTRIBUTIONS.md | `crates/core/tests/attributions.rs` |
| migration of a fictitious database: counts right on both sides, every value right, field by field | `crates/migrate/tests/migration.rs` |
| languages: same messages in French and English, a fake language shows no forgotten text, a folder adds a language | `crates/i18n/tests/languages.rs`, `crates/cli/tests/cli.rs` |
| ten years of data: open and note, with times and memory | `crates/stress/tests/ten_years.rs` |

Tests that draw cases at random use fixed seeds, so a failure can be replayed.
`SYNC_SCENARIOS=20000 cargo test --release -p corpus-core --test sync_sim` runs more scenarios;
`SYNC_FIRST=1646 SYNC_SCENARIOS=1 SYNC_TRACE=1` replays one of them and prints what happens.
`scripts/planted-errors.sh` plants known errors one at a time and checks that a test fails for each.

## Add a language

1. Copy `locales/en/` to `locales/<code>/`. The folder name is the language
   code, for example `de`, `pt-BR` or `ar`.
2. Translate the values in the `.ftl` files (Fluent
   syntax). Keep every message id and every `{ $variable }` as it is.
3. That's all. Nothing changes in the code: `corpus --lang de …` uses the new
   folder. A text missing from your files is shown in the fallback language
   (the setting `i18n.fallback_language`, English by default).

Numbers, dates and the reading direction (left to right or right to left) come
from the Unicode data of the ICU4X
library, so they need no translation.

To find text that was written in the code instead of the language files, run
`corpus --lang qps-ploc …`. This fake language shows every known text
transformed (accented and longer); anything left plain is a forgotten text.
`crates/i18n/tests/languages.rs` checks that French and English have the same
messages with the same variables.

## How it is organised

```
app.toml             visible name of the app
data/                shipped knowledge: activities, exercises, quantities, body zones (identifiers and numbers)
locales/<lang>/      all visible words, one folder per language (Fluent files)
settings/catalog.toml  every setting: value, unit, possible range, advised range, source or "choice"
settings/tuned.toml    values found by the tuning tool (layer 2)
crates/core          the core: data, actions, settings, sync, deletion, export, backup
crates/i18n          words for the core's messages (Fluent + ICU4X)
crates/cli           the `corpus` command-line program
crates/migrate       migration from the previous database (see its README)
crates/stress        torture tools: killed writer, ten-year measurement
```

### Data

Each person has one Loro file, `person.loro`. It contains:

- `facts`: dated facts: identity, activities, goals, availability, health,
  periods, notes… A fact is never modified: it is replaced or closed, so the
  history stays;
- `planned` and `done`: planned sessions and done sessions;
- `checkins`: answers to "How are you?" and other questionnaires;
- `conditions`, `revisions`, `cycles`, `messages`;
- the person's setting values, and the one-time notices already given.

Every record carries its own id, its person's id, who changed it last and when.
Each change is also recorded in the Loro history with its author, device, action
and date. The format is numbered (`meta.format`): a file of a newer format is
refused, never changed. Records that arrived whole (an import, the migration)
and failed the checks are kept in `set_aside`, with their reason; a value that
failed goes to the record's `extra`, with its reason in `extra_reasons`.

Two kinds of files stay outside the Loro file:

- watch recordings, in `watch/`: they never change;
- recomputed data, in `cache/`: it can be thrown away.

Writing is safe: the new version is written next to the file, flushed and read
back, then moved in place. The previous version stays as `person.loro.prev`. A
damaged file is moved aside (`person.loro.damaged-1`), the person is told, and
the version before is opened.

Replacing the whole file ("delete everything", a deletion received from another
device, a fresh copy after removal) follows one order: build the new copy,
check it, save it, and only then clean what the old one left. Cleanups are
noted in `local.json` first, resumed after every action, exchange and opening,
and said to the person while something is left (a backup folder not mounted, a
damaged copy).

Texts produced by the app are stored as messages (an id plus values), never as
sentences, so they change language with the app. Text written by the person is
kept as it is.

### Actions

[`crates/core/src/actions`](crates/core/src/actions) holds the catalogue. Each
action declares its fields (type, required or not, limits taken from the
settings). `corpus describe` prints this description as JSON. An action answers
in one of three ways:

- `Done`, with the one-time notices to show;
- `NeedsConfirmation`, with warnings: nothing changed; send the request again
  with the warning keys to go ahead;
- `Refused`: the request is impossible.

The checks that need the planning engine (load, fatigue, pain) have their place
in [`checks.rs`](crates/core/src/checks.rs). For now they find nothing; step 2
fills them in.

### Settings

[`settings/catalog.toml`](settings/catalog.toml) holds every setting: name,
value, unit, possible range, advised range, and status: a named source,
coaching practice, a hand-picked choice, or a trial value.

There are three layers, and the last one wins:

1. the shipped value;
2. the tuned value (`settings/tuned.toml`);
3. the person's value.

A value outside the possible range is refused; outside the advised range, the
app warns once. A test refuses any tuning number written in the code. Only
structural constants (calendar, scales of the data format, byte layouts) may
appear, each named once and marked `// fixed: <reason>`.

### Conflicts

When two devices change the same date or the same goal while offline, both
values are kept and the person chooses:

- a goal (or any other fact) replaced on both devices gives two current
  versions of it;
- the day and time of a planned session keep every concurrent value.

For everything else, Loro decides.

### Deletion

- **Delete** marks a record as deleted; it can be restored. After
  `data.erase_after_days` days, it is erased.
- **Erase** removes the record and trims it from the Loro history on every
  device. Loro keeps deleted text in its history, so the order matters:
  1. the leader device writes a common point;
  2. every device acknowledges it;
  3. each device trims its history at that point, only once every active device
     has acknowledged.

  So no change is ever refused. If changes were made at the same time as the
  point, the trim is detected as ineffective and a new round starts. Then the
  previous file version, the format copies and the known backups are cleaned.
- **Delete everything** starts a new *generation* of the file. A device still on
  the old generation is refused. When it comes back, it erases its own files
  before taking the new data.

### Sync

`corpus_core::sync` exchanges packets. Each packet says which changes the
sender has, so the other side sends what is missing. Packets may be lost,
duplicated or arrive out of order: repeating the exchange converges. A new
device is paired with `sync::invite`. The device that gives the copy registers
the new one first, so no deletion round forgets it.

### Backup

`backup.run` writes today's copy to a chosen folder. It keeps one copy for each
of the last 7 days and the last copy of each of the last 12 months; both numbers
are settings. Copies hold the state without history. Watch recordings are copied
alongside.

## Licence

MIT. See [LICENSE](LICENSE) and [ATTRIBUTIONS.md](ATTRIBUTIONS.md).

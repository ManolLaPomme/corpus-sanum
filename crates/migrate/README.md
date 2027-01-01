# corpus-migrate — taking over the previous application's data

The previous application kept everyone's data in one PostgreSQL database. This tool
reads a **copy** of that database, in the plain-text dump format, and writes one
person folder per person. It writes only through the action catalogue
(`record.restore`, author `migration`). It counts everything on both sides and
lists what it does not take.

## Use

```sh
pg_dump --data-only --no-owner old_database > copy.sql     # or a full plain dump
corpus-migrate run copy.sql ./people --today 2027-01-04 --device phone-1
```

The tool reads only the `COPY … FROM stdin;` blocks, so no database server is
needed. A custom-format dump (`-Fc`) must first be converted:
`pg_restore -f copy.sql dump.custom`.

For each person (`users` row), the tool writes a folder `./people/<old id>/`
holding the person's file, watch recordings in `watch/`, and `local.json`. It
then reopens the file to count what is really in it. It prints:

- per person: the records written by kind, counted in the reopened file;
- per table: the rows read, the rows taken, and why the others are not taken.

The full report goes to `./people/migration-report.json`.

To try it without real data:

```sh
corpus-migrate fake fake.sql --people 3 --seed 1
corpus-migrate run fake.sql ./out
```

`src/fake.rs` writes a fictitious database in the same dump format, with tricky
texts: tabs, new lines, backslashes, quotes, emoji. The test
`tests/migration.rs` checks the counts on both sides for random fictitious
databases.

## What becomes what

| Old table | New records | Notes |
|---|---|---|
| `faits` | `facts` | History kept: `remplace` → `replaces` (new ids), `clos_le` → `closed_at`, `clos_raison` → `close_note`. Rubrics and values get new identifiers (`objectif` → `goal`, `course` → `running`, `genou` → `knee`…). Anything that does not fit a new field is kept under `extra`. |
| `users.display_name` | the identity fact's `first_name` | The rest of `users` was for the server. |
| `seances` | `planned` | Day and time become concurrent-value fields. Contents are rewritten: `etapes` → `steps`, `grandeurs` → `quantities` with new quantity ids, named intensities → ids. `fixe` → `frozen`. |
| `realises` | `done` | Weather keys renamed; difficulty (`ressenti`), enjoyment, remark, measures and per-step detail kept. |
| `demandes` | `checkins` | Questions copied as they were; answers keyed `zone-<old fact id>` point to the new fact ids. |
| `conditions`, `revisions`, `periodes`, `fil` | `conditions`, `revisions`, `cycles`, `messages` | Session ids in plan changes also get the new ids. |
| `meteo_reglages` | a `location` fact | Thresholds, dismissed proposals and announcements already made are kept under `extra`. |
| `fichiers_montre` | `watch/<activity id>.fit` | Bytes copied as they are. |
| `a_faire` | `meta.followup_since` | Only the date of the first row (start of the follow-up). |

## Not taken (and why)

- `reglages_montre`: files are now always kept.
- `rappels_seance`: no reminders in the new app.
- `plans_montre`, `previsions`: they are recomputed.
- `ias`: AI keys are encrypted with the server's key; they must be entered again.
- `liaisons`, `liaisons_clients`: the watch must be linked again.
- Shared knowledge (`activites`, `exercices`, `grandeurs`, `regles`, `biblio_*`,
  `modeles_questions`, `*_revisions`): it ships with the app. It is compared,
  not copied: ids present in the database but missing from the shipped data are
  reported (`knowledge_missing`).
- Server tables (sessions, tokens, OAuth, clock, queues, logs).

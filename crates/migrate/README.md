# corpus-migrate — taking over the previous application's data

The previous application kept everyone's data in one PostgreSQL database. This tool
reads a **copy** of that database, in the plain-text dump format, and writes one
person folder per person. It writes only through the action catalogue
(`record.restore`, author `migration`). It counts everything on both sides and
lists what it does not take.

## Use

```sh
pg_dump --data-only --no-owner old_database > copy.sql     # or a full plain dump
corpus-migrate run copy.sql ./people --today 2027-01-04 --device phone-1 --timezone Europe/Paris
```

The previous database writes instants in universal time. A day drawn from an
instant (the day a fact was said) is the day in the people's time zone, read
from the system's zone files (`/usr/share/zoneinfo`, or `--zoneinfo <folder>`);
without `--timezone`, UTC.

The tool reads only the `COPY … FROM stdin;` blocks, so no database server is
needed. A custom-format dump (`-Fc`) must first be converted:
`pg_restore -f copy.sql dump.custom`.

For each person (`users` row), the tool writes a folder `./people/<old id>/`
holding the person's file, watch recordings in `watch/`, and `local.json`. It
then reopens the file to count what is really in it. It prints:

- per person: the records written by kind, counted in the reopened file;
- per table: the rows read, the rows taken, and why the others are not taken;
- per field: how many values went to `extra`, and why;
- the columns read but not taken, and why;
- the rows set aside whole (a row naming no known person, a record the checks
  refuse), with their reason;
- the health facts whose place names no known zone.

The full report goes to `./people/migration-report.json`.

To try it without real data:

```sh
corpus-migrate fake fake.sql --people 3 --seed 1
corpus-migrate run fake.sql ./out
```

`src/fake.rs` writes a fictitious database in the same dump format, with tricky
texts: tabs, new lines, backslashes, quotes, emoji. For every row it also writes
the record the new application must hold, in its own words. The test
`tests/migration.rs` checks the counts on both sides and compares every record
value by value, field by field, both ways.

Every record goes through the checks of the actions. What the tool cannot
translate is passed on under a plain name: the checks keep it under `extra`
with its reason (`extra_reasons`), or set the whole record aside with its
reason. Nothing is dropped in silence.

## What becomes what

| Old table | New records | Notes |
|---|---|---|
| `faits` | `facts` | History kept: `remplace` → `replaces` (new ids), `clos_le` → `closed_at`; `close_reason` is `replaced` only when a later fact replaces this one. `clos_raison` has no field: `extra`. Rubrics and values get new identifiers (`objectif` → `goal`, `course` → `running`…). A health place is free text: its zones are read from it (whole words, plurals, longest name first, several zones), with the side; the text stays in `zone_text`; no zone found gives the zone `unspecified`. |
| `users.display_name` | `first_name` of the current identity fact | A new identity fact when none is current. The rest of `users` was for the server. |
| `seances` | `planned` | Day and time become concurrent-value fields. Contents are rewritten: `etapes` → `steps`, `grandeurs` → `quantities`, named intensities → ids (an unknown name stays as text). `role`: `facile1` → role `easy`, rank 2; `cle:cotes` → role `key`, key kind `hills`. `fixe` → `frozen`. `avant` has no field: `extra`. |
| `realises` | `done` | Difficulty (`ressenti`), pleasure, remark, measures, per-step detail; weather with felt temperature at the start and at the end. |
| `demandes` | `checkins` | "How are you?" (`nouvelles`): `forme`, `sommeil`, `moral`, `douleur`, `mot` → `form`, `sleep`, `mood`, `general_pain`, `word`; `zone-<fact>` → `zones` (the discomfort, its zone, the score). Other answers stay in `answers`. |
| `conditions`, `revisions`, `periodes`, `fil` | `conditions`, `revisions`, `cycles`, `messages` | Session ids in plan changes also get the new ids. |
| `meteo_reglages` | a `location` fact | With the time zone given. Thresholds, dismissed proposals and announcements already made go to `extra`; the position only if it was turned on. |
| `fichiers_montre` | `watch/<activity id>.fit` | Bytes copied as they are. |
| `a_faire` | `meta.followup_since` | Only the date of the first row (start of the follow-up). |

## Not taken (and why)

- `reglages_montre`: files are now always kept.
- `rappels_seance`: no reminders in the new app.
- `plans_montre`, `previsions`: they are recomputed.
- `ias`: AI keys are encrypted with the server's key; they must be entered again.
- `liaisons`, `liaisons_clients`: the watch must be linked again.
- Shared knowledge: it ships with the app. `activites`, `exercices` and
  `grandeurs` are compared, not copied: ids present in the database but missing
  from the shipped data are reported (`knowledge_missing`). `regles`,
  `biblio_*`, `modeles_questions` and `*_revisions` are not compared: the
  report says so; check the shipped files by hand.
- Going back to the previous database is not written yet: it comes before the
  switch.
- Server tables (sessions, tokens, OAuth, clock, queues, logs).

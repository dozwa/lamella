# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository. It holds what applies everywhere. Module details live next to the code and are loaded when you work there: **`crates/ort-core/CLAUDE.md`** (every core module, its events and functions, the tests) and **`app/CLAUDE.md`** (Tauri shell, every UI file, build variants, updates, browser bridge). Read the relevant one before changing a module.

## Project

The app is called **Lamella** (until December 2026 „Open Review Tool“). The repository is `dozwa/lamella`. Otherwise only the visible name changed: crates (`ort-core`, `ort-verify`, `open-review-tool`), the bundle identifier `org.openreviewtool.desktop` (it fixes the data folder and must stay), file formats and the Keychain entry keep the old name. Logo sources are in `docs/img/logo`; the app icon in `app/src-tauri/icons` and `app/public/logo.png` are rendered from `svg/lamella-icon.svg` (tile trimmed, set on the Mac icon grid: 824 of 1024 px in the `.icns`); sizes up to 64 px and `app/public/favicon.png` use the simplified `svg/lamella-favicon.svg`.

Open-source screening tool for scoping reviews (JBI) and systematic reviews, built as a native desktop app for macOS, Windows and Linux (Rust core + Tauri 2 + React). There is no server: team members exchange signed files. All project prose is **German**: code comments, docstrings, UI strings, error messages, docs, CI step names and commit messages. Keep new text German. The app itself is bilingual (German, English): the German text in the source is the key, translations live in catalogues (see `i18n.rs` below), and every new user-facing text needs its English entry.

`docs/umsetzungsplan.md` is the current plan (milestones 0–11, all done; writing back to Zotero, #22, and direct search in PubMed/OpenAlex, #5, were dropped on 18.12.2026) and `docs/review-workflow.md` the workflow it implements. `docs/anforderungsanalyse.md` holds requirements, the stage model, the event catalogue and the plan, including the decision for the Mac app (section "Entscheidung: native Mac-App mit Austauschdateien"). `CHANGELOG.md` says what changed for users. `docs/abweichungen.md` lists deviations from the plan and open decisions, `docs/pruefung.md` what the tests cover, `docs/reifegrad.md` what Alpha, Beta and 1.0 mean, the criteria for moving on and the schedule (the app is an Alpha and says so in the sidebar); the README stays short and points to the wiki and these files.

The website https://lamella.dorianzwanzig.de is the folder `site/` (fixed files plus an isolated nginx container on the server); `site/README.md` says how to deploy it and how to check the isolation.

## Branches and releases

Work happens on the branch **`dev`**; `main` is the state of the released version and is never committed to directly. `docs/entwickeln.md` (day to day, making a version) and `docs/veroeffentlichen.md` (secrets, signing, updates, rehearsal) are the references.

- `app/src-tauri/tauri.conf.json` describes the **dev app** („Lamella Dev“, identifier `org.openreviewtool.desktop.dev`, own data folder and Keychain service). `tauri dev`, a plain `tauri build` and CI build it; only `scripts/build-release.sh` lays `tauri.release.conf.json` (and `tauri.updater.conf.json`) over it. Windows builds exist (CI artifact, unsigned NSIS); a release also builds the Windows installer (x64, without Microsoft signature, by decision, with updater signature) and Linux (x64 AppImage with updater signature, and a .deb). Details: `app/CLAUDE.md`.
- Versions: `X.Y.Z-dev` on `dev`, `X.Y.Z` on `main`. `scripts/set-version.py <version>` writes every file, `--check` (CI) verifies they agree. A merge of `dev` into `main` (merge commit, never squash) runs `.github/workflows/release.yml`: `scripts/release.py version` sets the version, moves the changelog entries, commits and tags; the app is built for Apple Silicon only (`aarch64-apple-darwin`; Intel Macs get no updates) into a **draft** release with `latest.json`; `scripts/release.py dev` merges back and sets the next dev version. Publishing the draft runs `updates.yml`, which puts `latest.json` on the branch `updates`.
- **Every change a user would notice gets a line in `CHANGELOG.md`** under „Auf `dev`, in keiner Version“ (German, written for users; the update dialog shows it). The script depends on the headings „## Auf `dev`, in keiner Version“ and „## Versionen“.
- Updates (`update.rs`, `Update.tsx`, `latest.json` on branch `updates`): see `app/CLAUDE.md`. `exchange::compatibility()` goes into `latest.json`; `store::SCHEMA_STEP` must equal `MIGRATIONS.len()`.

## Commands

Rust comes from Homebrew's keg-only `rustup`; if `cargo` is not on PATH, use `export PATH=/opt/homebrew/opt/rustup/bin:$PATH`.

```bash
cargo test -p ort-core                         # all core tests
cargo test -p open-review-tool                 # tests of the app shell (feedback, update, Zotero, Crossref)
cargo test -p ort-core --test flow             # one test file (eventlog, projections, agreement, importers, exchange, shared, flow, workflow, publication, timestamp, demo, vocab)
cargo run -p ort-verify -- <folder, .ortpub or .ortreview>  # verification tool for a reproduction package or a review file (--owner-key, --member-key, --json, --lang)
cargo test -p ort-core gap_in_chain            # single test by name
cargo test -p ort-core --release --test bench -- --ignored --nocapture   # timings with 20,000 records
cargo fmt --all --check                        # rustfmt.toml: max_width 120
cargo clippy --workspace --all-targets -- -D warnings

cd app
npm install
npm run typecheck
npm run tauri dev                              # runs Vite on 127.0.0.1:5173 and the app
npm run tauri build -- --bundles app           # unsigned „Lamella Dev.app“ in target/release/bundle/macos/
```

A second identity on the same machine (for trying the exchange): `ORT_DATA_DIR=/tmp/x ORT_KEY_STORE=file npm run tauri dev`.

End-to-end in a browser against the real core: the development bridge (feature `bridge`, never in a release build), see `app/CLAUDE.md`.

## Architecture

**Event log is the source of truth for decisions.** Every decision is a signed, append-only event in a per-review SQLite file (`reviews/<review_id>.ortreview` in the app data dir). Bibliographic records, import batches, stage assignments and display names are ordinary tables; records and assignments are protected by digests (`records_sha256` in `RecordsImported`, `record_ids_sha256` in `StageInstanceOpened`). Names live only in the deletable `person` table; the log holds pseudonymous `actor_id`s.

- **Chains per person and stream**, not per review: each actor has a `main` stream (management, consensus) and one `stage:<id>` stream per stage for `VoteCast`/`VoteRevised`/`RecordFlaggedUndecidable` (`event::is_blindable`). This lets a package drop a blinded stage's foreign votes as whole chains without gaps. Don't move blindable events into `main` or vice versa.
- Hash = SHA-256 over canonical JSON (`canonical.rs`, RFC 8785) of the envelope without `hash`/`signature`; signature = Ed25519 over the hash. **Floats are rejected in payloads**; keep payload numbers integral.
- `catalog.rs` is the single registry of event types: a human label (`catalog::label`, catalogue key „Ereignis: …“), chain (`main` or `stage`), who may write, stage rule, payload check, and `upcast` for older payload versions. A new event type needs one entry there and no other list. `Review::append` validates before appending; `exchange::authorize` validates on merge and rejects single events. Projections read old payloads through `catalog::upcast`, never by changing the stored event.
- Table changes go into `MIGRATIONS` in `store.rs` (append only, tracked in `PRAGMA user_version`). Bundles carry `FORMAT_VERSION` 2; identity files stay at `IDENTITY_VERSION` 1.
- `store.rs` is the only write path (`Store::append` signs and chains; `insert` for already-verified foreign events). Triggers abort UPDATE/DELETE on `event`.
- Ordering across people uses `projection::order_key` (`occurred_at`, `actor_id`, `stream`, `seq`); within a chain always `seq`. `append` keeps `occurred_at` monotonic per actor. "First `StageInstanceOpened` wins" fixes stage rules.

**Rules that hold in every module** (the details per module are in `crates/ort-core/CLAUDE.md`):

- `service.rs` (`Review`) holds all business logic. **Permissions and blinding are enforced there** (`require`, `blind_active`), never only in the UI. Errors are `error::Error` variants with German text.
- **Projections are never stored**: state, report, flow numbers, duplicate candidates, rankings, matches, evaluations are recomputed from the log on every call. Only decisions are events.
- **Blind stages leak nowhere**: a projection, export, methods text or evaluation that would show others' votes or values of a blind stage leaves them out or refuses.
- **Local stays local**: settings (`settings.json`, `ProjectSettings` in `meta`), folders, AI keys, embeddings, thesaurus indexes, sync memos and the archive flag never enter the log or a package.
- **Language never enters the log**: never `tr!` anything that goes into a payload or table; built-in templates are logged in German and localized for display only.
- **No HTTP in the core**: the core builds requests and parses answers; the app (`app/src-tauri`) sends them. A new request to an outside service needs its row in `docs/DATENSCHUTZ.md`/`PRIVACY.md`.
- **Payload numbers are integers** (percent ×100, values ×10000, rectangles in ten-thousandths).
- A new event type is one entry in `catalog.rs`; a new parameter set of the ranking is a new version; a new template is one JSON file plus its entry in `workflow::BUILTIN` and a guideline file in `guidance::BUILTIN`.
- Every user-facing text is German in the source with an English entry: `crates/ort-core/i18n/en.json` for `tr!`, `app/src/i18n/en.ts` for `t` (a missing key fails `npm run typecheck`).
- Every change a user would notice gets a line in `CHANGELOG.md`; a renamed wiki page needs its name in `GUIDE_PAGES`, and a changed wiki page the same change in its English counterpart.

**Map of the core** (`crates/ort-core/src`): foundations `event`, `canonical`, `error`, `store`, `catalog`, `projection`, `service`, `i18n`, `settings`, `agreement`, `import`; workflow `workflow`, `setup`, `subsets`, `guidance`, `demo`; records and terms `criteria`, `search`, `duplicates`, `matching`, `thesaurus`, `vocab`; screening and AI `ai`, `ranking`, `prior`, `embeddings`, `ai_eval`, `sensitivity`; full texts and forms `fulltext`, `fulltext_links`, `library`, `fulltext_files`, `highlights`, `sources`, `forms`, `extraction`, `synthesis`, `appraisal`, `instruments`; report and proof `report`, `registration`, `protocol`, `publication`, `retractions`, `tsp`, `timestamp`; exchange `exchange`, `sealed`, `shared`, `backup`. `crates/ort-verify` is the command-line verification tool.

**Interface**: `docs/INTERFACE.md` holds the UI rules; every form is a component in `app/src/ui.tsx`, every colour and size is a token at the top of `app/src/styles.css`. Blue belongs to the AI, decision colours only to decisions.

**Tests**: `crates/ort-core/tests` (shared `Team` fixture in `tests/common`, end-to-end in `flow.rs`/`workflow.rs`); what they cover is in `crates/ort-core/CLAUDE.md` and `docs/pruefung.md`. The UI has no automated tests; check UI changes in the browser preview (`npx vite` in `app/`, mock in `app/src/dev/mock.ts`, which follows the Rust types by hand).

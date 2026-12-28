# Kinsaga — Architecture & Code Quality Review (v0.5.2)

**Date:** 2026-12-28
**Reviewed:** v0.5.2, commit `06e4ffc` (clean working tree)
**Scope:** Full codebase — all 12 source modules (`8,087` LOC incl. tests), `schema.json`, `Cargo.toml`, `.github/workflows/ci.yml`, `claude_skill/SKILL.md`, `STATUS.md`, and prior reviews (`CODE_REVIEW.md`, `CODE_REVIEW-2026-08.md`).
**Method:** Complete source read; full `just check` gate executed (`fmt`, `clippy -D warnings`, build, 168 tests, `cargo doc -D warnings`, `cargo audit --deny warnings`, `cargo package --locked` — all green).

---

> **Execution log (2026-12-28, branch `fix/review-p1`):** All four priority tiers (P1–P4) executed and committed cleanly on `fix/review-p1`:
> - `a5d273e` — **P1:** B1 + A2 (`country_code` + place/country split + `North Korea`/`South Korea` + generic-word fix), B2 (new-person merge dedup), B3 (category-matched shared-fact drift check), B4 (safe `apply_suggestions`).
> - `265be69` — **P2:** A3 (`LocationUpdate::Patch` moved into `facts.rs` + missing-UUID precedence), Q1 (empty `Fact.text`), Q2 (`build_location` strict errors), Q3 (`Category.color`, `with` self-ref/dups, implausible date on add/edit, empty `with` normalization, 36-char hyphenated UUID check).
> - `86eb3f0` — **P3:** A1 (`cli`/`fs`/`geocode` default-on Cargo features + dropped unused `url/serde` + CI/justfile `--no-default-features` checks), Q4 (CLI/I/O polish: `stamp_last_updated`, UTF-8 underline, `format_attachment` reuse, dead match removal, `--remove-attach` no-match warning, `&Path`), + 3 new CLI integration test suites.
> - **P4:** `STATUS.md` updated, Keep-a-Changelog `CHANGELOG.md` added (and listed in `Cargo.toml` `include`), this review recorded, obsolete mindtask task 107 closed.
>
> *Pending workstation action:* push `fix/review-p1` (or merge to `master` and push) to GitHub from workstation (`tardibot.ch` holds no GitHub token); target next minor release `0.6.0` due to public API additions (`GeocodedPlace.country_code`, `LocationUpdate::Patch`, new `FactError`/`IssueType` variants).

## 1. Summary

The July and August 2026 review fixes held cleanly. This review focused on new bugs, subtle domain-logic interactions, and library/WASM readiness:

- **4 logic bugs (B1–B4):** geocode place/country conflation + `North Korea` ≈ `South Korea` + generic-word country matching; `merge` skipping duplicate dedup for new persons; order-dependent `zip` false positives in shared-fact drift detection; `apply_suggestions` colliding on empty/duplicate UUIDs.
- **3 architectural gaps (A1–A3):** unconditional CLI + `aws-lc-sys` dependencies blocking lightweight library/WASM reuse; ignoring Nominatim's `address.country_code`; 50 lines of partial-location merging logic living in `main.rs`.
- **Schema-parity, polish, and doc drift (Q1–Q4):** empty `Fact.text`, invalid `Category.color`, `with` self-refs/duplicates, `build_location` silent drops, CLI polish, stale `STATUS.md`, missing `CHANGELOG.md`, and obsolete mindtask task 107.

## 2. Findings

| # | Priority | Area | Summary | Status |
|---|---|---|---|---|
| B1 + A2 | P1 | `src/geocode.rs` | Deserialize Nominatim `address.country_code`; split country matching from `text_fuzzy_match` place matching; fix `North Korea`/`South Korea` and generic-word ISO matching | Fixed (`a5d273e`) |
| B2 | P1 | `src/merge.rs` | Apply `DuplicateStrategy::Skip` deduplication when adding a new person not yet in target | Fixed (`a5d273e`) |
| B3 | P1 | `src/validate.rs` | Cancel category-matched leftovers before zipping perspective-phrased shared facts on same date | Fixed (`a5d273e`) |
| B4 | P1 | `src/geocode.rs` | Contextually match `apply_suggestions` to a single fact without coordinates so empty/duplicate UUIDs cannot collide | Fixed (`a5d273e`) |
| A3 | P2 | `src/facts.rs`, `src/main.rs` | Move partial location merging into `LocationUpdate::Patch`; fix missing-UUID error order | Fixed (`265be69`) |
| Q1 | P2 | `src/facts.rs`, `src/validate.rs` | Reject empty `Fact.text` in `add_fact`/`edit_fact`; warn `IssueType::EmptyText` | Fixed (`265be69`) |
| Q2 | P2 | `src/facts.rs` | `build_location` returns `MissingCountry` / `EmptyCountry` / `IncompleteCoordinates` instead of silently dropping partial inputs | Fixed (`265be69`) |
| Q3 | P2 | `src/validate.rs`, `src/facts.rs` | Validate `Category.color`, `with` self-ref/duplicates, 36-char hyphenated UUID; reject implausible dates on add/edit; normalize empty `with` to `None` | Fixed (`265be69`) |
| A1 | P3 | `Cargo.toml`, `src/lib.rs`, `src/io.rs`, `justfile`, CI | Gate `cli`, `fs`, and `geocode` behind default-on features; drop unused `url/serde`; test `--no-default-features` in gate and CI | Fixed (`86eb3f0`) |
| Q4 | P3 | `src/main.rs`, `src/io.rs`, `tests/cli.rs` | `stamp_last_updated` on stdout `--correct`/`--apply`, UTF-8 header underline, `format_attachment` reuse, dead branch cleanup, `--remove-attach` no-match warning, `&Path`, + 3 CLI integration tests | Fixed (`86eb3f0`) |
| P4 | P4 | Docs & tracker | Update `STATUS.md`, add `CHANGELOG.md`, record review, close obsolete mindtask task 107 | Done |

## 3. Deferred / Still Open

- **A4 (`src/render.rs` split):** Opening commit of B2 TUI work (mindtask task 105).
- **`Fact.group` (Schema 1.1):** Explicit link across propagated shared-fact copies (mindtask task 106).
- **CLI CRUD for bootstrap & categories:** `init`, `add-category`, `remove-category` (optional future enhancement).

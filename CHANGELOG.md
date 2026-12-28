# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- Cargo feature flags `cli`, `fs`, and `geocode` (all enabled by default) so library and WASM consumers can opt out of CLI, filesystem, and HTTP/TLS (`aws-lc-sys`) dependencies with `default-features = false`.
- `GeocodedPlace::country_code` populated from Nominatim's `address.country_code` for language-independent ISO 3166-1 alpha-2 country matching.
- `LocationUpdate::Patch { country, place, lat, lon }` in `facts::edit_fact` (moving partial-location merging out of the CLI into the library).
- `io::stamp_last_updated` helper shared between atomic `save` and `validate --correct`/`--apply` stdout output.
- Validation warnings for empty fact text (`IssueType::EmptyText`), invalid category hex colors (`IssueType::InvalidColor`), `with` self-references (`IssueType::WithSelfReference`), and duplicate `with` entries (`IssueType::DuplicatePersonRef`).
- `FactError::{EmptyText, ImplausibleDate, MissingCountry, IncompleteCoordinates}` variants.
- CLI integration tests for `timeline` filters/CSV/MD, `edit-fact` partial location patching and missing-UUID error precedence, and `merge` writes/conflict strategies.

### Changed
- **Breaking (library API):** Added `pub country_code: Option<String>` to `GeocodedPlace`, `LocationUpdate::Patch`, and new variants to `FactError` and `IssueType`.
- `facts::build_location` now returns structured errors (`MissingCountry`, `EmptyCountry`, `IncompleteCoordinates`) instead of silently dropping partial inputs.
- `add_fact` and `edit_fact` reject empty/whitespace fact text and calendar-invalid dates (e.g. `2023-02-31`); `add_fact` normalizes empty `with: Some(vec![])` to `None`.
- `validate_chronicle` and `correct_uuids` enforce standard 36-character hyphenated UUIDs matching `schema.json`.
- Dropped unused `serde` feature on the `url` dependency.

### Fixed
- Separated place matching (`text_fuzzy_match`) from country-code resolution in `geocode`, fixing false matches between different cities in the same country (e.g. `"Kyoto, Japan"` vs `"Tokyo, Japan"`), `"North Korea"` vs `"South Korea"`, and generic words matching multi-word ISO official country names.
- `geocode::apply_suggestions` now matches each suggestion contextually to a single fact without coordinates, preventing empty or duplicate UUIDs from colliding or overwriting earlier coordinates.
- `merge::merge_chronicles` now applies `DuplicateStrategy::Skip` deduplication when adding a person not yet in the target chronicle.
- `validate::validate_chronicle` shared-fact drift detection cancels category-matched leftovers before flagging category mismatches, avoiding order-dependent false positives when multiple perspective-phrased events share a date.
- `timeline` text header underline now counts Unicode characters instead of bytes.
- `edit-fact --remove-attach` warns on stderr when no attachment URL matched.

## [0.5.2] - 2026-12-07

### Changed
- Updated `jiff` to 1.1, `ureq` to 3.6 (with `aws-lc-rs` TLS), `uuid` to 1.29, and `assert_cmd` to 2.2.
- Added GitHub Actions CI (`fmt`, `clippy`, `test`, `doc`, `package`, `msrv`, `audit`) and `justfile` (`just check`).

## [0.5.1] - 2026-11-22

### Changed
- Dependency update clearing RUSTSEC advisories.

## [0.5.0] - 2026-09-13

### Added
- Full 249-country ISO 3166-1 coverage via `rust_iso3166` plus native-language alias overlay in `geocode`.
- Validation warnings for `ImplausibleDate`, `EmptyName`, `UnknownVersion`, and `DivergedSharedFact`.
- `validate --strict --gps` fails on GPS mismatches.
- Drift-guarded Claude Code skill (`claude_skill/SKILL.md` + `tests/skill_doc_sync.rs`).

### Changed
- Removed vestigial `pub use url::Url` re-export; bumped `rust-version` to 1.98; added `Cargo.toml` `include` allowlist.
- `search()` results sorted chronologically within person groups.
- Repository moved to GitHub (`theHausdorffMetric/kinsaga`).

### Fixed
- `merge` deduplicates source-internal duplicate facts under `DuplicateStrategy::Skip`.
- `escape_csv` quotes bare `\r`.
- `remove_person` aligns count and strip scopes for self-references.

## [0.4.0] - 2026-07-14

### Added
- Atomic `io::save` (temp file + `sync_all` + rename, preserving permissions).
- Person management (`add-person`, `remove-person`) and `remove-fact`.
- Library-layer GPS validation/suggestion orchestration (`validate_gps`, `suggest_coordinates`, `apply_suggestions`) with timeouts and mock HTTP tests.
- CLI integration test suite (`tests/cli.rs`), stdout/stderr separation, non-zero exit codes on `validate`, `--strict` flag.
- Structured `thiserror` error enums across library modules.

### Fixed
- UTF-8 char-boundary truncation in `truncate_text`.
- Word-boundary country matching preventing short ISO codes from matching unrelated countries.
- `ChronicleDate` `Ord`/`Eq` consistency and `correct_uuids` preserving first occurrence of duplicates.

## [0.2.0] - 2026-01-03

### Added
- Nominatim GPS validation and coordinate suggestions (`validate --gps`, `--suggest`, `--apply`).
- Location and attachment support on facts; CSV, Markdown, and JSON output formats; regex search; chronicle merge; `edit-fact` and `schema` commands.

## [0.1.0] - 2025-12-20

### Added
- Initial family chronicle library and CLI (`list`, `timeline`, `search`, `validate`, `add-fact`).

[Unreleased]: https://github.com/theHausdorffMetric/kinsaga/compare/v0.5.2...HEAD
[0.5.2]: https://github.com/theHausdorffMetric/kinsaga/compare/v0.5.1...v0.5.2
[0.5.1]: https://github.com/theHausdorffMetric/kinsaga/compare/v0.5.0...v0.5.1
[0.5.0]: https://github.com/theHausdorffMetric/kinsaga/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/theHausdorffMetric/kinsaga/compare/v0.2.0...v0.4.0
[0.2.0]: https://github.com/theHausdorffMetric/kinsaga/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/theHausdorffMetric/kinsaga/releases/tag/v0.1.0

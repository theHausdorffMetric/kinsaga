#![cfg(feature = "cli")]
//! CLI integration tests.
//!
//! These exercise the compiled binary end-to-end: exit codes, the
//! stdout/stderr contract (stdout = data, stderr = reports), and
//! mutation roundtrips on temp copies of the sample chronicle.

use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;

const SAMPLE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/examples/sample-chronicle.json"
);

/// Chronicle with a duplicate UUID (error) and an unknown category (warning).
const DUP_UUID: &str = r#"{
  "version": "1.0",
  "categories": [{ "id": "family", "label": "Family" }],
  "persons": [{
    "id": "alice", "name": "Alice",
    "facts": [
      { "id": "a1b2c3d4-e5f6-7890-abcd-ef1234567890", "date": "2020-01-01", "category": "family", "text": "Event 1" },
      { "id": "a1b2c3d4-e5f6-7890-abcd-ef1234567890", "date": "2020-01-02", "category": "family", "text": "Event 2" }
    ]
  }]
}"#;

/// Structurally fine chronicle with a warning-level issue only.
const UNKNOWN_CATEGORY: &str = r#"{
  "version": "1.0",
  "categories": [{ "id": "family", "label": "Family" }],
  "persons": [{
    "id": "alice", "name": "Alice",
    "facts": [
      { "id": "a1b2c3d4-e5f6-7890-abcd-ef1234567890", "date": "2020-01-01", "category": "travel", "text": "Event" }
    ]
  }]
}"#;

fn kinsaga() -> Command {
    let mut cmd = Command::cargo_bin("kinsaga").unwrap();
    cmd.env_remove("KINSAGA_INPUT");
    cmd
}

fn write_temp(json: &str) -> tempfile::NamedTempFile {
    let tmp = tempfile::NamedTempFile::new().unwrap();
    fs::write(tmp.path(), json).unwrap();
    tmp
}

fn temp_copy_of_sample() -> tempfile::NamedTempFile {
    let tmp = tempfile::NamedTempFile::new().unwrap();
    fs::copy(SAMPLE, tmp.path()).unwrap();
    tmp
}

#[test]
fn validate_clean_file_exits_zero_with_empty_stdout() {
    kinsaga()
        .args(["-i", SAMPLE, "validate"])
        .assert()
        .success()
        .stdout(predicate::str::is_empty());
}

#[test]
fn validate_duplicate_uuid_exits_nonzero() {
    let tmp = write_temp(DUP_UUID);
    kinsaga()
        .arg("-i")
        .arg(tmp.path())
        .arg("validate")
        .assert()
        .failure()
        .stderr(predicate::str::contains("Duplicate UUID"));
}

#[test]
fn validate_strict_fails_on_warnings_only() {
    let tmp = write_temp(UNKNOWN_CATEGORY);
    // Warnings alone are fine without --strict...
    kinsaga()
        .arg("-i")
        .arg(tmp.path())
        .arg("validate")
        .assert()
        .success();
    // ...but fail with it
    kinsaga()
        .arg("-i")
        .arg(tmp.path())
        .args(["validate", "--strict"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("--strict"));
}

#[test]
fn validate_correct_stdout_is_pure_json_and_exits_zero() {
    let tmp = write_temp(DUP_UUID);
    let output = kinsaga()
        .arg("-i")
        .arg(tmp.path())
        .args(["validate", "--correct"])
        .output()
        .unwrap();

    // Corrections were applied, so the run counts as resolved
    assert!(output.status.success());

    // stdout must be nothing but the corrected chronicle JSON
    let stdout = String::from_utf8(output.stdout).unwrap();
    let corrected: serde_json::Value =
        serde_json::from_str(&stdout).expect("stdout must be valid JSON");
    assert!(corrected.get("persons").is_some());

    // The corrected JSON must itself validate cleanly
    let fixed = write_temp(&stdout);
    kinsaga()
        .arg("-i")
        .arg(fixed.path())
        .arg("validate")
        .assert()
        .success();
}

#[test]
fn validate_correct_emits_json_even_without_corrections() {
    // Redirect workflows must always yield a complete file
    let output = kinsaga()
        .args(["-i", SAMPLE, "validate", "--correct"])
        .output()
        .unwrap();
    assert!(output.status.success());
    serde_json::from_slice::<serde_json::Value>(&output.stdout)
        .expect("stdout must contain the full chronicle JSON");
}

#[test]
fn validate_correct_in_place_fixes_file() {
    let tmp = write_temp(DUP_UUID);
    kinsaga()
        .arg("-i")
        .arg(tmp.path())
        .args(["validate", "--correct", "--in-place"])
        .assert()
        .success()
        .stdout(predicate::str::is_empty());
    // File on disk is fixed now
    kinsaga()
        .arg("-i")
        .arg(tmp.path())
        .arg("validate")
        .assert()
        .success();
}

#[test]
fn validate_in_place_requires_correct_or_apply() {
    kinsaga()
        .args(["-i", SAMPLE, "validate", "--in-place"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("--in-place requires"));
}

#[test]
fn add_fact_roundtrip_with_quiet_stdout() {
    let tmp = temp_copy_of_sample();
    kinsaga()
        .arg("-i")
        .arg(tmp.path())
        .args([
            "add-fact",
            "alice",
            "-d",
            "2024-01-01",
            "-c",
            "family",
            "-t",
            "Integration test event",
        ])
        .assert()
        .success()
        .stdout(predicate::str::is_empty())
        .stderr(predicate::str::contains("added successfully"));

    let chronicle = kinsaga::load(tmp.path()).unwrap();
    let alice = chronicle.find_person("alice").unwrap();
    assert!(
        alice
            .facts
            .iter()
            .any(|f| f.text == "Integration test event")
    );
}

#[test]
fn add_fact_dry_run_does_not_modify_file() {
    let tmp = temp_copy_of_sample();
    let before = fs::read_to_string(tmp.path()).unwrap();
    kinsaga()
        .arg("-i")
        .arg(tmp.path())
        .args([
            "add-fact",
            "alice",
            "-d",
            "2024-01-01",
            "-c",
            "family",
            "-t",
            "Preview",
            "--dry-run",
        ])
        .assert()
        .success()
        .stderr(predicate::str::contains("Dry run"));
    assert_eq!(fs::read_to_string(tmp.path()).unwrap(), before);
}

#[test]
fn search_json_with_no_results_emits_empty_array() {
    kinsaga()
        .args(["-i", SAMPLE, "search", "zzz-no-match", "-f", "json"])
        .assert()
        .success()
        .stdout(predicate::str::starts_with("[]"));
}

#[test]
fn validate_reports_invalid_attachment_url_instead_of_failing_load() {
    let tmp = write_temp(
        r#"{
        "version": "1.0",
        "categories": [{ "id": "family", "label": "Family" }],
        "persons": [{
            "id": "alice", "name": "Alice",
            "facts": [{
                "id": "a1b2c3d4-e5f6-7890-abcd-ef1234567890",
                "date": "2020-01-01", "category": "family", "text": "Event",
                "attachments": [{ "url": "not a url" }]
            }]
        }]
    }"#,
    );
    kinsaga()
        .arg("-i")
        .arg(tmp.path())
        .arg("validate")
        .assert()
        .success() // warning-level, not an error
        .stderr(predicate::str::contains("invalid URL"));
}

#[test]
fn edit_fact_conflicting_attachment_flags_rejected() {
    let tmp = temp_copy_of_sample();
    kinsaga()
        .arg("-i")
        .arg(tmp.path())
        .args([
            "edit-fact",
            "a7b8c9d0-e1f2-3456-0123-567890123456",
            "--clear-attachments",
            "--add-attach",
            "https://example.com/x.jpg",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("cannot be used with"));
}

#[test]
fn edit_fact_add_attachment_with_type_and_title() {
    let tmp = temp_copy_of_sample();
    kinsaga()
        .arg("-i")
        .arg(tmp.path())
        .args([
            "edit-fact",
            "b8c9d0e1-f2a3-4567-1234-678901234567",
            "--add-attach",
            "file:///photos/house.jpg",
            "--attach-type",
            "image/jpeg",
            "--attach-title",
            "New house",
        ])
        .assert()
        .success();

    let chronicle = kinsaga::load(tmp.path()).unwrap();
    let fact = chronicle
        .persons
        .iter()
        .flat_map(|p| &p.facts)
        .find(|f| f.id == "b8c9d0e1-f2a3-4567-1234-678901234567")
        .unwrap();
    assert_eq!(fact.attachments.len(), 1);
    assert_eq!(fact.attachments[0].url, "file:///photos/house.jpg");
    assert_eq!(
        fact.attachments[0].content_type.as_deref(),
        Some("image/jpeg")
    );
    assert_eq!(fact.attachments[0].title.as_deref(), Some("New house"));
}

#[test]
fn timeline_text_and_json_output() {
    // Text format: person header, year grouping, fact text on stdout
    kinsaga()
        .args(["-i", SAMPLE, "timeline", "alice"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Alice"))
        .stdout(predicate::str::contains("1990"))
        .stdout(predicate::str::contains("Born in Springfield"));

    // JSON format: a parseable array with one object per fact
    let output = kinsaga()
        .args(["-i", SAMPLE, "timeline", "alice", "-f", "json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let facts: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let arr = facts.as_array().expect("timeline JSON must be an array");
    assert_eq!(arr.len(), 9, "alice has 9 facts in the sample");
    assert!(arr[0].get("date").is_some());

    // Unknown person is an error
    kinsaga()
        .args(["-i", SAMPLE, "timeline", "nobody"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("not found"));
}

#[test]
fn search_invalid_regex_reports_error() {
    kinsaga()
        .args(["-i", SAMPLE, "search", "[invalid", "--regex"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("Invalid regex"));
}

#[test]
fn search_csv_with_no_results_emits_header() {
    kinsaga()
        .args(["-i", SAMPLE, "search", "zzz-no-match", "-f", "csv"])
        .assert()
        .success()
        .stdout(predicate::str::starts_with(
            "person_id,person_name,date,category,text,location,attachments",
        ));
}

#[test]
fn list_csv_outputs_header_and_rows() {
    kinsaga()
        .args(["-i", SAMPLE, "list", "-f", "csv"])
        .assert()
        .success()
        .stdout(predicate::str::starts_with("id,name,facts"))
        .stdout(predicate::str::contains("alice"));
}

#[test]
fn merge_dry_run_reports_on_stderr_only() {
    let target = temp_copy_of_sample();
    let source = temp_copy_of_sample();
    kinsaga()
        .arg("-i")
        .arg(target.path())
        .arg("merge")
        .arg(source.path())
        .arg("--dry-run")
        .assert()
        .success()
        .stdout(predicate::str::is_empty())
        .stderr(predicate::str::contains("Dry run"));
}

#[test]
fn add_person_roundtrip() {
    let tmp = temp_copy_of_sample();
    kinsaga()
        .arg("-i")
        .arg(tmp.path())
        .args(["add-person", "carol", "--name", "Carol White"])
        .assert()
        .success()
        .stdout(predicate::str::is_empty());

    let chronicle = kinsaga::load(tmp.path()).unwrap();
    assert_eq!(chronicle.find_person("carol").unwrap().name, "Carol White");

    // A duplicate ID is rejected
    kinsaga()
        .arg("-i")
        .arg(tmp.path())
        .args(["add-person", "carol", "--name", "Another Carol"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("already exists"));

    // An invalid ID is rejected
    kinsaga()
        .arg("-i")
        .arg(tmp.path())
        .args(["add-person", "Dave", "--name", "Dave"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("Invalid person ID"));
}

#[test]
fn remove_fact_roundtrip() {
    let tmp = temp_copy_of_sample();
    let uuid = "b8c9d0e1-f2a3-4567-1234-678901234567";
    kinsaga()
        .arg("-i")
        .arg(tmp.path())
        .args(["remove-fact", uuid])
        .assert()
        .success();

    let chronicle = kinsaga::load(tmp.path()).unwrap();
    assert!(
        !chronicle
            .persons
            .iter()
            .flat_map(|p| &p.facts)
            .any(|f| f.id == uuid)
    );
}

#[test]
fn remove_person_requires_force_when_referenced() {
    let tmp = temp_copy_of_sample();

    // bob is referenced by alice's facts ('with'), so removal is refused
    kinsaga()
        .arg("-i")
        .arg(tmp.path())
        .args(["remove-person", "bob"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("--force"));

    // With --force the person goes away and references are stripped
    kinsaga()
        .arg("-i")
        .arg(tmp.path())
        .args(["remove-person", "bob", "--force"])
        .assert()
        .success()
        .stderr(predicate::str::contains("reference(s) stripped"));

    let chronicle = kinsaga::load(tmp.path()).unwrap();
    assert!(chronicle.find_person("bob").is_none());
    let stale_refs = chronicle
        .persons
        .iter()
        .flat_map(|p| &p.facts)
        .filter_map(|f| f.with.as_ref())
        .flatten()
        .filter(|id| *id == "bob")
        .count();
    assert_eq!(stale_refs, 0, "no dangling 'with' references remain");
}

#[test]
fn schema_outputs_valid_json() {
    let output = kinsaga().arg("schema").output().unwrap();
    assert!(output.status.success());
    serde_json::from_slice::<serde_json::Value>(&output.stdout).expect("schema must be valid JSON");
}

#[test]
fn missing_input_shows_helpful_error() {
    // Run from a temp dir so a developer's local .env can't interfere
    kinsaga()
        .current_dir(std::env::temp_dir())
        .arg("list")
        .assert()
        .failure()
        .stderr(predicate::str::contains("No chronicle file specified"));
}

#[test]
fn timeline_filters_shared_csv_and_md() {
    // --include-shared surfaces bob's fact referencing alice or vice versa
    // alice has "Mountain retreat with friends" with bob; bob does not own it
    kinsaga()
        .args(["-i", SAMPLE, "timeline", "bob", "--include-shared"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Mountain retreat with friends"))
        .stdout(predicate::str::contains("Alice Smith"));

    // Year range and category filter
    let output = kinsaga()
        .args([
            "-i", SAMPLE, "timeline", "alice", "-c", "travel", "--from", "2020", "--to", "2025",
            "-f", "csv",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    let csv = String::from_utf8(output.stdout).unwrap();
    assert!(csv.starts_with("date,category,text,with,shared_from,location,attachments"));
    assert!(csv.contains("Mountain retreat with friends"));
    assert!(!csv.contains("Trip to Japan"));

    // Markdown output
    kinsaga()
        .args(["-i", SAMPLE, "timeline", "alice", "-f", "md"])
        .assert()
        .success()
        .stdout(predicate::str::contains("## Alice Smith - Timeline"))
        .stdout(predicate::str::contains(
            "| Date | Category | Event | With | Location | Attachments | Shared From |",
        ));
}

#[test]
fn edit_fact_partial_location_with_dry_run_and_missing_uuid() {
    let tmp = temp_copy_of_sample();
    let japan_uuid = "a7b8c9d0-e1f2-3456-0123-567890123456";

    // Missing UUID with --place must report FactNotFound, not missing --country
    kinsaga()
        .arg("-i")
        .arg(tmp.path())
        .args(["edit-fact", "nonexistent-uuid", "--place", "Lyon"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("not found"));

    // Dry-run does not modify the file
    let before = fs::read_to_string(tmp.path()).unwrap();
    kinsaga()
        .arg("-i")
        .arg(tmp.path())
        .args(["edit-fact", japan_uuid, "--place", "Kyoto", "--dry-run"])
        .assert()
        .success()
        .stderr(predicate::str::contains("Dry run"));
    assert_eq!(fs::read_to_string(tmp.path()).unwrap(), before);

    // Partial location patch preserves existing country and coordinates; --clear-with drops 'with'
    kinsaga()
        .arg("-i")
        .arg(tmp.path())
        .args(["edit-fact", japan_uuid, "--place", "Kyoto", "--clear-with"])
        .assert()
        .success();

    let chronicle = kinsaga::load(tmp.path()).unwrap();
    let fact = chronicle
        .find_person("alice")
        .unwrap()
        .facts
        .iter()
        .find(|f| f.id == japan_uuid)
        .unwrap();
    let loc = fact.location.as_ref().unwrap();
    assert_eq!(loc.country, "Japan");
    assert_eq!(loc.place.as_deref(), Some("Kyoto"));
    assert!(loc.coordinates.is_some());
    assert!(fact.with.is_none());
}

#[test]
fn merge_writes_new_person_dedups_and_handles_conflicts() {
    let target = temp_copy_of_sample();
    let source = write_temp(
        r#"{
        "version": "1.0",
        "categories": [
            { "id": "family", "label": "Family Updated" },
            { "id": "work", "label": "Work" }
        ],
        "persons": [{
            "id": "carol",
            "name": "Carol White",
            "facts": [
                { "id": "11111111-1111-4111-8111-111111111111", "date": "2023", "category": "work", "text": "Joined lab" },
                { "id": "22222222-2222-4222-8222-222222222222", "date": "2023", "category": "work", "text": "Joined lab" }
            ]
        }]
    }"#,
    );

    // Conflict strategy fail rejects differing category label without modifying target
    kinsaga()
        .arg("-i")
        .arg(target.path())
        .arg("merge")
        .arg(source.path())
        .args(["--on-conflict", "fail"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("Category conflict"));

    // Overwrite succeeds, adds carol with internal duplicate skipped
    kinsaga()
        .arg("-i")
        .arg(target.path())
        .arg("merge")
        .arg(source.path())
        .args(["--on-conflict", "overwrite"])
        .assert()
        .success()
        .stdout(predicate::str::is_empty());

    let merged = kinsaga::load(target.path()).unwrap();
    assert_eq!(
        merged.find_category("family").unwrap().label,
        "Family Updated"
    );
    assert!(merged.find_category("work").is_some());
    let carol = merged.find_person("carol").unwrap();
    assert_eq!(
        carol.facts.len(),
        1,
        "duplicate fact within new person skipped"
    );
}

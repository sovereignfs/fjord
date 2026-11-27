// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! End-to-end tests for the `fjord` binary: exit codes, golden output, and
//! `--json` against the published schema.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

fn golden() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn schema() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schema/verify.schema.json")
}

/// Run the binary against a fixture.
fn fjord(fixture: &str, arguments: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_fjord"));
    command
        .arg("-C")
        .arg(fixtures().join(fixture))
        .args(arguments)
        // Deterministic output: no escape codes regardless of where the
        // test runs.
        .env("NO_COLOR", "1");
    match command.output() {
        Ok(output) => output,
        Err(err) => panic!("could not run the fjord binary: {err}"),
    }
}

fn stdout_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn code_of(output: &Output) -> i32 {
    match output.status.code() {
        Some(code) => code,
        None => panic!("fjord was killed by a signal"),
    }
}

// --- Exit codes ----------------------------------------------------------

#[test]
fn a_conforming_repository_exits_zero() {
    let output = fjord("conforming", &["verify"]);
    assert_eq!(code_of(&output), 0, "stdout: {}", stdout_of(&output));
}

#[test]
fn an_error_exits_one() {
    assert_eq!(code_of(&fjord("broken/E201", &["verify"])), 1);
}

#[test]
fn a_warning_alone_exits_zero_unless_strict() {
    assert_eq!(code_of(&fjord("broken/W601", &["verify"])), 0);
    assert_eq!(code_of(&fjord("broken/W601", &["verify", "--strict"])), 1);
}

#[test]
fn quiet_prints_only_errors() {
    let output = fjord("broken/E201", &["verify", "--quiet"]);
    let stdout = stdout_of(&output);
    assert_eq!(stdout.lines().count(), 1, "stdout was: {stdout}");
    assert!(stdout.contains("E201"));
    assert!(stdout.contains("Private/notes.md"));
}

// --- Golden output -------------------------------------------------------

/// Snapshot the human-readable report, so a formatting change is a
/// deliberate act rather than a surprise.
///
/// Run with `FJORD_UPDATE_GOLDEN=1` to rewrite the expectations, then read
/// the diff before committing it.
fn assert_golden(name: &str, actual: &str) {
    let path = golden().join(format!("{name}.txt"));

    if std::env::var_os("FJORD_UPDATE_GOLDEN").is_some() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        std::fs::write(&path, actual).expect("write golden file");
        return;
    }

    let expected = match std::fs::read_to_string(&path) {
        Ok(expected) => expected,
        Err(err) => panic!(
            "missing golden file {}: {err}\n\
             Run with FJORD_UPDATE_GOLDEN=1 to create it. Actual output was:\n{actual}",
            path.display()
        ),
    };

    assert_eq!(
        actual,
        expected,
        "\n{} is out of date. Re-run with FJORD_UPDATE_GOLDEN=1 if the change is intended.\n",
        path.display()
    );
}

#[test]
fn golden_conforming() {
    assert_golden("conforming", &stdout_of(&fjord("conforming", &["verify"])));
}

#[test]
fn golden_plaintext_in_encrypted_vault() {
    assert_golden("E201", &stdout_of(&fjord("broken/E201", &["verify"])));
}

/// A repository that conforms but has something to say. The mark must be
/// `⚠`, not `✗`: this exits 0.
#[test]
fn golden_warning_only() {
    assert_golden("W601", &stdout_of(&fjord("broken/W601", &["verify"])));
}

#[test]
fn golden_unsupported_version() {
    assert_golden("E103", &stdout_of(&fjord("broken/E103", &["verify"])));
}

// --- Version 2: read, not yet written ------------------------------------

#[test]
fn golden_version_2_journal() {
    assert_golden(
        "v2-journal",
        &stdout_of(&fjord("v2/conforming/journal", &["verify"])),
    );
}

#[test]
fn golden_version_2_plaintext_in_an_encrypted_repository() {
    assert_golden("v2-E201", &stdout_of(&fjord("v2/broken/E201", &["verify"])));
}

#[test]
fn a_version_2_report_describes_the_repository_and_no_vaults() {
    let output = fjord("v2/conforming/site", &["verify", "--json"]);
    assert_eq!(code_of(&output), 0, "stdout: {}", stdout_of(&output));
    let document: Value = serde_json::from_str(&stdout_of(&output)).expect("JSON");
    assert_eq!(document["formatVersion"], Value::from(2));
    assert_eq!(document["conforms"], Value::Bool(true));
    assert_eq!(document["readOnly"], Value::Bool(true));
    assert_eq!(document["vaults"], serde_json::json!([]));
    assert_eq!(
        document["repository"],
        serde_json::json!({
            "encrypted": false,
            "fileNaming": null,
            "content": "src/content",
            "docs": 1,
            "files": 0,
        })
    );
}

#[test]
fn a_version_1_report_has_no_repository_object() {
    let output = fjord("conforming", &["verify", "--json"]);
    let document: Value = serde_json::from_str(&stdout_of(&output)).expect("JSON");
    assert!(document.get("repository").is_none());
}

#[test]
fn a_vault_cannot_be_asked_for_in_a_version_2_repository() {
    let output = fjord("v2/conforming/drive", &["verify", "--vault", "Notes"]);
    assert_eq!(code_of(&output), 2);
    assert!(String::from_utf8_lossy(&output.stderr).contains("no vaults"));
}

/// Spec §10.1 and invariant 4: every command that writes refuses a repository newer than this build reads, and a command
/// that has not moved to version 2 refuses a version 2 one; each leaves it as it was. The copy keeps a vault, as a
/// repository half moved would: without one, most of these commands would find nothing to write to and the check would
/// not be tested.
#[test]
fn nothing_writes_to_a_repository_this_build_does_not_write() {
    let recipient = "age1ql3z7hjy54pw3hyww5ayyfg7zqgvc7w3j2elw8zmrj2kg5sfn9aqmcac8p";
    let other = "age1zvkyg2lqzraa2lnjvqej32nkuu0ues2s82hzrye869xeexvn73equnujwj";
    for (version, said_why) in [
        (2, "reads but does not write yet"),
        (3, "made by a newer version of Fjord"),
    ] {
        let copy = tempfile::tempdir().expect("temporary directory");
        let root = copy.path();
        copy_tree(&fixtures().join("v2/conforming/drive"), root);
        let manifest = std::fs::read_to_string(root.join("fjord.json")).expect("read");
        std::fs::write(
            root.join("fjord.json"),
            manifest.replace("\"fjord\": 2", &format!("\"fjord\": {version}")),
        )
        .expect("write");
        let vault = root.join("Stray");
        std::fs::create_dir_all(&vault).expect("create");
        std::fs::write(
            vault.join("fjord.vault.json"),
            r#"{"fjord":1,"id":"01jagc4k7psd5vnz8qmt3yxb4k","name":"Stray","createdAt":"2026-11-27T09:34:00Z",
"encryption":{"tool":"age","recipients":"recipients.txt","suffix":".age","container":"none","armor":false},
"fileNaming":"plain"}"#,
        )
        .expect("write");
        std::fs::write(vault.join("recipients.txt"), format!("{recipient}\n")).expect("write");
        std::fs::write(vault.join("plain.md"), "in the clear\n").expect("write");
        std::fs::copy(
            fixtures().join("v2/conforming/encrypted-drive/scan.pdf.age"),
            vault.join("scan.pdf.age"),
        )
        .expect("copy");
        let into_vault = vault.join("out.pdf").to_string_lossy().into_owned();
        let into_drive = root.join("Notes/out.pdf").to_string_lossy().into_owned();
        let before = digest(root);

        // Whether the command works in a version 2 repository.
        const MOVED: bool = true;
        const NOT_YET: bool = false;
        for (arguments, moved) in [
            (&["verify", "--fix"][..], NOT_YET),
            (&["new", "Notes/idea.md"], MOVED),
            (&["sync"], NOT_YET),
            (&["rekey", "Stray"], NOT_YET),
            (&["vault", "add", "Extra"], NOT_YET),
            (&["import", "elsewhere", "Stray"], NOT_YET),
            (&["open", "Stray/scan.pdf.age"], MOVED),
            (&["encrypt", "Stray/plain.md"], MOVED),
            (&["encrypt", "Stray"], MOVED),
            (&["decrypt", "Stray"], MOVED),
            (
                &["decrypt", "Stray/scan.pdf.age", "--out", &into_vault],
                MOVED,
            ),
            (
                &["decrypt", "Stray/scan.pdf.age", "--out", &into_drive],
                MOVED,
            ),
            (&["key", "add", other, "--vault", "Stray"], NOT_YET),
            (&["key", "remove", recipient, "--vault", "Stray"], NOT_YET),
        ] {
            if moved && version == 2 {
                continue;
            }
            let output = Command::new(env!("CARGO_BIN_EXE_fjord"))
                .arg("-C")
                .arg(root)
                .arg("--no-input")
                .args(arguments)
                .env("NO_COLOR", "1")
                .env("FJORD_CONFIG_DIR", root.join("no-config"))
                .output()
                .expect("run fjord");
            let said = String::from_utf8_lossy(&output.stderr);
            assert_eq!(
                digest(root),
                before,
                "version {version} {arguments:?} changed the repository: {said}"
            );
            assert_eq!(
                code_of(&output),
                2,
                "version {version} {arguments:?}: {said}"
            );
            // `decrypt --out` into the vault is refused first, for the plaintext it would leave there (invariant 1).
            if !arguments.contains(&into_vault.as_str()) {
                assert!(
                    said.contains(said_why),
                    "version {version} {arguments:?}: {said}"
                );
            }
        }
    }
}

fn copy_tree(from: &Path, to: &Path) {
    for entry in std::fs::read_dir(from).expect("read_dir") {
        let entry = entry.expect("entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("type").is_dir() {
            std::fs::create_dir_all(&target).expect("create");
            copy_tree(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), &target).expect("copy");
        }
    }
}

/// Every file of a directory and its bytes, in order.
fn digest(root: &Path) -> Vec<(String, Vec<u8>)> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).expect("read_dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let bytes = std::fs::read(&path).expect("read");
                found.push((path.to_string_lossy().into_owned(), bytes));
            }
        }
    }
    found.sort();
    found
}

// --- The JSON contract ---------------------------------------------------

#[test]
fn json_output_matches_the_published_schema() {
    // Every fixture, so that each branch of the output shape — a null
    // formatVersion, an empty vault list, a diagnostic with no path — is
    // covered by the contract rather than only the happy path.
    let mut checked = 0;
    for fixture in fixture_names() {
        let output = fjord(&fixture, &["verify", "--json"]);
        let stdout = stdout_of(&output);
        let document: Value = match serde_json::from_str(&stdout) {
            Ok(document) => document,
            Err(err) => panic!("{fixture}: --json output is not JSON: {err}\n{stdout}"),
        };

        let mut problems = Vec::new();
        validate(&document, &load_schema(), "$", &mut problems);
        assert!(
            problems.is_empty(),
            "{fixture}: --json output does not match the schema:\n  {}",
            problems.join("\n  ")
        );
        checked += 1;
    }
    assert!(checked > 25, "only {checked} fixtures were checked");
}

#[test]
fn json_reports_the_code_and_its_path() {
    let output = fjord("broken/E201", &["verify", "--json"]);
    let document: Value = serde_json::from_str(&stdout_of(&output)).expect("JSON");

    assert_eq!(document["conforms"], Value::Bool(false));
    assert_eq!(document["counts"]["errors"], Value::from(1));
    assert_eq!(document["counts"]["warnings"], Value::from(0));

    let diagnostics = document["diagnostics"].as_array().expect("diagnostics");
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0]["code"], Value::from("E201"));
    assert_eq!(diagnostics[0]["severity"], Value::from("error"));
    assert_eq!(diagnostics[0]["path"], Value::from("Private/notes.md"));
}

#[test]
fn json_marks_a_newer_repository_read_only() {
    let output = fjord("broken/E103", &["verify", "--json"]);
    let document: Value = serde_json::from_str(&stdout_of(&output)).expect("JSON");
    assert_eq!(document["readOnly"], Value::Bool(true));
    assert_eq!(document["formatVersion"], Value::from(3));
}

#[test]
fn json_handles_a_repository_with_no_manifest() {
    let output = fjord("broken/E101", &["verify", "--json"]);
    let document: Value = serde_json::from_str(&stdout_of(&output)).expect("JSON");
    assert_eq!(document["formatVersion"], Value::Null);
    assert_eq!(document["vaults"].as_array().map(Vec::len), Some(0));
    let diagnostics = document["diagnostics"].as_array().expect("diagnostics");
    assert_eq!(diagnostics[0]["code"], Value::from("E101"));
    // A repository-wide finding carries no path.
    assert_eq!(diagnostics[0]["path"], Value::Null);
}

fn fixture_names() -> Vec<String> {
    let mut names = vec!["conforming".to_string()];
    let broken = fixtures().join("broken");
    let mut found: Vec<String> = std::fs::read_dir(&broken)
        .expect("broken fixtures")
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_dir())
        .map(|entry| format!("broken/{}", entry.file_name().to_string_lossy()))
        .collect();
    found.sort();
    names.append(&mut found);
    // Version 2, whose report adds `repository` (and no vaults).
    for group in ["v2/conforming", "v2/broken"] {
        let mut found: Vec<String> = std::fs::read_dir(fixtures().join(group))
            .expect("version 2 fixtures")
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.path().is_dir())
            .map(|entry| format!("{group}/{}", entry.file_name().to_string_lossy()))
            .collect();
        found.sort();
        names.append(&mut found);
    }
    names
}

fn load_schema() -> Value {
    let text = std::fs::read_to_string(schema()).expect("read schema/verify.schema.json");
    serde_json::from_str(&text).expect("schema is valid JSON")
}

/// A deliberately small JSON Schema checker.
///
/// It covers the keywords this schema actually uses — `type`, `required`,
/// `properties`, `additionalProperties: false`, `items`, `enum` and
/// `minimum` — which is enough to catch the drift that matters: a renamed
/// field, a changed type, a field added to the output but not to the
/// contract. It is **not** a conforming Draft 2020-12 validator; `pattern`
/// in particular is not checked, since that would mean a regex dependency.
/// Swapping in a real validator is a CI task, not a reason to leave the
/// output unchecked.
fn validate(value: &Value, schema: &Value, path: &str, problems: &mut Vec<String>) {
    if let Some(expected) = schema.get("type") {
        let actual = type_name(value);
        let permitted: Vec<&str> = match expected {
            Value::String(name) => vec![name.as_str()],
            Value::Array(names) => names.iter().filter_map(Value::as_str).collect(),
            _ => Vec::new(),
        };
        if !permitted.is_empty() && !permitted.contains(&actual) {
            problems.push(format!(
                "{path}: expected type {permitted:?}, found {actual}"
            ));
            return;
        }
    }

    if let Some(allowed) = schema.get("enum").and_then(Value::as_array) {
        if !allowed.contains(value) {
            problems.push(format!("{path}: {value} is not one of {allowed:?}"));
        }
    }

    if let (Some(minimum), Some(number)) = (
        schema.get("minimum").and_then(Value::as_f64),
        value.as_f64(),
    ) {
        if number < minimum {
            problems.push(format!("{path}: {number} is below the minimum {minimum}"));
        }
    }

    if let Some(object) = value.as_object() {
        if let Some(required) = schema.get("required").and_then(Value::as_array) {
            for key in required.iter().filter_map(Value::as_str) {
                if !object.contains_key(key) {
                    problems.push(format!("{path}: required field `{key}` is missing"));
                }
            }
        }

        let properties = schema.get("properties").and_then(Value::as_object);
        let closed = schema.get("additionalProperties") == Some(&Value::Bool(false));

        for (key, member) in object {
            match properties.and_then(|properties| properties.get(key)) {
                Some(subschema) => validate(member, subschema, &format!("{path}.{key}"), problems),
                None if closed => problems.push(format!(
                    "{path}.{key}: present in the output but not in the schema"
                )),
                None => {}
            }
        }
    }

    if let Some(array) = value.as_array() {
        if let Some(items) = schema.get("items") {
            for (index, member) in array.iter().enumerate() {
                validate(member, items, &format!("{path}[{index}]"), problems);
            }
        }
    }
}

fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(number) => {
            if number.is_i64() || number.is_u64() {
                "integer"
            } else {
                "number"
            }
        }
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

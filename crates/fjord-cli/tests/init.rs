// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! End-to-end tests for `fjord init`.
//!
//! The acceptance criterion is one line — `fjord init x && cd x && fjord verify` exits 0, for each kind and each choice —
//! and the first test is exactly that. The rest guard the things a scaffolder gets wrong: writing over someone's files,
//! producing a repository git will not commit, and losing or exposing the key an encrypted one is made for.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Run the binary, with a git identity supplied through the environment so
/// the commit works on a machine — or a CI runner — with no global config.
fn fjord(arguments: &[&str]) -> Output {
    command(&config(), arguments)
        .output()
        .expect("run the fjord binary")
}

/// A configuration directory of this test process's own, so that no test reads or writes the machine's identity.
fn config() -> PathBuf {
    static CONFIG: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    CONFIG.get_or_init(temp).path().join("config")
}

fn command(config: &Path, arguments: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_fjord"));
    command
        .args(arguments)
        .env("NO_COLOR", "1")
        .env("GIT_AUTHOR_NAME", "Fjord Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
        .env("GIT_COMMITTER_NAME", "Fjord Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
        // An identity in the ambient environment must not change what a
        // test does.
        .env("FJORD_CONFIG_DIR", config)
        .env_remove("FJORD_IDENTITY");
    command
}

fn code_of(output: &Output) -> i32 {
    match output.status.code() {
        Some(code) => code,
        None => panic!("fjord was killed by a signal"),
    }
}

fn stdout_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn stderr_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

fn temp() -> tempfile::TempDir {
    match tempfile::tempdir() {
        Ok(temp) => temp,
        Err(err) => panic!("temporary directory: {err}"),
    }
}

/// Every file in a directory, repository-relative, sorted, `.git` excluded.
fn files_in(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    collect(root, root, &mut found);
    found.sort();
    found
}

fn collect(root: &Path, directory: &Path, out: &mut Vec<String>) {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(err) => panic!("read {}: {err}", directory.display()),
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(err) => panic!("{err}"),
        };
        let path = entry.path();
        if entry.file_name() == ".git" {
            continue;
        }
        if path.is_dir() {
            collect(root, &path, out);
        } else {
            let relative = match path.strip_prefix(root) {
                Ok(relative) => relative,
                Err(err) => panic!("{err}"),
            };
            out.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

// --- The acceptance criterion --------------------------------------------

/// `fjord init x && cd x && fjord verify` exits 0, for each kind and each choice (ROADMAP P24).
#[test]
fn every_kind_and_choice_makes_a_repository_that_verifies() {
    for (arguments, kind, encrypted) in [
        (&[][..], "drive", false),
        (&["--no-encrypt"], "drive", false),
        (&["--encrypt"], "drive", true),
        (&["--kind", "journal"], "journal", true),
        (&["--kind", "journal", "--no-encrypt"], "journal", false),
        (&["--kind", "ssg", "--engine", "astro"], "ssg", false),
        (&["--kind", "ssg", "--engine", "jekyll"], "ssg", false),
    ] {
        let temp = temp();
        let target = temp.path().join("x");
        let root = target.to_string_lossy().into_owned();
        let mut all = vec!["--no-input", "init", root.as_str()];
        all.extend_from_slice(arguments);
        let init = fjord(&all);
        assert_eq!(code_of(&init), 0, "{arguments:?}: {}", stderr_of(&init));

        let verify = fjord(&["-C", &root, "verify", "--strict", "--json"]);
        assert_eq!(code_of(&verify), 0, "{arguments:?}: {}", stdout_of(&verify));
        let report: Value = serde_json::from_str(&stdout_of(&verify)).expect("JSON");
        assert_eq!(report["formatVersion"], 2, "{arguments:?}");
        assert_eq!(report["repositoryKind"], kind, "{arguments:?}");
        assert_eq!(
            report["repository"]["encrypted"], encrypted,
            "{arguments:?}"
        );
        assert_eq!(git(&target, &["rev-list", "--count", "HEAD"]), "1");
        let mut tracked: Vec<String> = git(&target, &["ls-files"])
            .lines()
            .map(String::from)
            .collect();
        tracked.sort();
        assert_eq!(
            tracked,
            files_in(&target),
            "{arguments:?}: a file was left out of the first commit"
        );
    }
}

#[test]
fn a_new_drive_has_a_document_and_an_encrypted_one_has_only_the_four_files() {
    let temp = temp();
    let plain = temp.path().join("plain");
    assert_eq!(code_of(&fjord(&["init", &plain.to_string_lossy()])), 0);
    assert_eq!(
        files_in(&plain),
        [
            ".gitattributes",
            ".gitignore",
            "README.md",
            "fjord.json",
            "welcome.md"
        ]
    );
    let encrypted = temp.path().join("encrypted");
    assert_eq!(
        code_of(&fjord(&["init", &encrypted.to_string_lossy(), "--encrypt"])),
        0
    );
    assert_eq!(
        files_in(&encrypted),
        [".gitattributes", ".gitignore", "README.md", "fjord.json"]
    );
}

// --- The key ---------------------------------------------------------------

fn recipient_in(root: &Path) -> String {
    manifest_of(root)["encryption"]["recipient"]
        .as_str()
        .expect("a recipient")
        .to_string()
}

fn run_with(config: &Path, arguments: &[&str]) -> Output {
    command(config, arguments).output().expect("run fjord")
}

#[test]
fn an_encrypted_repository_with_no_identity_gets_one_and_is_told_to_keep_it() {
    let temp = temp();
    let config = temp.path().join("config");
    let target = temp.path().join("x");
    let output = run_with(
        &config,
        &["--no-input", "init", &target.to_string_lossy(), "--encrypt"],
    );
    assert_eq!(code_of(&output), 0, "{}", stderr_of(&output));
    let said = stdout_of(&output);
    assert!(said.contains("Back up the identity file"), "{said}");
    assert!(said.contains("README.md is not encrypted"), "{said}");
    assert!(!said.contains("AGE-SECRET-KEY"), "{said}");

    let identity = std::fs::read_to_string(config.join("identity.txt")).expect("an identity");
    assert!(identity.contains(&format!("# public key: {}", recipient_in(&target))));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(config.join("identity.txt"))
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");
    }
    // And what it makes can be written to.
    let made = run_with(
        &config,
        &["-C", &target.to_string_lossy(), "new", "a", "--no-edit"],
    );
    assert_eq!(code_of(&made), 0, "{}", stderr_of(&made));
}

#[test]
fn an_identity_that_is_there_is_used_and_never_replaced() {
    let temp = temp();
    let config = temp.path().join("config");
    let first = temp.path().join("first");
    let second = temp.path().join("second");
    assert_eq!(
        code_of(&run_with(
            &config,
            &["init", &first.to_string_lossy(), "--encrypt"]
        )),
        0
    );
    let identity = std::fs::read(config.join("identity.txt")).expect("identity");
    let output = run_with(
        &config,
        &["init", &second.to_string_lossy(), "--kind", "journal"],
    );
    assert_eq!(code_of(&output), 0, "{}", stderr_of(&output));
    assert_eq!(
        std::fs::read(config.join("identity.txt")).expect("identity"),
        identity
    );
    assert_eq!(recipient_in(&first), recipient_in(&second));
    assert!(!stdout_of(&output).contains("made now"));
}

#[test]
fn an_identity_can_be_named_or_arrive_on_stdin() {
    use std::io::Write;
    use std::process::Stdio;
    let temp = temp();
    let config = temp.path().join("config");
    let key = temp.path().join("mine.txt");
    let made = run_with(
        &config,
        &["key", "new", "--json", "--out", &key.to_string_lossy()],
    );
    assert_eq!(code_of(&made), 0, "{}", stderr_of(&made));
    let recipient = serde_json::from_str::<Value>(&stdout_of(&made)).expect("JSON")["recipient"]
        .as_str()
        .expect("recipient")
        .to_string();

    let named = temp.path().join("named");
    let output = run_with(
        &config,
        &[
            "init",
            &named.to_string_lossy(),
            "--encrypt",
            "--identity",
            &key.to_string_lossy(),
        ],
    );
    assert_eq!(code_of(&output), 0, "{}", stderr_of(&output));
    assert_eq!(recipient_in(&named), recipient);

    let piped = temp.path().join("piped");
    let mut child = command(
        &config,
        &[
            "--identity",
            "-",
            "init",
            &piped.to_string_lossy(),
            "--encrypt",
        ],
    )
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .spawn()
    .expect("spawn");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(&std::fs::read(&key).expect("read"))
        .expect("write");
    let output = child.wait_with_output().expect("run");
    assert_eq!(code_of(&output), 0, "{}", stderr_of(&output));
    assert_eq!(recipient_in(&piped), recipient);
    assert!(
        !config.join("identity.txt").exists(),
        "an identity was made though one was given"
    );
}

#[test]
fn nothing_is_written_without_a_key_that_can_be_used() {
    let temp = temp();
    let target = temp.path().join("x");
    let root = target.to_string_lossy().into_owned();
    let refused = |config: &Path, arguments: &[&str], said: &str| {
        let mut all = vec!["--no-input", "init", root.as_str(), "--encrypt"];
        all.extend_from_slice(arguments);
        let output = run_with(config, &all);
        assert_eq!(code_of(&output), 2, "{said}: {}", stderr_of(&output));
        assert!(stderr_of(&output).contains(said), "{}", stderr_of(&output));
        assert!(!target.exists(), "{said}: something was written");
    };
    let config = temp.path().join("config");
    refused(
        &config,
        &["--identity", "/nonexistent/identity.txt"],
        "fjord key new",
    );
    // An identity inside the repository it would decrypt, or inside another (spec §11.3).
    refused(&target.join("keys"), &[], "never stored");
    let other = temp.path().join("other");
    assert_eq!(
        code_of(&run_with(&config, &["init", &other.to_string_lossy()])),
        0
    );
    refused(&other.join("keys"), &[], "never stored");
    assert!(!other.join("keys").exists());
    let junk = temp.path().join("junk.txt");
    std::fs::write(&junk, "not a key\n").expect("write");
    refused(
        &config,
        &["--identity", &junk.to_string_lossy()],
        "holds no age key",
    );
}

#[test]
fn a_plaintext_repository_needs_no_identity() {
    let temp = temp();
    let config = temp.path().join("config");
    let target = temp.path().join("x");
    let output = command(&config, &["init", &target.to_string_lossy()])
        .env("FJORD_IDENTITY", "/nonexistent/identity.txt")
        .output()
        .expect("run");
    assert_eq!(code_of(&output), 0, "{}", stderr_of(&output));
    assert!(!config.exists());
}

#[test]
fn flags_that_do_not_belong_are_refused_and_nothing_is_written() {
    let temp = temp();
    let target = temp.path().join("x");
    for (arguments, said) in [
        (
            &["--kind", "ssg", "--engine", "astro", "--encrypt"][..],
            "never encrypted",
        ),
        (
            &["--kind", "ssg", "--engine", "astro", "--no-encrypt"],
            "never encrypted",
        ),
        (&["--encrypt", "--no-encrypt"], "cannot be used with"),
        (
            &["--kind", "journal", "--engine", "astro"],
            "--engine is for",
        ),
        (&["--content", "notes"], "--adopt"),
        (&["--encrypt-existing"], "--adopt"),
        (&["--vault", "notes"], "--content"),
        (&["--kind", "ssg"], "--engine"),
    ] {
        let root = target.to_string_lossy().into_owned();
        let mut all = vec!["--no-input", "init", root.as_str()];
        all.extend_from_slice(arguments);
        let output = fjord(&all);
        assert_eq!(code_of(&output), 2, "{arguments:?}: {}", stderr_of(&output));
        assert!(
            stderr_of(&output).contains(said),
            "{arguments:?}: {}",
            stderr_of(&output)
        );
        assert!(!target.exists(), "{arguments:?}");
    }
}

// --- Git -----------------------------------------------------------------

#[test]
fn git_is_initialised_on_main() {
    let temp = temp();
    let target = temp.path().join("x");
    assert_eq!(code_of(&fjord(&["init", &target.to_string_lossy()])), 0);
    assert_eq!(git(&target, &["rev-parse", "--abbrev-ref", "HEAD"]), "main");
}

#[test]
fn no_git_skips_the_repository_entirely() {
    let temp = temp();
    let target = temp.path().join("x");
    assert_eq!(
        code_of(&fjord(&["init", &target.to_string_lossy(), "--no-git"])),
        0
    );
    assert!(!target.join(".git").exists());
    // The repository is still conforming without git.
    assert_eq!(
        code_of(&fjord(&["-C", &target.to_string_lossy(), "verify"])),
        0
    );
}

#[test]
fn an_existing_empty_git_repository_is_reused() {
    let temp = temp();
    let target = temp.path().join("x");
    std::fs::create_dir_all(&target).expect("create");
    assert!(Command::new("git")
        .args(["init", "-q"])
        .current_dir(&target)
        .status()
        .expect("git init")
        .success());

    assert_eq!(code_of(&fjord(&["init", &target.to_string_lossy()])), 0);
    // Reused, not nested.
    assert_eq!(git(&target, &["rev-list", "--count", "HEAD"]), "1");
    assert!(!target.join(".git/.git").exists());
}

fn git(root: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(root)
        .args(arguments)
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {arguments:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

// --- Refusals ------------------------------------------------------------

#[test]
fn a_non_empty_directory_is_never_written_over() {
    let temp = temp();
    let target = temp.path().join("x");
    std::fs::create_dir_all(&target).expect("create");
    std::fs::write(target.join("notes.md"), "my work").expect("write");

    let output = fjord(&["init", &target.to_string_lossy()]);
    assert_eq!(code_of(&output), 2, "expected a usage error");
    assert!(
        stderr_of(&output).contains("not empty"),
        "{}",
        stderr_of(&output)
    );

    // Untouched.
    assert_eq!(
        std::fs::read_to_string(target.join("notes.md")).expect("read"),
        "my work"
    );
    assert_eq!(files_in(&target), vec!["notes.md".to_string()]);
}

#[test]
fn an_existing_repository_is_not_scaffolded_twice() {
    let temp = temp();
    let target = temp.path().join("x");
    assert_eq!(code_of(&fjord(&["init", &target.to_string_lossy()])), 0);

    let again = fjord(&["init", &target.to_string_lossy()]);
    assert_eq!(code_of(&again), 2);
    assert!(stderr_of(&again).contains("not empty"));
}

// --- Options -------------------------------------------------------------

#[test]
fn the_name_defaults_to_the_directory_and_can_be_overridden() {
    let temp = temp();

    let defaulted = temp.path().join("my-documents");
    assert_eq!(code_of(&fjord(&["init", &defaulted.to_string_lossy()])), 0);
    let manifest = std::fs::read_to_string(defaulted.join("fjord.json")).expect("read");
    assert!(
        manifest.contains("\"name\": \"my-documents\""),
        "{manifest}"
    );

    let named = temp.path().join("other");
    assert_eq!(
        code_of(&fjord(&[
            "init",
            &named.to_string_lossy(),
            "--name",
            "Research notes"
        ])),
        0
    );
    let manifest = std::fs::read_to_string(named.join("fjord.json")).expect("read");
    assert!(
        manifest.contains("\"name\": \"Research notes\""),
        "{manifest}"
    );
}

#[test]
fn json_output_describes_what_was_created() {
    let temp = temp();
    let target = temp.path().join("x");
    let output = fjord(&["init", &target.to_string_lossy(), "--encrypt", "--json"]);
    assert_eq!(code_of(&output), 0, "{}", stderr_of(&output));

    let document: Value = serde_json::from_str(&stdout_of(&output)).expect("JSON");
    assert_eq!(document["name"], "x");
    assert_eq!(document["kind"], "drive");
    assert_eq!(document["encrypted"], true);
    assert_eq!(document["recipient"], recipient_in(&target));
    assert!(document["identity"]
        .as_str()
        .is_some_and(|path| path.ends_with("identity.txt")));
    assert_eq!(document["git"]["initialised"], true);
    assert_eq!(document["git"]["branch"], "main");
    assert_eq!(document["files"].as_array().expect("files").len(), 4);
    let id = document["repositoryId"].as_str().expect("repositoryId");
    assert_eq!(id.len(), 26);
    assert_eq!(manifest_of(&target)["id"], id);
    assert!(!stdout_of(&output).contains("AGE-SECRET-KEY"));
}

#[test]
fn quiet_prints_nothing_on_success() {
    let temp = temp();
    let target = temp.path().join("x");
    let output = fjord(&["init", &target.to_string_lossy(), "--quiet"]);
    assert_eq!(code_of(&output), 0);
    assert_eq!(stdout_of(&output), "");
}

#[test]
fn no_input_never_prompts() {
    // Non-interactive by construction here — stdin is not a terminal — but
    // --no-input must also hold when one is attached, and it must not hang.
    let temp = temp();
    let target = temp.path().join("x");
    let output = fjord(&["init", &target.to_string_lossy(), "--no-input"]);
    assert_eq!(code_of(&output), 0);
    assert!(!stderr_of(&output).contains("Repository name"));
}

// --- Identifiers ------------------------------------------------------------

/// Every maximal run of 26 ASCII alphanumerics starting with `0`–`7`, which
/// is what an identifier looks like in any text file.
fn identifier_like_tokens(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut current = String::new();
    for character in text.chars().chain(std::iter::once(' ')) {
        if character.is_ascii_alphanumeric() {
            current.push(character);
            continue;
        }
        let first = current.chars().next();
        if current.len() == 26 && matches!(first, Some('0'..='7')) {
            found.push(current.clone());
        }
        current.clear();
    }
    found
}

/// Spec §8.3 requires lowercase, and §7.2 makes the id a file name in `id`
/// vaults. Every path that mints an identifier — `init`, `vault add` and
/// `new` — has to agree, so this drives all three and then looks at every
/// file written, rather than trusting each call site.
#[test]
fn every_identifier_fjord_writes_is_lowercase() {
    let temp = temp();
    let target = temp.path().join("x");
    assert_eq!(code_of(&fjord(&["init", &target.to_string_lossy()])), 0);

    let made = fjord(&["-C", &target.to_string_lossy(), "new", "a.md", "--no-edit"]);
    assert_eq!(code_of(&made), 0, "{}", stderr_of(&made));

    let mut all = Vec::new();
    for relative in files_in(&target) {
        let Ok(text) = std::fs::read_to_string(target.join(&relative)) else {
            continue;
        };
        for token in identifier_like_tokens(&text) {
            all.push((relative.clone(), token));
        }
    }

    // fjord.json and two documents, so this cannot pass by finding nothing.
    assert!(
        all.len() >= 3,
        "expected to find identifiers, found {all:?}"
    );
    for (file, token) in &all {
        assert_eq!(
            token,
            &token.to_ascii_lowercase(),
            "{file} contains an identifier that is not lowercase: {token}"
        );
    }

    // And the repository the CLI just wrote conforms by its own checker.
    let verify = fjord(&["-C", &target.to_string_lossy(), "verify"]);
    assert_eq!(code_of(&verify), 0, "{}", stdout_of(&verify));
}

// --- The generator field ----------------------------------------------------

fn manifest_of(root: &Path) -> Value {
    let text = match std::fs::read_to_string(root.join("fjord.json")) {
        Ok(text) => text,
        Err(err) => panic!("read fjord.json: {err}"),
    };
    match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(err) => panic!("fjord.json is not JSON: {err}"),
    }
}

/// `generator` must name the version that actually ran — so it is compared
/// with what the binary says about itself, not with a literal that would
/// keep passing after a version bump left it behind.
#[test]
fn init_records_the_generator_as_the_binary_reports_itself() {
    let version = fjord(&["--version"]);
    assert_eq!(code_of(&version), 0);
    let reported = stdout_of(&version).trim().to_string();
    // `fjord <version>`: the binary's name, not `fjord-init`, which is a
    // subcommand and was only ever in the spec's example.
    assert!(reported.starts_with("fjord "), "{reported}");

    let temp = temp();
    let target = temp.path().join("x");
    assert_eq!(code_of(&fjord(&["init", &target.to_string_lossy()])), 0);

    let manifest = manifest_of(&target);
    assert_eq!(
        manifest["generator"],
        Value::from(reported.as_str()),
        "generator disagrees with `fjord --version`"
    );
    // And with the version this build was compiled as.
    assert_eq!(
        manifest["generator"],
        Value::from(concat!("fjord ", env!("CARGO_PKG_VERSION")))
    );

    assert_eq!(
        code_of(&fjord(&["-C", &target.to_string_lossy(), "verify"])),
        0
    );
}

/// Encrypting a repository rewrites fjord.json through the parsed map. What `init` recorded is not that command's to
/// change (invariant 3), and in particular a later, newer build must not quietly claim to have made a repository it
/// only encrypted.
#[test]
fn later_commands_leave_the_generator_alone() {
    let temp = temp();
    let target = temp.path().join("x");
    assert_eq!(code_of(&fjord(&["init", &target.to_string_lossy()])), 0);

    // Pretend a different tool created it, then let this one write to it.
    // Set through the parsed JSON rather than by replacing text: an earlier
    // version of this test replaced the literal "fjord-desktop 0.1.0", which
    // quietly assumed the version it was running as and broke on the first
    // version bump.
    let path = target.join("fjord.json");
    let mut manifest = manifest_of(&target);
    manifest["generator"] = Value::from("fjord-desktop 9.9.9");
    std::fs::write(
        &path,
        serde_json::to_string_pretty(&manifest).expect("serialise"),
    )
    .expect("write");

    std::process::Command::new("git")
        .current_dir(&target)
        .args(["commit", "-qam", "Rename the generator"])
        .env("GIT_AUTHOR_NAME", "T")
        .env("GIT_AUTHOR_EMAIL", "t@example.invalid")
        .env("GIT_COMMITTER_NAME", "T")
        .env("GIT_COMMITTER_EMAIL", "t@example.invalid")
        .status()
        .expect("git commit");
    let root = target.to_string_lossy().into_owned();
    let config = temp.path().join("config");
    assert_eq!(code_of(&run_with(&config, &["key", "new"])), 0);
    let encrypted = run_with(
        &config,
        &["-C", &root, "encrypt", ".", "--permanent", "--yes"],
    );
    assert_eq!(code_of(&encrypted), 0, "{}", stderr_of(&encrypted));

    assert_eq!(
        manifest_of(&target)["generator"],
        Value::from("fjord-desktop 9.9.9"),
        "encrypting rewrote the generator"
    );
}

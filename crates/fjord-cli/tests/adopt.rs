// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `fjord init --adopt`: making a Fjord repository of a directory that already has files (RFC 0002, P16, P24).
//!
//! What is held here is what makes adoption safe to run on somebody's directory: nothing that is there is
//! changed (byte for byte), only Fjord's own files are committed, work that is not committed stays that
//! way, and encrypting what is already there goes through a checkout that nothing can commit past.

use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Directory {
    _temp: tempfile::TempDir,
    root: PathBuf,
    config: PathBuf,
}

impl Directory {
    fn new() -> Self {
        let temp = tempfile::tempdir().expect("temporary directory");
        let root = temp.path().join("mine");
        std::fs::create_dir(&root).expect("mkdir");
        let config = temp.path().join("config");
        std::fs::create_dir(&config).expect("mkdir");
        Directory {
            _temp: temp,
            root: std::fs::canonicalize(root).expect("canonical"),
            config,
        }
    }

    fn write(&self, relative: &str, text: &str) {
        let path = self.root.join(relative);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, text).expect("write");
    }

    fn git(&self, arguments: &[&str]) -> String {
        let output = Command::new("git")
            .args(arguments)
            .current_dir(&self.root)
            .env("GIT_AUTHOR_NAME", "Someone")
            .env("GIT_AUTHOR_EMAIL", "someone@example.invalid")
            .env("GIT_COMMITTER_NAME", "Someone")
            .env("GIT_COMMITTER_EMAIL", "someone@example.invalid")
            .output()
            .expect("git");
        assert!(
            output.status.success(),
            "git {arguments:?}: {}",
            text(&output)
        );
        String::from_utf8_lossy(&output.stdout).to_string()
    }

    fn with_history(&self) {
        self.git(&["init", "-q", "-b", "main"]);
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", "before Fjord"]);
    }

    fn fjord(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_fjord"))
            .args(["--no-input", "-C"])
            .arg(&self.root)
            .args(arguments)
            .env("NO_COLOR", "1")
            .env("FJORD_CONFIG_DIR", &self.config)
            .env("GIT_AUTHOR_NAME", "Fjord Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
            .env("GIT_COMMITTER_NAME", "Fjord Test")
            .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
            .env_remove("FJORD_IDENTITY")
            .output()
            .expect("run fjord")
    }

    /// `fjord init --adopt` here. (`-C` is the repository, which is this directory, before `fjord.json`
    /// exists: `init` takes the directory as its own argument.)
    fn adopt(&self, arguments: &[&str]) -> Output {
        let mut all = vec!["--no-input", "init"];
        let root = self.root.to_string_lossy().to_string();
        all.push(&root);
        all.push("--adopt");
        all.extend_from_slice(arguments);
        Command::new(env!("CARGO_BIN_EXE_fjord"))
            .args(&all)
            .env("NO_COLOR", "1")
            .env("FJORD_CONFIG_DIR", &self.config)
            .env("GIT_AUTHOR_NAME", "Fjord Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
            .env("GIT_COMMITTER_NAME", "Fjord Test")
            .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
            .env_remove("FJORD_IDENTITY")
            .output()
            .expect("run fjord")
    }

    /// Every file outside `.git` and `.fjord`, with its bytes.
    fn snapshot(&self) -> BTreeMap<String, Vec<u8>> {
        fn walk(base: &Path, dir: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
            for entry in std::fs::read_dir(dir).expect("read_dir") {
                let path = entry.expect("entry").path();
                let name = path
                    .file_name()
                    .expect("name")
                    .to_string_lossy()
                    .to_string();
                if name == ".git" || name == ".fjord" {
                    continue;
                }
                if path.is_dir() {
                    walk(base, &path, out);
                } else {
                    let relative = path.strip_prefix(base).expect("inside");
                    out.insert(
                        relative.to_string_lossy().replace('\\', "/"),
                        std::fs::read(&path).expect("read"),
                    );
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.root, &self.root, &mut out);
        out
    }
}

fn code(output: &Output) -> i32 {
    output.status.code().expect("an exit code")
}

fn text(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// What changed between two snapshots: the files that were added, and those that differ.
fn difference(
    before: &BTreeMap<String, Vec<u8>>,
    after: &BTreeMap<String, Vec<u8>>,
) -> (Vec<String>, Vec<String>) {
    let added = after
        .keys()
        .filter(|path| !before.contains_key(*path))
        .cloned()
        .collect();
    let changed = before
        .iter()
        .filter(|(path, bytes)| after.get(*path).is_some_and(|now| now != *bytes))
        .map(|(path, _)| path.clone())
        .collect();
    let removed: Vec<String> = before
        .keys()
        .filter(|path| !after.contains_key(*path))
        .cloned()
        .collect();
    assert!(removed.is_empty(), "adopting removed {removed:?}");
    (added, changed)
}

fn manifest(dir: &Directory) -> Value {
    serde_json::from_slice(&std::fs::read(dir.root.join("fjord.json")).expect("fjord.json"))
        .expect("JSON")
}

fn verified(dir: &Directory) {
    let output = dir.fjord(&["verify", "--strict"]);
    assert_eq!(code(&output), 0, "{}", text(&output));
}

#[test]
fn adopting_a_drive_leaves_every_file_as_it_was_and_commits_only_its_own() {
    let dir = Directory::new();
    dir.write("README.md", "readme\n");
    dir.write("notes/a.md", "# A\n");
    dir.write("notes/sub/b.txt", "b\n");
    dir.write(".gitignore", "target/\n");
    dir.write(".gitattributes", "*.png binary\n");
    dir.with_history();
    // Work that is not committed, in the two ways there are.
    dir.write("README.md", "readme\nedited, not staged\n");
    dir.write("scratch.txt", "untracked\n");
    let before = dir.snapshot();

    let adopted = dir.adopt(&["--content", "notes"]);
    assert_eq!(code(&adopted), 0, "{}", text(&adopted));

    let after = dir.snapshot();
    let (added, changed) = difference(&before, &after);
    assert_eq!(added, ["fjord.json"]);
    // Only `.gitattributes` grew (spec §9's guard), and by lines at its end; `.gitignore` is untouched because nothing
    // is encrypted.
    assert_eq!(changed, [".gitattributes"]);
    assert!(after[".gitattributes"].starts_with(&before[".gitattributes"]));
    assert_eq!(manifest(&dir)["content"], "notes");
    assert_eq!(manifest(&dir)["fjord"], 2);

    // One new commit, with only Fjord's files in it.
    let changed_in_commit = dir.git(&["show", "--name-only", "--format=", "HEAD"]);
    let mut files: Vec<&str> = changed_in_commit.lines().collect();
    files.sort_unstable();
    assert_eq!(files, [".gitattributes", "fjord.json"]);
    // The work that was not committed still is not.
    let status = dir.git(&["status", "--short"]);
    assert!(status.contains(" M README.md"), "{status}");
    assert!(status.contains("?? scratch.txt"), "{status}");
    verified(&dir);
}

#[test]
fn a_directory_that_is_not_a_repository_gets_one_with_only_fjords_files_committed() {
    let dir = Directory::new();
    dir.write("notes/a.md", "# A\n");
    let before = dir.snapshot();

    let adopted = dir.adopt(&[]);
    assert_eq!(code(&adopted), 0, "{}", text(&adopted));

    let (added, changed) = difference(&before, &dir.snapshot());
    assert_eq!(added, [".gitattributes", "fjord.json"]);
    assert!(changed.is_empty());
    let committed = dir.git(&["show", "--name-only", "--format=", "HEAD"]);
    assert!(!committed.contains("notes/a.md"), "{committed}");
    assert!(dir.git(&["status", "--short"]).contains("?? notes/"));
}

#[test]
fn a_content_folder_has_to_be_there() {
    let dir = Directory::new();
    dir.write("notes/a.md", "# A\n");
    let before = dir.snapshot();
    for content in ["missing", "../outside", ".git"] {
        let output = dir.adopt(&["--content", content]);
        assert_eq!(code(&output), 2, "{content}: {}", text(&output));
        assert_eq!(dir.snapshot(), before, "{content}");
    }
}

#[test]
fn a_site_is_adopted_where_its_engine_keeps_its_content() {
    let astro = Directory::new();
    astro.write("astro.config.mjs", "export default {};\n");
    astro.write("package.json", "{}\n");
    astro.write("src/content/posts/hello.md", "---\ntitle: Hello\n---\nHi\n");
    astro.with_history();
    let adopted = astro.adopt(&["--kind", "ssg"]);
    assert_eq!(code(&adopted), 0, "{}", text(&adopted));
    assert_eq!(manifest(&astro)["ssg"]["engine"], "astro");
    assert_eq!(manifest(&astro)["content"], "src/content");
    verified(&astro);

    let jekyll = Directory::new();
    jekyll.write("_config.yml", "title: x\n");
    jekyll.write("_posts/2026-01-01-a.md", "---\ntitle: A\n---\n");
    let adopted = jekyll.adopt(&["--kind", "ssg"]);
    assert_eq!(code(&adopted), 0, "{}", text(&adopted));
    assert_eq!(manifest(&jekyll)["ssg"]["engine"], "jekyll");
    assert_eq!(manifest(&jekyll)["content"], "_posts");
}

#[test]
fn a_site_whose_engine_cannot_be_told_is_asked_for_not_guessed() {
    let dir = Directory::new();
    dir.write("content/a.md", "a\n");
    let output = dir.adopt(&["--kind", "ssg"]);
    assert_eq!(code(&output), 2, "{}", text(&output));
    assert!(text(&output).contains("--engine"), "{}", text(&output));
    let output = dir.adopt(&["--kind", "ssg", "--engine", "astro"]);
    assert_eq!(code(&output), 2, "{}", text(&output));
    assert!(text(&output).contains("--content"), "{}", text(&output));
    assert!(!dir.root.join("fjord.json").exists());
}

#[test]
fn a_new_journal_is_encrypted_but_a_directory_of_notes_must_choose() {
    let empty = Directory::new();
    let output = empty.adopt(&["--kind", "journal"]);
    assert_eq!(code(&output), 0, "{}", text(&output));
    assert_eq!(manifest(&empty)["encryption"]["fileNaming"], "id");
    assert!(empty.config.join("identity.txt").is_file());
    verified(&empty);

    let notes = Directory::new();
    notes.write("day.md", "dear diary\n");
    let before = notes.snapshot();
    for arguments in [&["--kind", "journal"][..], &["--encrypt"]] {
        let output = notes.adopt(arguments);
        assert_eq!(code(&output), 2, "{arguments:?}: {}", text(&output));
        assert!(
            text(&output).contains("--encrypt-existing"),
            "{}",
            text(&output)
        );
        assert_eq!(notes.snapshot(), before);
        assert!(!notes.config.join("identity.txt").exists());
    }
    let output = notes.adopt(&["--kind", "journal", "--no-encrypt"]);
    assert_eq!(code(&output), 0, "{}", text(&output));
    assert!(manifest(&notes).get("encryption").is_none());
}

#[test]
fn encrypting_what_is_already_there_goes_through_a_checkout_nothing_commits_past() {
    let dir = Directory::new();
    dir.write("README.md", "readme\n");
    dir.write("notes/a.md", "secret\n");
    dir.write("code/.gitignore", "*.log\n");
    dir.with_history();
    let before = dir.snapshot();

    let output = dir.adopt(&["--encrypt-existing"]);
    assert_eq!(code(&output), 0, "{}", text(&output));
    let told = String::from_utf8_lossy(&output.stderr).to_string();
    assert!(told.contains("stays readable in its history"), "{told}");
    assert!(told.contains("README.md stays in the clear"), "{told}");
    assert!(told.contains("code/.gitignore"), "{told}");
    // Nothing that was there is changed yet, and nothing is committed.
    let (added, changed) = difference(&before, &dir.snapshot());
    assert_eq!(added, [".gitattributes", ".gitignore", "fjord.json"]);
    assert!(changed.is_empty());
    assert_eq!(dir.git(&["rev-list", "--count", "HEAD"]).trim(), "1");
    let status = dir.fjord(&["status"]);
    assert!(
        text(&status).contains("the repository is checked out"),
        "{}",
        text(&status)
    );
    let synced = dir.fjord(&["sync"]);
    assert_eq!(code(&synced), 1, "{}", text(&synced));
    assert_eq!(dir.git(&["rev-list", "--count", "HEAD"]).trim(), "1");

    let checked_in = dir.fjord(&["encrypt", "."]);
    assert_eq!(code(&checked_in), 0, "{}", text(&checked_in));
    assert!(!dir.root.join("notes/a.md").exists());
    assert!(dir.root.join("notes/a.md.age").is_file());
    assert!(dir.root.join("code/.gitignore.age").is_file());
    assert_eq!(
        std::fs::read(dir.root.join("README.md")).expect("readme"),
        b"readme\n"
    );
    let synced = dir.fjord(&["sync"]);
    assert_eq!(code(&synced), 0, "{}", text(&synced));
    let tracked = dir.git(&["ls-files"]);
    assert!(
        !tracked.lines().any(|path| path == "notes/a.md"),
        "{tracked}"
    );
    verified(&dir);
}

#[test]
fn what_cannot_be_encrypted_whole_is_not_adopted_encrypted() {
    // A directory with no repository yet: its .gitignore is heard all the same, and nothing is written.
    let ignored = Directory::new();
    ignored.write("notes/a.md", "a\n");
    ignored.write(".gitignore", "build/\n.DS_Store\n");
    ignored.write(".DS_Store", "noise");
    ignored.write("build/out", "x");
    let output = ignored.adopt(&["--encrypt-existing"]);
    assert_eq!(code(&output), 2, "{}", text(&output));
    assert!(text(&output).contains("build/"), "{}", text(&output));
    assert!(!ignored.root.join(".git").exists() && !ignored.root.join("fjord.json").exists());

    let staged = Directory::new();
    staged.write("a.md", "a\n");
    staged.with_history();
    staged.write("a.md", "staged\n");
    staged.git(&["add", "a.md"]);
    let output = staged.adopt(&["--encrypt-existing"]);
    assert_eq!(code(&output), 2, "{}", text(&output));
    assert!(text(&output).contains("staged"), "{}", text(&output));
    assert!(!staged.root.join("fjord.json").exists());

    #[cfg(unix)]
    {
        let linked = Directory::new();
        linked.write("a.md", "a\n");
        std::os::unix::fs::symlink("a.md", linked.root.join("link.md")).expect("link");
        let output = linked.adopt(&["--encrypt-existing"]);
        assert_eq!(code(&output), 2, "{}", text(&output));
        assert!(text(&output).contains("symbolic link"), "{}", text(&output));
        assert!(!linked.root.join("fjord.json").exists());
    }

    let aged = Directory::new();
    aged.write("old.age", "x");
    let output = aged.adopt(&["--encrypt-existing"]);
    assert_eq!(code(&output), 2, "{}", text(&output));
    assert!(!aged.root.join("fjord.json").exists());
}

#[test]
fn a_directory_that_is_a_fjord_repository_already_is_refused() {
    let dir = Directory::new();
    dir.write("fjord.json", "{}\n");
    let output = dir.adopt(&[]);
    assert_eq!(code(&output), 2, "{}", text(&output));
    assert!(text(&output).contains("already"), "{}", text(&output));
}

#[test]
fn the_adopt_flags_mean_nothing_without_adopt_and_adopt_needs_a_directory() {
    let dir = Directory::new();
    let root = dir.root.to_string_lossy().to_string();
    for arguments in [
        vec!["--no-input", "init", &root, "--content", "notes"],
        vec!["--no-input", "init", &root, "--encrypt-existing"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_fjord"))
            .args(&arguments)
            .output()
            .expect("run");
        assert_eq!(code(&output), 2, "{arguments:?}: {}", text(&output));
    }
    let missing = dir.root.join("nowhere").to_string_lossy().to_string();
    let output = Command::new(env!("CARGO_BIN_EXE_fjord"))
        .args(["--no-input", "init", &missing, "--adopt"])
        .output()
        .expect("run");
    assert_eq!(code(&output), 2, "{}", text(&output));
}

#[test]
fn a_flag_that_disagrees_with_the_kind_is_refused_before_anything_is_written() {
    let dir = Directory::new();
    dir.write("content/a.md", "A\n");
    let before = dir.snapshot();
    for arguments in [
        vec![
            "--kind",
            "ssg",
            "--engine",
            "astro",
            "--content",
            "content",
            "--encrypt-existing",
        ],
        vec!["--content", "content", "--no-encrypt", "--encrypt-existing"],
        vec!["--engine", "astro"],
        vec!["--content", "../outside"],
        vec!["--vault", "content"],
    ] {
        let mut all = arguments.clone();
        all.push("--no-git");
        let output = dir.adopt(&all);
        assert_eq!(code(&output), 2, "{arguments:?}: {}", text(&output));
        assert_eq!(dir.snapshot(), before, "{arguments:?} wrote something");
    }
}

// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The checkout of a version 2 repository (spec §6.6) and changing its encryption (§6.7): nothing is written before
//! every file decrypts, nothing is published during it, and nothing is destroyed.

mod common;

use std::path::Path;

use common::*;
use fjord_core::scaffold::{v2, SiteEngine};

/// An encrypted repository holding `a.md` and `deep/b.md`, committed.
fn with_documents(person: &Person) -> std::path::PathBuf {
    let root = person.encrypted("private");
    person.seal(&root, "a.md", b"a\n");
    person.seal(&root, "deep/b.md", b"b\n");
    commit_all(&root, "Documents");
    root
}

fn checked_out(root: &Path) -> bool {
    std::fs::read_dir(root.join(".fjord/local/checkouts"))
        .map(|entries| entries.count() > 0)
        .unwrap_or(false)
}

fn refused(person: &Person, root: &Path, arguments: &[&str], expected: i32, said: &str) {
    let before = (digest(root), commits(root));
    let output = person.run(root, arguments);
    assert_eq!(
        code(&output),
        expected,
        "{arguments:?}: {}{}",
        out(&output),
        err(&output)
    );
    assert!(
        err(&output).contains(said),
        "{arguments:?}: {}",
        err(&output)
    );
    assert_eq!((digest(root), commits(root)), before, "{arguments:?}");
}

#[test]
fn a_repository_is_checked_out_edited_and_checked_in() {
    let person = person();
    let root = with_documents(&person);
    let untouched = read(&root, "deep/b.md.age");

    person.ok(&root, &["decrypt", "."]);
    assert_eq!(text(&root, "a.md"), "a\n");
    assert_eq!(text(&root, "deep/b.md"), "b\n");
    // Git sees none of it.
    assert_eq!(
        git(&root, &["status", "--porcelain", "--untracked-files=all"]),
        ""
    );
    let status = person.ok(&root, &["status"]);
    assert!(status.contains("the repository is checked out"), "{status}");
    assert!(status.contains("fjord encrypt ."), "{status}");
    let verified = person.run(&root, &["verify"]);
    assert!(out(&verified).contains("E201"), "{}", out(&verified));

    write(&root, "a.md", b"a, edited\n");
    write(&root, "new.md", b"new\n");
    write(&root, ".DS_Store", b"noise");
    person.ok(&root, &["encrypt", "."]);

    assert_eq!(person.open(&root, "a.md.age"), b"a, edited\n");
    assert_eq!(person.open(&root, "new.md.age"), b"new\n");
    assert_eq!(read(&root, "deep/b.md.age"), untouched);
    assert!(!checked_out(&root));
    for gone in ["a.md", "new.md", "deep/b.md", ".DS_Store"] {
        assert!(!root.join(gone).exists(), "{gone}");
    }
    assert_eq!(code(&person.run(&root, &["verify", "--strict"])), 0);
}

#[cfg(unix)]
#[test]
fn nothing_is_published_while_the_repository_is_checked_out() {
    let person = person();
    let root = with_documents(&person);
    person.ok(&root, &["decrypt", "."]);
    let editor = person.editor("true", "true");

    refused(&person, &root, &["decrypt", "."], 2, "already checked out");
    refused(&person, &root, &["new", "c", "--no-edit"], 2, "checked out");
    refused(&person, &root, &["encrypt", "a.md"], 2, "checked out");
    refused(
        &person,
        &root,
        &["open", "a.md.age", "--editor", &editor],
        2,
        "checked out",
    );
    refused(
        &person,
        &root,
        &["open", "README.md", "--editor", &editor, "--commit"],
        1,
        "checked out",
    );
    refused(
        &person,
        &root,
        &["decrypt", ".", "--permanent", "--yes"],
        2,
        "checked out",
    );
    refused(
        &person,
        &root,
        &["encrypt", ".", "--permanent", "--yes"],
        2,
        "already encrypted",
    );
}

#[test]
fn a_checkout_starts_only_from_a_clean_guarded_repository() {
    let person = person();
    let root = with_documents(&person);

    write(&root, "stray.md", b"x\n");
    refused(&person, &root, &["decrypt", "."], 2, "stray.md");
    std::fs::remove_file(root.join("stray.md")).expect("remove");

    write(&root, "code/.gitignore", b"!*\n");
    refused(&person, &root, &["decrypt", "."], 2, "code/.gitignore");
    std::fs::remove_file(root.join("code/.gitignore")).expect("remove");

    let guard = read(&root, ".gitignore");
    write(&root, ".gitignore", b".fjord/local/\n");
    refused(&person, &root, &["decrypt", "."], 2, "E208");
    write(&root, ".gitignore", &guard);

    let somebody = common::person();
    refused(
        &somebody,
        &root,
        &["decrypt", "."],
        2,
        "none of your identities",
    );
    refused(&person, &root, &["decrypt", ".", "--out", "x"], 2, "--out");
}

#[test]
fn nothing_is_written_unless_every_payload_decrypts() {
    let person = person();
    let root = with_documents(&person);
    write(&root, "z.md.age", b"not an age file");
    let output = person.run(&root, &["decrypt", "."]);
    assert_eq!(code(&output), 3, "{}", err(&output));
    assert!(!root.join("a.md").exists());
    assert!(!checked_out(&root));
}

#[test]
fn no_payload_is_decrypted_over_a_file_of_the_formats() {
    let person = person();
    for name in ["README.md", "fjord.json", ".gitattributes"] {
        let root = person.encrypted(&format!("private-{name}"));
        person.seal(&root, name, b"x\n");
        refused(&person, &root, &["decrypt", "."], 2, "keeps for itself");
    }
}

/// A `.gitignore` or `.gitattributes` below the root would change what git sees of the other decrypted files, so it
/// stays encrypted.
#[test]
fn ignore_rules_below_the_root_stay_encrypted() {
    let person = person();
    let root = with_documents(&person);
    person.seal(&root, "deep/.gitignore", b"!*\n");
    commit_all(&root, "Rules");
    let payload = read(&root, "deep/.gitignore.age");

    let said = person.ok(&root, &["decrypt", "."]);
    assert!(
        said.contains("left encrypted: deep/.gitignore.age"),
        "{said}"
    );
    assert!(!root.join("deep/.gitignore").exists());
    assert_eq!(
        git(&root, &["status", "--porcelain", "--untracked-files=all"]),
        ""
    );
    person.ok(&root, &["encrypt", "."]);
    assert_eq!(read(&root, "deep/.gitignore.age"), payload);
}

#[test]
fn a_checkout_git_would_see_is_undone() {
    let person = person();
    let root = with_documents(&person);
    // A file git already follows is not ignored, whatever the guard says.
    write(&root, "a.md", b"committed in the clear once\n");
    git(&root, &["add", "-f", "a.md"]);
    git(&root, &["commit", "-q", "-m", "A mistake"]);
    std::fs::remove_file(root.join("a.md")).expect("remove");

    let output = person.run(&root, &["decrypt", "."]);
    assert_eq!(code(&output), 2, "{}{}", out(&output), err(&output));
    assert!(
        err(&output).contains("git would not ignore"),
        "{}",
        err(&output)
    );
    assert!(!root.join("a.md").exists() && !root.join("deep/b.md").exists());
    assert!(!checked_out(&root));
}

#[test]
fn a_payload_that_changed_meanwhile_is_never_overwritten() {
    let person = person();
    let root = with_documents(&person);
    person.ok(&root, &["decrypt", "."]);
    write(&root, "a.md", b"mine\n");
    person.seal(&root, "a.md", b"somebody else's\n");
    refused(&person, &root, &["encrypt", "."], 2, "a.md.age changed");
    assert_eq!(person.open(&root, "a.md.age"), b"somebody else's\n");
    assert_eq!(text(&root, "a.md"), "mine\n");

    person.ok(&root, &["encrypt", ".", "--discard", "--yes"]);
    assert!(!root.join("a.md").exists() && !checked_out(&root));
    assert_eq!(person.open(&root, "a.md.age"), b"somebody else's\n");
}

#[test]
fn a_deleted_document_needs_a_yes() {
    let person = person();
    let root = with_documents(&person);
    person.ok(&root, &["decrypt", "."]);
    std::fs::remove_file(root.join("a.md")).expect("remove");
    refused(&person, &root, &["--no-input", "encrypt", "."], 2, "--yes");
    person.ok(&root, &["encrypt", ".", "--yes"]);
    assert!(!root.join("a.md.age").exists());
}

#[test]
fn an_interrupted_decrypt_is_not_taken_for_deletions() {
    let person = person();
    let root = with_documents(&person);
    person.ok(&root, &["decrypt", "."]);
    let record = std::fs::read_dir(root.join(".fjord/local/checkouts"))
        .expect("records")
        .next()
        .expect("a record")
        .expect("entry")
        .path();
    let cut = std::fs::read_to_string(&record)
        .expect("read")
        .replace("\"complete\": true", "\"complete\": false");
    std::fs::write(&record, cut).expect("write");
    std::fs::remove_file(root.join("a.md")).expect("remove");
    refused(&person, &root, &["encrypt", ".", "--yes"], 2, "interrupted");
    assert!(root.join("a.md.age").exists());
}

#[cfg(unix)]
#[test]
fn a_link_made_during_a_checkout_is_not_followed() {
    let person = person();
    let root = with_documents(&person);
    person.ok(&root, &["decrypt", "."]);
    std::os::unix::fs::symlink(person.identity(), root.join("link.md")).expect("link");
    let output = person.run(&root, &["encrypt", "."]);
    assert_eq!(code(&output), 2, "{}", err(&output));
    assert!(err(&output).contains("symbolic link"), "{}", err(&output));
    assert!(!root.join("link.md.age").exists());
}

#[test]
fn a_repository_that_names_files_by_id_gives_them_their_names() {
    let person = person();
    let root = person.encrypted_by_id("private");
    person.ok(&root, &["new", "work/plan", "--no-edit"]);
    person.ok(&root, &["decrypt", "."]);
    std::fs::rename(root.join("work/plan.md"), root.join("work/renamed.md")).expect("rename");
    let before: Vec<String> = files(&root)
        .into_iter()
        .filter(|path| path.ends_with(".age"))
        .collect();
    person.ok(&root, &["encrypt", ".", "--yes"]);
    let after: Vec<String> = files(&root)
        .into_iter()
        .filter(|path| path.ends_with(".age"))
        .collect();
    assert_eq!(after, before);
    let listed = person.ok(&root, &["ls", "-R", "--long"]);
    assert!(listed.contains("renamed.md"), "{listed}");
}

// --- §6.7 ------------------------------------------------------------------------

/// A plaintext repository with files at two depths, committed.
fn plain(person: &Person, name: &str) -> std::path::PathBuf {
    let root = person.plaintext(name);
    write(&root, "a.md", b"a\n");
    write(&root, "deep/scan.bin", &[0, 1, 2, 255]);
    commit_all(&root, "Files");
    root
}

#[test]
fn a_repository_is_encrypted_and_made_plaintext_again_byte_for_byte() {
    let person = person();
    let root = plain(&person, "drive");
    write(&root, "code/.gitignore", b"*.log\n");
    commit_all(&root, "Rules");
    let readme = read(&root, "README.md");
    let originals: Vec<(String, Vec<u8>)> = digest(&root)
        .into_iter()
        .filter(|(path, _)| !path.starts_with('.') && path != "fjord.json")
        .collect();

    // What history and the README.md keep readable is said even with --yes (spec §6.5, §6.7).
    let output = person.run(&root, &["encrypt", ".", "--permanent", "--yes", "--commit"]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    let told = err(&output);
    assert!(told.contains("history in the clear"), "{told}");
    assert!(told.contains("README.md stays in the clear"), "{told}");
    assert!(told.contains("code/.gitignore"), "{told}");
    assert_eq!(git(&root, &["status", "--porcelain"]), "");
    let tracked = git(&root, &["ls-files"]);
    for line in tracked.lines() {
        assert!(
            line.ends_with(".age")
                || ["fjord.json", ".gitignore", ".gitattributes", "README.md"].contains(&line),
            "{line} is still tracked in the clear"
        );
    }
    assert_eq!(read(&root, "README.md"), readme);
    assert!(text(&root, "fjord.json").contains(&person.recipient));
    assert_eq!(person.open(&root, "deep/scan.bin.age"), [0, 1, 2, 255]);
    assert_eq!(code(&person.run(&root, &["verify", "--strict"])), 0);

    let output = person.run(&root, &["decrypt", ".", "--permanent", "--yes", "--commit"]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert!(
        err(&output).contains("readable by anyone"),
        "{}",
        err(&output)
    );
    assert_eq!(git(&root, &["status", "--porcelain"]), "");
    assert!(text(&root, "fjord.json").contains("\"encryption\": null"));
    assert!(!files(&root).iter().any(|path| path.ends_with(".age")));
    for (path, bytes) in &originals {
        assert_eq!(&read(&root, path), bytes, "{path}");
    }
    assert_eq!(text(&root, "code/.gitignore"), "*.log\n");
    assert!(!git(&root, &["ls-files"]).contains(".fjord/local"));
    assert_eq!(code(&person.run(&root, &["verify", "--strict"])), 0);
}

#[test]
fn encrypting_says_what_history_keeps_and_needs_a_yes() {
    let person = person();
    let root = plain(&person, "drive");
    refused(
        &person,
        &root,
        &["--no-input", "encrypt", ".", "--permanent"],
        3,
        "--yes",
    );
}

#[test]
fn what_cannot_be_encrypted_whole_is_not_encrypted_at_all() {
    let person = person();
    let encrypt = ["encrypt", ".", "--permanent", "--yes"];

    let site = person.repository("site", v2::NewKind::Site(SiteEngine::Astro));
    refused(&person, &site, &encrypt, 2, "never encrypted");

    let root = plain(&person, "staged");
    write(&root, "a.md", b"staged\n");
    git(&root, &["add", "a.md"]);
    refused(&person, &root, &encrypt, 2, "staged");

    let root = plain(&person, "dirty");
    write(&root, "a.md", b"changed\n");
    refused(
        &person,
        &root,
        &["encrypt", ".", "--permanent", "--yes", "--commit"],
        2,
        "clean working tree",
    );

    let root = plain(&person, "ignored");
    write(&root, ".gitignore", b"build/\n.fjord/local/\n.DS_Store\n");
    commit_all(&root, "Ignore");
    write(&root, ".DS_Store", b"noise");
    write(&root, "build/out", b"x");
    refused(&person, &root, &encrypt, 2, "build/");

    let root = plain(&person, "aged");
    write(&root, "old.age", b"x");
    commit_all(&root, "Old");
    refused(&person, &root, &encrypt, 2, "E301");

    let root = plain(&person, "nested");
    write(&root, "vendor/.git", b"gitdir: elsewhere\n");
    refused(&person, &root, &encrypt, 2, "git repository of its own");

    let root = plain(&person, "keys");
    let other = common::person();
    refused(
        &person,
        &root,
        &[
            "encrypt",
            ".",
            "--permanent",
            "--yes",
            "--recipient",
            &other.recipient,
        ],
        2,
        "none of your identities",
    );
    refused(
        &person,
        &root,
        &[
            "encrypt",
            ".",
            "--permanent",
            "--yes",
            "--recipient",
            &person.recipient,
            "--recipient",
            &other.recipient,
        ],
        2,
        "one recipient",
    );
}

#[test]
fn a_conversion_with_a_commit_starts_from_a_clean_tree() {
    let person = person();
    let root = with_documents(&person);
    person.seal(&root, "a.md", b"changed, not committed\n");
    refused(
        &person,
        &root,
        &["decrypt", ".", "--permanent", "--yes", "--commit"],
        2,
        "clean working tree",
    );
}

#[cfg(unix)]
#[test]
fn a_repository_with_a_link_is_not_encrypted() {
    let person = person();
    let root = plain(&person, "linked");
    std::os::unix::fs::symlink("a.md", root.join("link.md")).expect("link");
    commit_all(&root, "Link");
    refused(
        &person,
        &root,
        &["encrypt", ".", "--permanent", "--yes"],
        2,
        "symbolic link",
    );
}

#[test]
fn encrypting_reads_an_identity_from_stdin_once() {
    use std::io::Write;
    use std::process::Stdio;
    let person = person();
    let root = plain(&person, "drive");
    let identity = person.identity_text();
    let mut child = person
        .command(&root)
        .args([
            "--identity",
            "-",
            "encrypt",
            ".",
            "--permanent",
            "--yes",
            "--recipient",
        ])
        .arg(&person.recipient)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(identity.as_bytes())
        .expect("write");
    let output = child.wait_with_output().expect("run");
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert!(root.join("a.md.age").is_file() && !root.join("a.md").exists());
}

#[test]
fn no_payload_is_decrypted_to_a_name_git_keeps_for_itself() {
    let person = person();
    let root = with_documents(&person);
    person.seal(&root, "deep/.git", b"gitdir: elsewhere\n");
    refused(&person, &root, &["decrypt", "."], 2, "holds no documents");
}

/// git names paths from its own top level, which need not be the Fjord repository's.
#[test]
fn a_checkout_git_would_see_is_undone_below_a_larger_git_repository() {
    let person = person();
    let root = person.plaintext("outer/inner");
    std::fs::remove_dir_all(root.join(".git")).expect("remove");
    let outer = person.temp.path().join("outer");
    git(&outer, &["init", "-q", "-b", "main"]);
    person.ok(&root, &["encrypt", ".", "--permanent", "--yes"]);
    person.seal(&root, "a.md", b"a\n");
    write(&root, "a.md", b"committed in the clear once\n");
    git(&outer, &["add", "-A"]);
    git(&outer, &["add", "-f", "inner/a.md"]);
    git(&outer, &["commit", "-q", "-m", "A mistake"]);
    std::fs::remove_file(root.join("a.md")).expect("remove");

    let output = person.run(&root, &["decrypt", "."]);
    assert_eq!(code(&output), 2, "{}{}", out(&output), err(&output));
    assert!(
        err(&output).contains("git would not ignore"),
        "{}",
        err(&output)
    );
    assert!(!root.join("a.md").exists());
}

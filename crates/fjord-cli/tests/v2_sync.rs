// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `fjord sync` in a version 2 repository (spec §9.1): payloads are merged as plaintext and sealed to the one
//! recipient, both versions survive what cannot be merged, and a merge that would commit something wrong is undone.
//!
//! Every test uses a real remote and two real clones.

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;

use common::*;
use fjord_core::crypto;

/// A person's repository, pushed to a bare remote and cloned once more.
struct World {
    person: Person,
    first: PathBuf,
    second: PathBuf,
}

fn shared(person: Person, first: PathBuf) -> World {
    let remote = person.temp.path().join("remote.git");
    git(
        person.temp.path(),
        &["init", "-q", "--bare", "-b", "main", "remote.git"],
    );
    git(
        &first,
        &["remote", "add", "origin", &remote.to_string_lossy()],
    );
    git(&first, &["push", "-q", "-u", "origin", "main"]);
    git(person.temp.path(), &["clone", "-q", "remote.git", "second"]);
    let second = person.temp.path().join("second");
    World {
        person,
        first,
        second,
    }
}

/// An encrypted repository holding `notes.md`, in both clones.
fn world() -> World {
    let person = person();
    let first = person.encrypted("first");
    person.seal(&first, "notes.md", b"one\ntwo\nthree\nfour\nfive\n");
    commit_all(&first, "Notes");
    shared(person, first)
}

impl World {
    /// Write `notes.md` in a clone, as an edit made there.
    fn edit(&self, root: &Path, text: &str) {
        self.person.seal(root, "notes.md", text.as_bytes());
    }

    fn notes(&self, root: &Path) -> String {
        self.person.open_text(root, "notes.md.age")
    }

    fn sync(&self, root: &Path) -> (i32, String) {
        let output = self.person.run(root, &["sync"]);
        (code(&output), format!("{}{}", out(&output), err(&output)))
    }

    fn synced(&self, root: &Path) {
        let (code, said) = self.sync(root);
        assert_eq!(code, 0, "{said}");
    }
}

fn payloads(root: &Path) -> Vec<String> {
    files(root)
        .into_iter()
        .filter(|path| path.ends_with(".age"))
        .collect()
}

fn head(root: &Path) -> String {
    git(root, &["rev-parse", "HEAD"])
}

fn ahead(root: &Path) -> String {
    git(root, &["rev-list", "--count", "origin/main..HEAD"])
        .trim()
        .to_string()
}

/// The merge was undone: nothing is in progress, nothing is left over, nothing was pushed.
fn undone(root: &Path) {
    assert!(
        !root.join(".git/MERGE_HEAD").exists(),
        "a merge is in progress"
    );
    assert_eq!(git(root, &["status", "--porcelain"]), "");
    assert_ne!(ahead(root), "0", "something was pushed");
}

#[test]
fn divergent_edits_to_an_encrypted_document_are_merged() {
    let world = world();
    world.edit(&world.first, "ONE\ntwo\nthree\nfour\nfive\n");
    world.synced(&world.first);
    world.edit(&world.second, "one\ntwo\nthree\nfour\nFIVE\n");

    let (code, said) = world.sync(&world.second);
    assert_eq!(code, 0, "{said}");
    assert!(said.contains("merged"), "{said}");
    assert_eq!(world.notes(&world.second), "ONE\ntwo\nthree\nfour\nFIVE\n");
    assert_eq!(payloads(&world.second), ["notes.md.age"]);
    assert_eq!(
        crypto::recipient_stanzas(&read(&world.second, "notes.md.age")),
        Some(vec!["X25519".to_string()])
    );
    assert_eq!(
        world
            .person
            .run(&world.second, &["verify", "--strict"])
            .status
            .code(),
        Some(0)
    );

    world.synced(&world.first);
    assert_eq!(world.notes(&world.first), "ONE\ntwo\nthree\nfour\nFIVE\n");
}

#[test]
fn what_cannot_be_merged_is_kept_both_ways_and_not_pushed() {
    let world = world();
    world.edit(&world.first, "theirs\n");
    world.synced(&world.first);
    world.edit(&world.second, "ours\n");

    let (code, said) = world.sync(&world.second);
    assert_eq!(code, 1, "{said}");
    let both = payloads(&world.second);
    assert_eq!(both.len(), 2, "{both:?}");
    assert_eq!(world.notes(&world.second), "ours\n");
    let copy = both
        .iter()
        .find(|path| *path != "notes.md.age")
        .expect("the copy");
    assert!(
        copy.starts_with("notes.conflict-") && copy.ends_with(".md.age"),
        "{copy}"
    );
    assert_eq!(world.person.open_text(&world.second, copy), "theirs\n");
    assert_ne!(ahead(&world.second), "0");
    assert_eq!(
        world
            .person
            .run(&world.second, &["verify", "--strict"])
            .status
            .code(),
        Some(0)
    );
}

#[test]
fn documents_named_by_id_merge_and_are_kept_both_ways() {
    let person = person();
    let first = person.encrypted_by_id("first");
    person.ok(&first, &["new", "plan", "--no-edit"]);
    commit_all(&first, "Plan");
    let world = shared(person, first);
    let payload = payloads(&world.first)[0].clone();
    let edit = |root: &Path, change: &dyn Fn(String) -> String| {
        world.person.ok(root, &["decrypt", "."]);
        let new = change(text(root, "plan.md"));
        write(root, "plan.md", new.as_bytes());
        world.person.ok(root, &["encrypt", "."]);
    };

    edit(&world.first, &|text| {
        text.replace("title: plan", "title: theirs")
    });
    world.synced(&world.first);
    edit(&world.second, &|text| format!("{text}ours\n"));
    world.synced(&world.second);
    let merged = world.person.ok(&world.second, &["decrypt", &payload]);
    assert!(
        merged.contains("title: theirs") && merged.ends_with("ours\n"),
        "{merged}"
    );

    world.synced(&world.first);
    edit(&world.first, &|text| {
        text.replace("title: theirs", "title: first")
    });
    world.synced(&world.first);
    edit(&world.second, &|text| {
        text.replace("title: theirs", "title: second")
    });
    let (code, said) = world.sync(&world.second);
    assert_eq!(code, 1, "{said}");
    assert_eq!(payloads(&world.second).len(), 2);
    assert_eq!(
        world
            .person
            .run(&world.second, &["verify", "--strict"])
            .status
            .code(),
        Some(0)
    );
}

#[test]
fn a_plaintext_repository_merges_the_same_way() {
    let person = person();
    let first = person.plaintext("first");
    write(&first, "notes.md", b"one\ntwo\nthree\n");
    commit_all(&first, "Notes");
    let world = shared(person, first);
    write(&world.first, "notes.md", b"ONE\ntwo\nthree\n");
    world.synced(&world.first);
    write(&world.second, "notes.md", b"one\ntwo\nTHREE\n");
    world.synced(&world.second);
    assert_eq!(text(&world.second, "notes.md"), "ONE\ntwo\nTHREE\n");
}

#[test]
fn sync_commits_nothing_while_the_repository_is_not_safe_to_commit() {
    let world = world();
    let root = world.first.clone();
    let refused = |expected: i32, said: &str| {
        let before = (head(&root), digest(&root));
        let (code, output) = world.sync(&root);
        assert_eq!(code, expected, "{output}");
        assert!(output.contains(said), "{output}");
        assert_eq!((head(&root), digest(&root)), before);
    };

    world.person.ok(&root, &["decrypt", "."]);
    refused(1, "checked out");
    world.person.ok(&root, &["encrypt", "."]);

    write(&root, "code/.gitignore", b"!*\n");
    write(&root, "code/key.txt", b"in the clear\n");
    refused(1, "code/key.txt");
    std::fs::remove_dir_all(root.join("code")).expect("remove");

    let guard = read(&root, ".gitignore");
    write(&root, ".gitignore", b".fjord/local/\n");
    refused(1, "E208");
    write(&root, ".gitignore", &guard);

    write(&root, ".gitattributes", b"* text=auto eol=lf\n");
    refused(2, "*.age binary -diff -merge");
}

#[test]
fn files_kept_in_the_clear_merge_as_text_or_the_merge_is_undone() {
    let world = world();
    let readme = text(&world.first, "README.md");
    write(
        &world.first,
        "README.md",
        format!("# First\n{readme}").as_bytes(),
    );
    world.synced(&world.first);
    write(
        &world.second,
        "README.md",
        format!("{readme}Second\n").as_bytes(),
    );
    world.synced(&world.second);
    let merged = text(&world.second, "README.md");
    assert!(
        merged.starts_with("# First\n") && merged.ends_with("Second\n"),
        "{merged}"
    );

    world.synced(&world.first);
    let manifest = text(&world.first, "fjord.json");
    let renamed =
        |to: &str| manifest.replace("\"name\": \"first\"", &format!("\"name\": \"{to}\""));
    write(&world.first, "fjord.json", renamed("theirs").as_bytes());
    world.synced(&world.first);
    write(&world.second, "fjord.json", renamed("ours").as_bytes());
    let (code, said) = world.sync(&world.second);
    assert_eq!(code, 1, "{said}");
    undone(&world.second);
    assert_eq!(text(&world.second, "fjord.json"), renamed("ours"));
    assert_eq!(
        text(&world.second, ".fjord/local/conflicts/fjord.json"),
        renamed("theirs")
    );
    // No copy beside it: that would be a file in the clear.
    assert_eq!(
        world
            .person
            .run(&world.second, &["verify", "--strict"])
            .status
            .code(),
        Some(0)
    );
}

#[test]
fn a_change_of_encryption_on_one_side_is_not_merged() {
    let person = person();
    let first = person.plaintext("first");
    write(&first, "notes.md", b"notes\n");
    commit_all(&first, "Notes");
    let world = shared(person, first);
    world.person.ok(
        &world.first,
        &["encrypt", ".", "--permanent", "--yes", "--commit"],
    );
    world.synced(&world.first);
    write(&world.second, "notes.md", b"edited\n");

    let (code, said) = world.sync(&world.second);
    assert_eq!(code, 1, "{said}");
    assert!(
        said.contains("whether the repository is encrypted"),
        "{said}"
    );
    undone(&world.second);
    assert_eq!(text(&world.second, "notes.md"), "edited\n");
}

#[test]
fn a_merge_that_would_commit_a_file_in_the_clear_is_undone() {
    let world = world();
    write(&world.first, "leaked.md", b"in the clear\n");
    git(&world.first, &["add", "-f", "leaked.md"]);
    git(&world.first, &["commit", "-q", "-m", "A mistake"]);
    git(&world.first, &["push", "-q"]);
    world.person.seal(&world.second, "other.md", b"x\n");

    let (code, said) = world.sync(&world.second);
    assert_eq!(code, 1, "{said}");
    assert!(said.contains("leaked.md"), "{said}");
    undone(&world.second);
    assert!(!world.second.join("leaked.md").exists());
}

#[test]
fn without_the_key_both_versions_are_kept_as_they_are() {
    let world = world();
    world.edit(&world.first, "theirs\n");
    world.synced(&world.first);
    world.edit(&world.second, "ours\n");
    let theirs = read(&world.first, "notes.md.age");
    let nobody = common::person();

    let output = nobody.run(&world.second, &["sync"]);
    assert_eq!(code(&output), 1, "{}{}", out(&output), err(&output));
    let copy = payloads(&world.second)
        .into_iter()
        .find(|path| path != "notes.md.age")
        .expect("the copy");
    assert_eq!(read(&world.second, &copy), theirs);
    assert_eq!(world.notes(&world.second), "ours\n");
}

/// Someone whose key opens the documents but is not the repository's can write no merged version: both are kept.
#[test]
fn a_key_that_opens_but_is_not_the_repositorys_merges_nothing() {
    let world = world();
    let reader = common::person();
    let both = crypto::parse_recipients(&format!(
        "{}\n{}\n",
        world.person.recipient, reader.recipient
    ))
    .expect("recipients");
    let shared_by = |root: &Path, text: &str| {
        let payload = crypto::encrypt(text.as_bytes(), &both, false).expect("encrypt");
        write(root, "notes.md.age", &payload);
    };
    // The version both start from opens with the reader's key too, so that a merge could be made.
    shared_by(&world.first, "one\ntwo\nthree\n");
    world.synced(&world.first);
    world.synced(&world.second);
    shared_by(&world.first, "ONE\ntwo\nthree\n");
    world.synced(&world.first);
    shared_by(&world.second, "one\ntwo\nTHREE\n");

    let output = reader.run(&world.second, &["sync"]);
    assert_eq!(code(&output), 1, "{}{}", out(&output), err(&output));
    assert_eq!(payloads(&world.second).len(), 2);
}

#[test]
fn a_newer_version_on_the_remote_is_not_merged_into() {
    let world = world();
    let manifest = text(&world.first, "fjord.json").replace("\"fjord\": 2", "\"fjord\": 3");
    write(&world.first, "fjord.json", manifest.as_bytes());
    git(&world.first, &["commit", "-q", "-am", "A newer Fjord"]);
    git(&world.first, &["push", "-q"]);
    world.edit(&world.second, "ours\n");

    let (code, said) = world.sync(&world.second);
    assert_eq!(code, 1, "{said}");
    assert!(said.contains("not a version 2 manifest"), "{said}");
    undone(&world.second);
}

// --- A key replaced on one side --------------------------------------------------

/// Replace the repository's key in `root`, as another client would: a new identity, every payload encrypted to it,
/// and `fjord.json` naming it. Returns the new identity file's text.
fn replace_key(world: &World, root: &Path) -> String {
    let path = world.person.temp.path().join("new-identity.txt");
    let output = Command::new(env!("CARGO_BIN_EXE_fjord"))
        .args(["key", "new", "--json", "--out"])
        .arg(&path)
        .env("NO_COLOR", "1")
        .output()
        .expect("key new");
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).expect("json");
    let recipient = report["recipient"].as_str().expect("recipient");
    let to = crypto::one_recipient(recipient).expect("a recipient");
    for payload in payloads(root) {
        let plaintext = world.person.open(root, &payload);
        write(
            root,
            &payload,
            &crypto::encrypt(&plaintext, &to, false).expect("encrypt"),
        );
    }
    let manifest = text(root, "fjord.json").replace(&world.person.recipient, recipient);
    write(root, "fjord.json", manifest.as_bytes());
    std::fs::read_to_string(path).expect("the new identity")
}

/// Every payload of `root` opens with the new key alone.
fn all_under(root: &Path, identity: &str) {
    let manifest: serde_json::Value =
        serde_json::from_slice(&read(root, "fjord.json")).expect("json");
    let recipient = manifest["encryption"]["recipient"]
        .as_str()
        .expect("recipient");
    let alone = crypto::identity_for(identity, recipient).expect("the repository's key");
    for payload in payloads(root) {
        assert!(
            crypto::decrypt(&read(root, &payload), &alone).is_ok(),
            "{payload} is under another key"
        );
    }
}

/// Put both keys in the person's identity file.
fn learn(world: &World, new: &str) {
    let both = format!("{new}{}", world.person.identity_text());
    std::fs::write(world.person.identity(), both).expect("write");
}

#[test]
fn what_was_written_under_the_old_key_is_sealed_to_the_new_one() {
    let world = world();
    let new = replace_key(&world, &world.first);
    git(&world.first, &["add", "-A"]);
    git(&world.first, &["commit", "-q", "-m", "Replace the key"]);
    git(&world.first, &["push", "-q"]);
    // Meanwhile, with the old key: a new document, and an edit of one the replacement rewrote.
    world.person.seal(&world.second, "added.md", b"added\n");
    world.edit(&world.second, "ONE\ntwo\nthree\nfour\nfive\n");

    // Without the new key nothing is merged.
    let (code, said) = world.sync(&world.second);
    assert_eq!(code, 1, "{said}");
    assert!(said.contains("replaced"), "{said}");
    undone(&world.second);

    learn(&world, &new);
    let (code, said) = world.sync(&world.second);
    assert_eq!(code, 0, "{said}");
    assert!(said.contains("added.md.age encrypted again"), "{said}");
    all_under(&world.second, &new);
    assert_eq!(
        world.person.open_text(&world.second, "added.md.age"),
        "added\n"
    );
    assert_eq!(world.notes(&world.second), "ONE\ntwo\nthree\nfour\nfive\n");
}

#[test]
fn what_the_other_side_wrote_is_sealed_to_the_key_replaced_here() {
    let world = world();
    world.person.seal(&world.first, "theirs.md", b"theirs\n");
    world.synced(&world.first);
    let new = replace_key(&world, &world.second);
    learn(&world, &new);

    let (code, said) = world.sync(&world.second);
    assert_eq!(code, 0, "{said}");
    all_under(&world.second, &new);
    assert_eq!(
        world.person.open_text(&world.second, "theirs.md.age"),
        "theirs\n"
    );
}

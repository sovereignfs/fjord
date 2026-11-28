// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `fjord key show` and `key replace` in a version 2 repository: one identity, and a replacement that never leaves a
//! file nothing opens, and says that it revokes nothing (spec §11.4).

mod common;

use std::path::{Path, PathBuf};

use common::*;
use fjord_core::crypto;

fn with_documents(person: &Person) -> PathBuf {
    let root = person.encrypted("private");
    person.seal(&root, "a.md", b"a\n");
    person.seal(&root, "deep/b.md", b"b\n");
    commit_all(&root, "Documents");
    root
}

fn recipient(root: &Path) -> String {
    let manifest: serde_json::Value =
        serde_json::from_slice(&read(root, "fjord.json")).expect("json");
    manifest["encryption"]["recipient"]
        .as_str()
        .expect("recipient")
        .to_string()
}

fn opens_under(root: &Path, identity: &str, recipient: &str, payload: &str) -> bool {
    let alone = crypto::identity_for(identity, recipient).expect("the key");
    crypto::decrypt(&read(root, payload), &alone).is_ok()
}

#[test]
fn show_prints_public_keys_and_never_a_secret() {
    let person = person();
    let root = with_documents(&person);
    let shown = person.ok(&root, &["key", "show"]);
    assert!(
        shown.contains(&person.recipient) && shown.contains("this repository's key"),
        "{shown}"
    );
    assert!(!shown.contains("AGE-SECRET-KEY"), "{shown}");
    let report: serde_json::Value =
        serde_json::from_str(&person.ok(&root, &["--json", "key", "show"])).expect("json");
    assert_eq!(report["held"], true);
    assert_eq!(report["keys"], serde_json::json!([person.recipient]));

    let somebody = common::person();
    let shown = somebody.ok(&root, &["key", "show"]);
    assert!(
        shown.contains("None of these is the repository's key"),
        "{shown}"
    );
}

#[test]
fn replacing_the_key_encrypts_every_file_to_a_new_one_and_keeps_the_old() {
    let person = person();
    let root = with_documents(&person);
    let old_text = person.identity_text();
    let old_commit = git(&root, &["rev-parse", "HEAD"]);
    let before = commits(&root);

    // Said even with --yes and --quiet.
    let output = person.run(&root, &["--quiet", "key", "replace", "--yes"]);
    assert_eq!(code(&output), 0, "{}", err(&output));
    let said = format!("{}{}", out(&output), err(&output));
    assert!(said.contains("revokes nothing"), "{said}");
    assert!(!said.contains("AGE-SECRET-KEY"), "{said}");

    let new = recipient(&root);
    assert_ne!(new, person.recipient);
    let identity = person.identity_text();
    assert!(
        identity.ends_with(&old_text),
        "the old key is not kept as it was"
    );
    assert_eq!(
        crypto::x25519_public_keys(&identity),
        [new.clone(), person.recipient.clone()]
    );
    for payload in ["a.md.age", "deep/b.md.age"] {
        assert!(opens_under(&root, &identity, &new, payload), "{payload}");
        assert!(
            !opens_under(&root, &identity, &person.recipient, payload),
            "{payload}"
        );
    }
    assert_eq!(commits(&root), before + 1);
    assert_eq!(git(&root, &["status", "--porcelain"]), "");
    assert_eq!(code(&person.run(&root, &["verify", "--strict"])), 0);
    // The history still opens with the old key, and only the file keeps it.
    git(&root, &["checkout", "-q", old_commit.trim()]);
    assert!(opens_under(&root, &identity, &person.recipient, "a.md.age"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(person.identity())
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");
    }
}

#[test]
fn replacing_a_key_needs_a_yes() {
    let person = person();
    let root = with_documents(&person);
    let before = (digest(&root), person.identity_text());
    let output = person.run(&root, &["--no-input", "key", "replace"]);
    assert_eq!(code(&output), 3, "{}", err(&output));
    assert_eq!((digest(&root), person.identity_text()), before);
}

#[test]
fn a_key_is_replaced_only_where_nothing_could_be_lost() {
    let person = person();
    let root = with_documents(&person);
    let refused = |root: &Path, arguments: &[&str], expected: i32, said: &str| {
        let before = (digest(root), person.identity_text());
        let mut all = vec!["key", "replace", "--yes"];
        all.extend(arguments);
        let output = person.run(root, &all);
        assert_eq!(code(&output), expected, "{}{}", out(&output), err(&output));
        assert!(err(&output).contains(said), "{}", err(&output));
        assert_eq!((digest(root), person.identity_text()), before, "{said}");
    };

    refused(&root, &["--identity", "-"], 2, "stdin");

    let inside = root.join(".fjord/local/identity.txt");
    write(
        &root,
        ".fjord/local/identity.txt",
        person.identity_text().as_bytes(),
    );
    refused(
        &root,
        &["--identity", &inside.to_string_lossy()],
        2,
        "never stored",
    );
    std::fs::remove_file(inside).expect("remove");

    person.seal(&root, "a.md", b"not committed\n");
    refused(&root, &[], 2, "commit your changes");
    commit_all(&root, "Commit");

    let somebody = common::person();
    refused(
        &root,
        &["--identity", &somebody.identity().to_string_lossy()],
        2,
        "does not hold",
    );

    person.ok(&root, &["decrypt", "."]);
    refused(&root, &[], 2, "checked out");
    person.ok(&root, &["encrypt", "."]);

    let theirs = crypto::one_recipient(&somebody.recipient).expect("a recipient");
    write(
        &root,
        "theirs.md.age",
        &crypto::encrypt(b"x", &theirs, false).expect("encrypt"),
    );
    commit_all(&root, "Somebody else's");
    refused(&root, &[], 2, "theirs.md.age does not open");

    std::fs::remove_file(root.join("theirs.md.age")).expect("remove");
    commit_all(&root, "Remove it");
    // A payload git was told not to mention is not in the history, so it could not be restored.
    git(&root, &["config", "status.showUntrackedFiles", "no"]);
    person.seal(&root, "unseen.md", b"x\n");
    refused(&root, &[], 2, "unseen.md.age is not in git's history");

    git(&root, &["config", "--unset", "status.showUntrackedFiles"]);
    std::fs::remove_file(root.join("unseen.md.age")).expect("remove");
    // The guard keeps git from seeing a file in the clear, so it is looked for.
    write(&root, "stray.md", b"x\n");
    refused(&root, &[], 1, "stray.md");
    std::fs::remove_file(root.join("stray.md")).expect("remove");

    let bare = person.encrypted("no-git");
    std::fs::remove_dir_all(bare.join(".git")).expect("remove");
    refused(&bare, &[], 2, "not a git repository");

    let plain = person.plaintext("drive");
    refused(&plain, &[], 2, "not encrypted");
}

#[cfg(unix)]
#[test]
fn an_interrupted_replacement_changes_nothing_and_is_finished_with_the_same_key() {
    use std::os::unix::fs::PermissionsExt;
    let person = person();
    let root = with_documents(&person);
    let before = digest(&root);
    let locked = |mode: u32| {
        std::fs::set_permissions(root.join("deep"), std::fs::Permissions::from_mode(mode))
            .expect("chmod");
    };

    // `a.md.age` is rewritten, and then `deep/b.md.age` cannot be.
    locked(0o500);
    let output = person.run(&root, &["key", "replace", "--yes"]);
    locked(0o700);
    assert_eq!(code(&output), 3, "{}{}", out(&output), err(&output));
    assert!(err(&output).contains("restored"), "{}", err(&output));
    assert_eq!(digest(&root), before);
    let keys = crypto::x25519_public_keys(&person.identity_text());
    assert_eq!(keys.len(), 2);

    person.ok(&root, &["key", "replace", "--yes"]);
    assert_eq!(recipient(&root), keys[0]);
    assert_eq!(crypto::x25519_public_keys(&person.identity_text()), keys);
}

#[test]
fn the_version_1_key_commands_say_what_replaces_them() {
    let person = person();
    let root = with_documents(&person);
    let before = digest(&root);
    for arguments in [
        &["key", "add", &person.recipient, "--vault", "x"][..],
        &["key", "remove", &person.recipient, "--vault", "x"],
        &["key", "list"],
    ] {
        let output = person.run(&root, arguments);
        assert_eq!(code(&output), 2, "{arguments:?}: {}", err(&output));
        assert!(
            err(&output).contains("fjord key replace"),
            "{}",
            err(&output)
        );
    }
    assert_eq!(digest(&root), before);
}

#[test]
fn a_replaced_key_reaches_the_other_machine() {
    let person = person();
    let first = with_documents(&person);
    git(
        person.temp.path(),
        &["init", "-q", "--bare", "-b", "main", "remote.git"],
    );
    let remote = person.temp.path().join("remote.git");
    git(
        &first,
        &["remote", "add", "origin", &remote.to_string_lossy()],
    );
    git(&first, &["push", "-q", "-u", "origin", "main"]);
    git(person.temp.path(), &["clone", "-q", "remote.git", "second"]);
    let second = person.temp.path().join("second");

    person.ok(&first, &["key", "replace", "--yes"]);
    person.ok(&first, &["sync"]);
    person.seal(&second, "added.md", b"added\n");
    person.ok(&second, &["sync"]);
    let new = recipient(&second);
    assert!(opens_under(
        &second,
        &person.identity_text(),
        &new,
        "added.md.age"
    ));
}

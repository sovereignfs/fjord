// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The version 2 plaintext guard (spec §6.5), as `git` reads it. `fjord-core` writes it and never runs git, so it is held to
//! git here: from the first commit it lets in the four files an encrypted repository keeps in the clear and its payloads, and
//! nothing else, also after a person's own rules in the root `.gitignore`. A `.gitignore` below the root is read after the
//! root's and can let a file back in; the guard is a safety net and not a lock, and a client checks before it commits.

use std::path::Path;
use std::process::Command;

use fjord_core::scaffold::{self, v2};
use fjord_core::verify::{self, Options};

const RECIPIENT: &str = "age1ql3z7hjy54pw3hyww5ayyfg7zqgvc7w3j2elw8zmrj2kg5sfn9aqmcac8p";

/// Run git in `root`, with no configuration of this machine's.
fn git(root: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "core.excludesFile=/dev/null"])
        .args(arguments)
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("HOME", root)
        .env("XDG_CONFIG_HOME", root.join(".no-config"))
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("create");
    std::fs::write(path, text).expect("write");
}

/// What `git add -A` takes in a repository holding all of these, sorted.
fn staged_after_adding_everything(root: &Path) -> Vec<String> {
    for (path, text) in [
        ("notes/a.md", "in the clear\n"),
        ("notes/a.md.age", "a payload\n"),
        ("notes/README.md", "not the root's\n"),
        ("notes/fjord.json", "not the root's\n"),
        ("deep/er/b.md.age", "a payload\n"),
        ("identity.txt", "AGE-SECRET-KEY-1…\n"),
        (".fjord/local/checkout.json", "{}\n"),
        ("package.json", "{}\n"),
    ] {
        write(root, path, text);
    }
    git(root, &["init", "-q"]);
    git(root, &["add", "-A"]);
    let mut staged: Vec<String> = git(root, &["ls-files"]).lines().map(String::from).collect();
    staged.sort();
    staged
}

const ALLOWED: [&str; 6] = [
    ".gitattributes",
    ".gitignore",
    "README.md",
    "deep/er/b.md.age",
    "fjord.json",
    "notes/a.md.age",
];

#[test]
fn a_new_encrypted_repository_commits_its_four_files_and_payloads_and_nothing_else() {
    let temp = tempfile::tempdir().expect("temporary directory");
    let plan = v2::plan_new(&v2::NewRepository {
        name: "Mine".to_string(),
        generator: "test".to_string(),
        kind: v2::NewKind::Drive(v2::Encryption::To(RECIPIENT.to_string())),
    })
    .expect("a plan");
    scaffold::write(temp.path(), &plan).expect("write");
    assert_eq!(staged_after_adding_everything(temp.path()), ALLOWED);
}

#[test]
fn a_gitignore_below_the_root_can_let_a_file_in_and_verify_sees_it() {
    let temp = tempfile::tempdir().expect("temporary directory");
    let root = temp.path();
    let plan = v2::plan_new(&v2::NewRepository {
        name: "Mine".to_string(),
        generator: "test".to_string(),
        kind: v2::NewKind::Drive(v2::Encryption::To(RECIPIENT.to_string())),
    })
    .expect("a plan");
    scaffold::write(root, &plan).expect("write");
    write(root, "code/.gitignore", "!kept.md\n");
    write(root, "code/kept.md", "in the clear\n");
    git(root, &["init", "-q"]);
    git(root, &["add", "-A"]);
    assert!(
        git(root, &["ls-files"])
            .lines()
            .any(|f| f == "code/kept.md"),
        "git now keeps the root guard from this: say so in spec §6.5 and remove the warning"
    );
    // What a client's check before committing finds (spec §6.5).
    let report = verify::verify(root, &Options::default()).expect("verify");
    let found: Vec<(&str, &str)> = report
        .diagnostics
        .iter()
        .map(|d| (d.code.as_str(), d.path.as_deref().unwrap_or("")))
        .collect();
    assert_eq!(
        found,
        [("E201", "code/.gitignore"), ("E201", "code/kept.md")]
    );
}

#[test]
fn the_guard_added_after_a_persons_rules_wins_over_them() {
    let temp = tempfile::tempdir().expect("temporary directory");
    let root = temp.path();
    // Rules that would let plaintext in, were the guard not after them.
    let own = "!notes/a.md\n!*.md\n!identity.txt\n";
    let guard = v2::guard_added(Some(own)).expect("a change");
    write(root, ".gitignore", &guard.contents);
    for (path, text) in [
        ("fjord.json", "{}\n"),
        (".gitattributes", "*.age binary -diff -merge\n"),
        ("README.md", "# Mine\n"),
    ] {
        write(root, path, text);
    }
    assert_eq!(staged_after_adding_everything(root), ALLOWED);
}

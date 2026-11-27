// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A version 2 repository and the reference `age`: what `fjord` writes to its one recipient `age -d` opens, and what
//! `age -r` writes to it `fjord` reads. This is what backs the claim that `age` alone recovers a repository.
//!
//! If the `age` binary is not installed these tests are skipped rather than failed; CI installs it, so the skip never
//! hides a regression there.

mod common;

use std::io::Write;
use std::process::{Command, Stdio};

use common::*;

/// Guard against the skip silently becoming permanent.
#[test]
fn the_reference_implementation_is_available_in_ci() {
    assert!(
        std::env::var_os("CI").is_none() || age(),
        "CI must have the `age` binary installed: cross-validation is the test that backs the format's recovery promise"
    );
}

fn age() -> bool {
    let found = Command::new("age")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success());
    if !found {
        eprintln!("skipping: the `age` binary is not installed");
    }
    found
}

fn age_opens(person: &Person, payload: &std::path::Path) -> Vec<u8> {
    let output = Command::new("age")
        .arg("-d")
        .arg("-i")
        .arg(person.identity())
        .arg(payload)
        .output()
        .expect("age");
    assert!(output.status.success(), "{}", err(&output));
    output.stdout
}

#[test]
fn what_fjord_writes_age_opens() {
    if !age() {
        return;
    }
    let person = person();
    let root = person.plaintext("drive");
    let bytes: Vec<u8> = (0..=255u8).cycle().take(100_000).collect();
    write(&root, "deep/scan.bin", &bytes);
    commit_all(&root, "Files");
    person.ok(&root, &["encrypt", ".", "--permanent", "--yes"]);
    assert_eq!(age_opens(&person, &root.join("deep/scan.bin.age")), bytes);

    // After a checkout's check-in, too.
    person.ok(&root, &["decrypt", "."]);
    write(&root, "deep/scan.bin", b"edited");
    person.ok(&root, &["encrypt", "."]);
    assert_eq!(
        age_opens(&person, &root.join("deep/scan.bin.age")),
        b"edited"
    );
}

#[test]
fn what_age_writes_to_the_recipient_fjord_reads() {
    if !age() {
        return;
    }
    let person = person();
    let root = person.encrypted("private");
    let mut child = Command::new("age")
        .args(["-r", &person.recipient, "-o"])
        .arg(root.join("note.md.age"))
        .stdin(Stdio::piped())
        .spawn()
        .expect("age");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"written by age\n")
        .expect("write");
    assert!(child.wait().expect("age").success());

    assert_eq!(
        person.ok(&root, &["decrypt", "note.md.age"]),
        "written by age\n"
    );
    assert_eq!(code(&person.run(&root, &["verify", "--strict"])), 0);
    person.ok(&root, &["decrypt", "."]);
    assert_eq!(text(&root, "note.md"), "written by age\n");
}

#[test]
fn age_and_tar_recover_a_file_named_by_id_under_its_name() {
    if !age() {
        return;
    }
    let person = person();
    let root = person.encrypted_by_id("private");
    person.ok(&root, &["new", "work/my plan", "--no-edit"]);
    let payload = files(&root)
        .into_iter()
        .find(|path| path.ends_with(".age"))
        .expect("a payload");
    let archive = age_opens(&person, &root.join(payload));

    let unpacked = person.temp.path().join("unpacked");
    std::fs::create_dir_all(&unpacked).expect("create");
    let mut child = Command::new("tar")
        .args(["-x", "-C"])
        .arg(&unpacked)
        .args(["-f", "-"])
        .stdin(Stdio::piped())
        .spawn()
        .expect("tar");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(&archive)
        .expect("write");
    assert!(child.wait().expect("tar").success());
    assert!(text(&unpacked, "my plan.md").contains("title: my plan"));
}

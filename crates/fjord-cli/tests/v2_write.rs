// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `fjord new`, `open` and one file's `encrypt` and `decrypt` in a version 2 repository. An encrypted one is written
//! only to its one recipient (spec §6.2) and never holds plaintext (§6.5).

mod common;

use common::*;
use fjord_core::scaffold::{v2, SiteEngine};

const CLEAR: [&str; 4] = [".gitattributes", ".gitignore", "README.md", "fjord.json"];

/// The files of an encrypted repository, `.fjord/` left out, that are neither payloads nor the four spec §6.5 names.
fn in_the_clear(root: &std::path::Path) -> Vec<String> {
    files(root)
        .into_iter()
        .filter(|path| !path.ends_with(".age") && !path.starts_with(".fjord/"))
        .filter(|path| !CLEAR.contains(&path.as_str()))
        .collect()
}

fn only_payload(root: &std::path::Path) -> String {
    let payloads: Vec<String> = files(root)
        .into_iter()
        .filter(|path| path.ends_with(".age"))
        .collect();
    assert_eq!(payloads.len(), 1, "{payloads:?}");
    payloads[0].clone()
}

fn conforms(person: &Person, root: &std::path::Path) {
    let said = person.ok(root, &["verify", "--strict"]);
    assert!(said.contains("0 errors, 0 warnings"), "{said}");
}

// --- new ---------------------------------------------------------------------

#[test]
fn a_new_document_in_a_plaintext_repository_is_a_file() {
    let person = person();
    let root = person.plaintext("drive");
    person.ok(&root, &["new", "work/plan", "--no-edit"]);
    assert!(text(&root, "work/plan.md").contains("title: plan"));
    conforms(&person, &root);
}

#[test]
fn a_new_document_in_an_encrypted_repository_is_only_ever_a_payload() {
    let person = person();
    let root = person.encrypted("private");
    person.ok(&root, &["new", "work/plan", "--no-edit"]);
    assert_eq!(only_payload(&root), "work/plan.md.age");
    assert_eq!(in_the_clear(&root), Vec::<String>::new());
    assert!(person
        .open_text(&root, "work/plan.md.age")
        .contains("title: plan"));
    conforms(&person, &root);

    let again = person.run(&root, &["new", "work/plan", "--no-edit"]);
    assert_eq!(code(&again), 2, "{}", err(&again));
}

#[test]
fn nothing_is_written_to_an_encrypted_repository_without_its_key() {
    let owner = person();
    let root = owner.encrypted("private");
    let before = digest(&root);

    let somebody = person();
    let output = somebody.run(&root, &["new", "plan", "--no-edit"]);
    assert_eq!(code(&output), 2, "{}", err(&output));
    assert!(
        err(&output).contains("none of your identities"),
        "{}",
        err(&output)
    );

    std::fs::remove_file(somebody.identity()).expect("remove");
    let output = somebody.run(&root, &["new", "plan", "--no-edit"]);
    assert_eq!(code(&output), 3, "{}", err(&output));
    assert_eq!(digest(&root), before);
}

#[test]
fn the_identity_can_arrive_on_stdin() {
    use std::io::Write;
    use std::process::Stdio;
    let person = person();
    let root = person.encrypted("private");
    let text_ = person.identity_text();
    std::fs::remove_file(person.identity()).expect("remove");
    let mut child = person
        .command(&root)
        .args(["--identity", "-", "new", "plan", "--no-edit"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(text_.as_bytes())
        .expect("write");
    let output = child.wait_with_output().expect("run");
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert_eq!(only_payload(&root), "plan.md.age");
}

#[test]
fn where_files_are_named_by_id_a_new_document_is_too() {
    let person = person();
    let root = person.encrypted_by_id("private");
    person.ok(&root, &["new", "work/plan", "--no-edit"]);
    let payload = only_payload(&root);
    let id = payload
        .strip_prefix("work/")
        .and_then(|name| name.strip_suffix(".age"))
        .expect("an id for a name");
    assert_eq!(id.len(), 26, "{payload}");
    // The name is inside the container.
    let read = person.ok(&root, &["ls", "-R", "--long"]);
    assert!(read.contains("plan.md"), "{read}");
    conforms(&person, &root);
    // The same name again is refused, though its file would have another id.
    let again = person.run(&root, &["new", "work/Plan", "--no-edit"]);
    assert_eq!(code(&again), 2, "{}", err(&again));
    assert_eq!(only_payload(&root), payload);
}

#[test]
fn a_document_stays_inside_a_sites_content() {
    let person = person();
    let root = person.repository("site", v2::NewKind::Site(SiteEngine::Astro));
    let output = person.run(&root, &["new", "notes", "--no-edit"]);
    assert_eq!(code(&output), 2, "{}", err(&output));
    assert!(
        err(&output).contains("content directory, content"),
        "{}",
        err(&output)
    );
    assert!(!root.join("notes.md").exists());

    for refused in [".fjord/notes", "content/.git/notes"] {
        let output = person.run(&root, &["new", refused, "--no-edit"]);
        assert_eq!(code(&output), 2, "{refused}: {}", err(&output));
        assert!(!root.join(format!("{refused}.md")).exists());
    }

    person.ok(&root, &["new", "--title", "On Paper", "--no-edit"]);
    assert!(text(&root, "content/posts/on-paper.md").contains("title: On Paper"));
    person.ok(
        &root,
        &["new", "--title", "On Paper", "--draft", "--no-edit"],
    );
    assert!(text(&root, "content/posts/on-paper-2.md").contains("draft: true"));
    conforms(&person, &root);
}

#[test]
fn a_jekyll_site_whose_content_is_its_posts_gets_them_there() {
    let person = person();
    let root = person.repository("site", v2::NewKind::Site(SiteEngine::Jekyll));
    let manifest = text(&root, "fjord.json").replace(
        "\"content\": \"content\"",
        "\"content\": \"content/_posts\"",
    );
    write(&root, "fjord.json", manifest.as_bytes());

    let date = "2026-11-02T08:14:00+05:30";
    person.ok(
        &root,
        &["new", "--title", "Paper", "--date", date, "--no-edit"],
    );
    assert!(root.join("content/_posts/2026-11-02-paper.md").is_file());
    let draft = person.run(&root, &["new", "--title", "Paper", "--draft", "--no-edit"]);
    assert_eq!(code(&draft), 2, "{}", err(&draft));
    assert!(err(&draft).contains("_drafts"), "{}", err(&draft));
}

#[test]
fn a_journal_files_an_entry_by_its_date_and_numbers_a_second() {
    let person = person();
    let to = v2::Encryption::To(person.recipient.clone());
    let root = person.repository("journal", v2::NewKind::Journal(to));
    let date = "2026-11-02T08:14:00+05:30";
    person.ok(&root, &["new", "--date", date, "--no-edit"]);
    person.ok(&root, &["new", "--date", date, "--no-edit"]);
    // An encrypted journal names its files by id (spec §11.2): the entry's own name is inside, and the second's differs,
    // so that a checkout can write both.
    let payloads: Vec<String> = files(&root)
        .into_iter()
        .filter(|path| path.ends_with(".age"))
        .collect();
    assert_eq!(payloads.len(), 2, "{payloads:?}");
    assert!(
        payloads.iter().all(|path| path.starts_with("2026-11-02/")),
        "{payloads:?}"
    );
    let listed = person.ok(&root, &["ls", "-R", "--long"]);
    assert!(
        listed.contains("08-14.md") && listed.contains("08-14-2.md"),
        "{listed}"
    );
    assert_eq!(in_the_clear(&root), Vec::<String>::new());
    conforms(&person, &root);
}

// --- open --------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn an_edit_is_sealed_again_and_committed_alone() {
    let person = person();
    let root = person.encrypted("private");
    person.seal(&root, "work/plan.md", b"one\n");
    person.seal(&root, "other.md", b"x\n");
    commit_all(&root, "Documents");
    person.seal(&root, "other.md", b"changed, not committed\n");
    let editor = person.editor("append", "echo two >> \"$1\"");

    let said = person.ok(
        &root,
        &["open", "work/plan.md", "--editor", &editor, "--commit"],
    );
    assert!(said.contains("committed"), "{said}");
    assert_eq!(person.open_text(&root, "work/plan.md.age"), "one\ntwo\n");
    assert_eq!(in_the_clear(&root), Vec::<String>::new());
    assert_eq!(
        git(&root, &["show", "--name-only", "--format=", "HEAD"]),
        "work/plan.md.age\n"
    );

    let unchanged = read(&root, "work/plan.md.age");
    let look = person.editor("look", "true");
    person.ok(&root, &["open", "work/plan.md", "--editor", &look]);
    assert_eq!(read(&root, "work/plan.md.age"), unchanged);
}

#[cfg(unix)]
#[test]
fn an_id_named_document_is_opened_inside_its_container() {
    let person = person();
    let root = person.encrypted_by_id("private");
    person.ok(&root, &["new", "plan", "--no-edit"]);
    let payload = only_payload(&root);
    let editor = person.editor(
        "append",
        "head -c 3 \"$1\" | grep -q -- --- && echo two >> \"$1\"",
    );
    person.ok(&root, &["open", &payload, "--editor", &editor]);
    let read = person.ok(&root, &["decrypt", &payload]);
    assert!(
        read.starts_with("---\n") && read.ends_with("two\n"),
        "{read}"
    );
    conforms(&person, &root);
}

#[cfg(unix)]
#[test]
fn a_commit_is_refused_while_a_file_is_in_the_clear() {
    let person = person();
    let root = person.encrypted("private");
    person.seal(&root, "plan.md", b"one\n");
    commit_all(&root, "Documents");
    let editor = person.editor("append", "echo two >> \"$1\"");
    let open = ["open", "plan.md", "--editor", &editor, "--commit"];

    // A .gitignore below the root is read after the guard and can let a file in (spec §6.5).
    for (path, said) in [
        ("code/.gitignore", "code/.gitignore"),
        ("stray.md", "stray.md"),
    ] {
        write(&root, path, b"!*\n");
        let before = (commits(&root), digest(&root));
        let output = person.run(&root, &open);
        assert_eq!(code(&output), 1, "{}", err(&output));
        assert!(
            err(&output).contains("E201") && err(&output).contains(said),
            "{}",
            err(&output)
        );
        assert_eq!((commits(&root), digest(&root)), before);
        std::fs::remove_file(root.join(path)).expect("remove");
    }

    write(&root, ".gitignore", b"node_modules/\n");
    let output = person.run(&root, &open);
    assert_eq!(code(&output), 1, "{}", err(&output));
    assert!(err(&output).contains("E208"), "{}", err(&output));
}

#[cfg(unix)]
#[test]
fn open_refuses_what_it_could_not_save() {
    let owner = person();
    let root = owner.encrypted("private");
    owner.seal(&root, "plan.md", b"one\n");
    write(&root, "stray.md", b"x\n");
    let somebody = person();
    let editor = somebody.editor("append", "echo two >> \"$1\"");
    let before = digest(&root);

    let output = somebody.run(&root, &["open", "plan.md", "--editor", &editor]);
    assert_eq!(code(&output), 2, "{}", err(&output));
    let output = owner.run(&root, &["open", "stray.md", "--editor", &editor]);
    assert_eq!(code(&output), 2, "{}", err(&output));
    assert!(
        err(&output).contains("fjord encrypt stray.md"),
        "{}",
        err(&output)
    );
    assert_eq!(digest(&root), before);

    // An encrypted file left in a plaintext repository is not text to edit.
    let plain = owner.plaintext("drive");
    write(&plain, "scan.age", &read(&root, "plan.md.age"));
    let output = owner.run(&plain, &["open", "scan.age", "--editor", &editor]);
    assert_eq!(code(&output), 2, "{}", err(&output));
    assert!(err(&output).contains("E301"), "{}", err(&output));
    assert_eq!(read(&plain, "scan.age"), read(&root, "plan.md.age"));

    // The files kept in the clear are edited as they are.
    owner.ok(&root, &["open", "README.md", "--editor", &editor]);
    assert!(text(&root, "README.md").ends_with("two\n"));
}

// --- encrypt and decrypt, one file ---------------------------------------------

#[test]
fn a_stray_file_is_encrypted_and_removed() {
    let person = person();
    let root = person.encrypted("private");
    write(&root, "work/scan.pdf", b"%PDF-1.7\n");
    person.ok(&root, &["encrypt", "work/scan.pdf"]);
    assert_eq!(only_payload(&root), "work/scan.pdf.age");
    assert!(!root.join("work/scan.pdf").exists());
    assert_eq!(person.open(&root, "work/scan.pdf.age"), b"%PDF-1.7\n");
    assert_eq!(
        person.ok(&root, &["decrypt", "work/scan.pdf.age"]),
        "%PDF-1.7\n"
    );

    let by_id = person.encrypted_by_id("by-id");
    let doc = document("Plan", "body\n");
    write(&by_id, "plan.md", doc.as_bytes());
    person.ok(&by_id, &["encrypt", "plan.md"]);
    let payload = only_payload(&by_id);
    assert!(
        doc.contains(&format!("id: {}\n", payload.trim_end_matches(".age"))),
        "{payload}"
    );
    conforms(&person, &by_id);
}

#[test]
fn the_files_kept_in_the_clear_are_not_encrypted_and_nothing_is_lost() {
    let person = person();
    let root = person.encrypted("private");
    write(&root, "notes.md", b"new\n");
    person.seal(&root, "notes.md", b"old\n");
    let before = digest(&root);
    for refused in [
        &["encrypt", "README.md"][..],
        &["encrypt", "fjord.json"],
        &["encrypt", ".gitignore"],
        &["encrypt", "notes.md"],
        &["encrypt", "notes.md.age"],
    ] {
        let output = person.run(&root, refused);
        assert_eq!(code(&output), 2, "{refused:?}: {}", err(&output));
        assert_eq!(digest(&root), before, "{refused:?}");
    }

    let somebody = common::person();
    std::fs::remove_file(root.join("notes.md.age")).expect("remove");
    let output = somebody.run(&root, &["encrypt", "notes.md"]);
    assert_eq!(code(&output), 2, "{}", err(&output));
    assert_eq!(text(&root, "notes.md"), "new\n");
    assert!(!root.join("notes.md.age").exists());
}

#[test]
fn decrypted_bytes_never_go_into_an_encrypted_repository() {
    let person = person();
    let root = person.encrypted("private");
    let other = person.encrypted("other");
    let drive = person.plaintext("drive");
    person.seal(&root, "plan.md", b"secret\n");

    for inside in [
        root.join("plan.md"),
        root.join("README.md"),
        root.join(".fjord/plan.md"),
        other.join("plan.md"),
    ] {
        let before = (digest(&root), digest(&other));
        let output = person.run(
            &root,
            &["decrypt", "plan.md.age", "--out", &inside.to_string_lossy()],
        );
        assert_eq!(code(&output), 2, "{inside:?}: {}", err(&output));
        assert!(
            err(&output).contains("inside the encrypted repository"),
            "{}",
            err(&output)
        );
        assert_eq!((digest(&root), digest(&other)), before, "{inside:?}");
    }
    let outside = drive.join("plan.md");
    person.ok(
        &root,
        &[
            "decrypt",
            "plan.md.age",
            "--out",
            &outside.to_string_lossy(),
        ],
    );
    assert_eq!(text(&drive, "plan.md"), "secret\n");
}

#[test]
fn nothing_is_made_where_no_document_can_be() {
    let person = person();
    let root = person.encrypted("private");
    let before = digest(&root);
    for refused in [".fjord/notes", "work/.git/notes"] {
        let output = person.run(&root, &["new", refused, "--no-edit"]);
        assert_eq!(code(&output), 2, "{refused}: {}", err(&output));
        assert_eq!(digest(&root), before, "{refused}");
    }
}

#[cfg(unix)]
#[test]
fn a_link_is_not_encrypted_as_the_file_it_points_at() {
    let person = person();
    let root = person.encrypted("private");
    std::os::unix::fs::symlink(person.identity(), root.join("link.md")).expect("link");
    let output = person.run(&root, &["encrypt", "link.md"]);
    assert_eq!(code(&output), 2, "{}", err(&output));
    // The path given is followed, so what it points at is what is judged: here, a file outside the repository.
    assert!(
        err(&output).contains("outside the repository"),
        "{}",
        err(&output)
    );
    assert!(!root.join("link.md.age").exists() && person.identity().is_file());
}

#[test]
fn a_repository_that_does_not_say_what_it_is_is_not_written() {
    let person = person();
    let root = person.plaintext("drive");
    let manifest = text(&root, "fjord.json");
    for (broken, said) in [
        (
            manifest.replace("\"fjord\": 2", "\"fjord\": \"2\""),
            "does not say which format version",
        ),
        (
            "<<<<<<< ours\n".to_string(),
            "does not say which format version",
        ),
        (
            manifest.replace("\"fjord\": 2,", "\"fjord\": 2,\n  \"encryption\": \"yes\","),
            "E307",
        ),
    ] {
        assert_ne!(broken, manifest);
        write(&root, "fjord.json", broken.as_bytes());
        for arguments in [
            &["new", "notes", "--no-edit"][..],
            &["sync"],
            &["encrypt", "."],
        ] {
            let output = person.run(&root, arguments);
            assert_eq!(code(&output), 2, "{arguments:?}: {}", err(&output));
            assert!(
                err(&output).contains(said),
                "{arguments:?}: {}",
                err(&output)
            );
        }
        assert!(!root.join("notes.md").exists());
    }
}

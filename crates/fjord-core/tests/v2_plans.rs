// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
#![cfg(feature = "native")]
// These write repositories to a disk and read them back.

//! Every version 2 plan, applied to a disk, is a repository `verify` has nothing to say about (ROADMAP P22).
//!
//! The planners write nothing themselves; here a client's part is played: new files are written, an `Append` replaces a file
//! with what it was plus lines at its end, and where a checkout would encrypt files (spec §6.6), they are sealed with the
//! repository's [`Writer`].

use fjord_core::adopt::v2::{plan_adopt, AdoptKind, Adoption};
use fjord_core::crypto::{self, Identities};
use fjord_core::listing::{self, FileKind, RepositorySettings};
use fjord_core::manifest::Manifest;
use fjord_core::scaffold::v2::{self, Encryption, GuardRemoval, NewKind, NewRepository};
use fjord_core::scaffold::{self, FileChange, SetupFile, SiteEngine};
use fjord_core::store::{Layout, Writer};
use fjord_core::verify::{self, Options, Report};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

struct Key {
    recipient: String,
    identities: Identities,
}

fn key() -> Key {
    let identity = crypto::generate_identity();
    Key {
        identities: crypto::parse_identities(identity.secret.as_str()).expect("identities"),
        recipient: identity.recipient.clone(),
    }
}

fn check(root: &Path) -> Report {
    verify::verify(root, &Options::default()).expect("verify")
}

fn assert_clean(root: &Path, what: &str) -> Report {
    let report = check(root);
    assert!(
        report.diagnostics.is_empty(),
        "{what}: {:#?}",
        report.diagnostics
    );
    report
}

fn write(root: &Path, path: &str, bytes: &[u8]) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("a parent")).expect("create");
    fs::write(path, bytes).expect("write");
}

fn read(root: &Path, path: &str) -> Vec<u8> {
    fs::read(root.join(path)).unwrap_or_else(|err| panic!("{path}: {err}"))
}

/// Apply a setup plan's files as a client does: a new file never over one that is there, and an `Append` only ever adding to
/// what was there.
fn apply(root: &Path, files: &[SetupFile]) {
    for file in files {
        match file.change {
            FileChange::Create => assert!(!root.join(&file.path).exists(), "{} exists", file.path),
            FileChange::Append => {
                let before = read(root, &file.path);
                assert!(
                    file.contents.as_bytes().starts_with(&before),
                    "{} would change what is there",
                    file.path
                );
            }
        }
        write(root, &file.path, file.contents.as_bytes());
    }
}

/// Every file of a directory, `/`-separated, as a listing.
fn listing_of(root: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        for entry in fs::read_dir(dir).expect("read_dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                let relative = path.strip_prefix(root).expect("inside");
                out.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

fn manifest_of(root: &Path) -> Manifest {
    Manifest::parse(&read(root, "fjord.json")).expect("fjord.json")
}

/// What ending the checkout of spec §6.6 does to files in the clear: each becomes a payload, and its plaintext goes.
fn check_in(root: &Path, files: &[String], key: &Key) {
    let writer = Writer::new(&manifest_of(root), &key.identities).expect("a writer");
    for path in files {
        let (directory, name) = path
            .rsplit_once('/')
            .map_or(("", path.as_str()), |(d, n)| (d, n));
        let on_disk = writer
            .layout()
            .on_disk_name(name, Some(&fjord_core::scalar::new_ulid()))
            .expect("a name");
        let target = if directory.is_empty() {
            on_disk
        } else {
            format!("{directory}/{on_disk}")
        };
        let sealed = writer.seal(name, &read(root, path)).expect("seal");
        write(root, &target, &sealed);
        fs::remove_file(root.join(path)).expect("remove the plaintext");
    }
}

fn new_repository(kind: NewKind) -> tempfile::TempDir {
    let plan = v2::plan_new(&NewRepository {
        name: "Test".to_string(),
        generator: "fjord test".to_string(),
        kind,
    })
    .expect("a plan");
    let temp = tempfile::tempdir().expect("temporary directory");
    scaffold::write(temp.path(), &plan).expect("write");
    temp
}

#[test]
fn every_new_repository_verifies_clean() {
    let key = key();
    let to = Encryption::To(key.recipient.clone());
    for (kind, encrypted, docs) in [
        (NewKind::Drive(Encryption::Plaintext), false, 1),
        (NewKind::Drive(to.clone()), true, 0),
        (NewKind::Journal(Encryption::Plaintext), false, 0),
        (NewKind::Journal(to), true, 0),
        (NewKind::Site(SiteEngine::Astro), false, 1),
        (NewKind::Site(SiteEngine::Jekyll), false, 1),
    ] {
        let temp = new_repository(kind.clone());
        let report = assert_clean(temp.path(), &format!("{kind:?}"));
        let summary = report.repository.expect("version 2");
        assert_eq!(summary.encrypted, Some(encrypted), "{kind:?}");
        assert_eq!(summary.docs, docs, "{kind:?}");
        assert_eq!(report.version, Some(2));
    }
}

#[test]
fn a_document_written_into_a_new_encrypted_repository_verifies_and_reads_back() {
    let key = key();
    for kind in [
        NewKind::Drive(Encryption::To(key.recipient.clone())),
        NewKind::Journal(Encryption::To(key.recipient.clone())),
    ] {
        let temp = new_repository(kind.clone());
        write(temp.path(), "2026-11-27/note.md", b"# Note\n");
        check_in(temp.path(), &["2026-11-27/note.md".to_string()], &key);
        assert_clean(temp.path(), &format!("{kind:?}"));
        let payload = listing_of(temp.path())
            .into_iter()
            .find(|path| path.ends_with(".age"))
            .expect("a payload");
        let layout = Layout::of_repository(&manifest_of(temp.path())).expect("layout");
        let loaded = layout
            .load(&read(temp.path(), &payload), Some(&key.identities))
            .expect("load");
        assert_eq!(&loaded.plaintext[..], b"# Note\n", "{kind:?}");
    }
}

#[test]
fn adopting_plaintext_directories_of_each_kind_verifies_clean_and_changes_nothing_there() {
    let files: &[(&str, &str)] = &[
        ("README.md", "# Mine\n"),
        ("notes/a.md", "just notes\n"),
        ("astro.config.mjs", "export default {};\n"),
        (
            "src/content/post.md",
            "---\nid: 01jagc4k7pt8y3wqnmzv5xrb7h\n---\n\nPost.\n",
        ),
        (".gitattributes", "* text=auto\n"),
        (".gitignore", "node_modules/\n"),
    ];
    for (kind, content) in [
        (AdoptKind::Drive, None),
        (AdoptKind::Journal, Some("notes")),
        (AdoptKind::Site(SiteEngine::Astro), Some("src/content")),
    ] {
        let temp = tempfile::tempdir().expect("temporary directory");
        let root = temp.path();
        for (path, text) in files {
            write(root, path, text.as_bytes());
        }
        let existing = listing_of(root);
        let plan = plan_adopt(
            &Adoption {
                repository_name: "Mine".to_string(),
                generator: "test".to_string(),
                kind,
                content: content.map(String::from),
                encryption: Encryption::Plaintext,
            },
            "01jagc4k7pqw2xn8rvty5zb3md",
            "2026-11-27T09:34:00Z",
            &existing,
            Some("* text=auto\n"),
            Some("node_modules/\n"),
        )
        .expect("a plan");
        assert!(!plan.needs_checkout());
        apply(root, &plan.files);
        assert_clean(root, &format!("{kind:?}"));
        for (path, text) in files {
            if *path != ".gitattributes" {
                assert_eq!(read(root, path), text.as_bytes(), "{kind:?}: {path}");
            }
        }
    }
}

#[test]
fn an_encrypted_adoption_leaves_exactly_its_list_in_the_clear_until_it_is_checked_in() {
    for kind in [AdoptKind::Drive, AdoptKind::Journal] {
        let key = key();
        let temp = tempfile::tempdir().expect("temporary directory");
        let root = temp.path();
        for (path, text) in [
            ("README.md", "# Mine\n"),
            ("notes/a.md", "private\n"),
            ("notes/sub/.gitignore", "!b.md\n"),
            ("package.json", "{}\n"),
            (".gitignore", "node_modules/\n"),
        ] {
            write(root, path, text.as_bytes());
        }
        let plan = plan_adopt(
            &Adoption {
                repository_name: "Mine".to_string(),
                generator: "test".to_string(),
                kind,
                content: None,
                encryption: Encryption::To(key.recipient.clone()),
            },
            "01jagc4k7pqw2xn8rvty5zb3md",
            "2026-11-27T09:34:00Z",
            &listing_of(root),
            None,
            Some("node_modules/\n"),
        )
        .expect("a plan");
        apply(root, &plan.files);

        // Exactly what the plan says a checkout has to encrypt, and nothing else, is in the clear.
        let report = check(root);
        let in_the_clear: Vec<String> = report
            .diagnostics
            .iter()
            .map(|d| {
                assert_eq!(d.code.as_str(), "E201", "{kind:?}: {d:?}");
                d.path.clone().expect("a path")
            })
            .collect();
        assert_eq!(in_the_clear, plan.to_encrypt, "{kind:?}");
        assert!(plan.readme_stays_readable);

        check_in(root, &plan.to_encrypt, &key);
        assert_clean(root, &format!("{kind:?} checked in"));
        assert_eq!(read(root, "README.md"), b"# Mine\n");
    }
}

#[test]
fn a_repository_encrypted_and_made_plaintext_again_comes_back_as_it_was() {
    let key = key();
    let temp = new_repository(NewKind::Drive(Encryption::Plaintext));
    let root = temp.path();
    write(root, "notes/plan.md", b"# Plan\n");
    write(root, ".gitignore", b"scratch/\n");
    let before: BTreeMap<String, Vec<u8>> = listing_of(root)
        .into_iter()
        .map(|path| (path.clone(), read(root, &path)))
        .collect();

    // Encrypt (§6.7): the guard and merge guard, then the manifest, then the files, as a checkout ends.
    let plan = v2::plan_encrypt(
        &read(root, "fjord.json"),
        &key.recipient,
        Some("scratch/\n"),
        Some(&String::from_utf8(read(root, ".gitattributes")).expect("text")),
    )
    .expect("a plan");
    apply(root, &plan.guard.iter().cloned().collect::<Vec<_>>());
    assert!(
        plan.merge_guard.is_none(),
        "a new repository has the merge guard"
    );
    write(root, "fjord.json", plan.manifest.as_bytes());
    let settings = RepositorySettings::from_manifest(&manifest_of(root));
    let strays: Vec<String> = listing_of(root)
        .into_iter()
        .filter(|path| listing::classify_repository_file(path, &settings) == Some(FileKind::Stray))
        .collect();
    assert_eq!(strays, ["notes/plan.md", "welcome.md"]);
    check_in(root, &strays, &key);
    assert_clean(root, "encrypted");

    // And back: decrypt every payload, then the manifest and the guard.
    let layout = Layout::of_repository(&manifest_of(root)).expect("layout");
    for payload in listing_of(root).into_iter().filter(|p| p.ends_with(".age")) {
        let loaded = layout
            .load(&read(root, &payload), Some(&key.identities))
            .expect("load");
        write(root, payload.trim_end_matches(".age"), &loaded.plaintext);
        fs::remove_file(root.join(&payload)).expect("remove");
    }
    let gitignore = String::from_utf8(read(root, ".gitignore")).expect("text");
    let back = v2::plan_decrypt(&read(root, "fjord.json"), Some(&gitignore)).expect("a plan");
    assert!(!back.still_ignored);
    write(root, "fjord.json", back.manifest.as_bytes());
    match back.gitignore {
        GuardRemoval::Rewrite(text) => write(root, ".gitignore", text.as_bytes()),
        other => panic!("expected the person's own lines back, got {other:?}"),
    }
    assert_clean(root, "plaintext again");

    for (path, bytes) in before {
        if path != "fjord.json" {
            assert_eq!(read(root, &path), bytes, "{path}");
        }
    }
}

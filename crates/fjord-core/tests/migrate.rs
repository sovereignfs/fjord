// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
#![cfg(feature = "native")]
// These read and write repositories on a disk.

//! Migrating version 1 repositories (ROADMAP P23, spec Appendix A.8).
//!
//! Every committed version 1 fixture gets the plan the table below says. Repositories made at test time, with the version 1
//! planners and real keys (an identity is never committed, even in a fixture), are migrated as a client would: the plan's steps
//! applied in order to a disk, and the result verified as version 2 with nothing to say, every file decrypting with the one
//! chosen key to the bytes it had.

use fjord_core::crypto::{self, Identities};
use fjord_core::manifest::Manifest;
use fjord_core::migrate::{self, Migration, Refusal, Request, Source, Split};
use fjord_core::scaffold::{self, vault_files, FileChange, SetupFile};
use fjord_core::store::Layout;
use fjord_core::vault;
use fjord_core::verify::{self, Options};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures")
}

/// Every file of a directory but git's and `.fjord/`'s, `/`-separated.
fn listing_of(root: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        for entry in fs::read_dir(dir).expect("read_dir") {
            let path = entry.expect("entry").path();
            let relative = path
                .strip_prefix(root)
                .expect("inside")
                .to_string_lossy()
                .replace('\\', "/");
            if relative == ".git" || relative == ".fjord" {
                continue;
            }
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                out.push(relative);
            }
        }
    }
    let mut out = Vec::new();
    walk(root, root, &mut out);
    out.sort();
    out
}

fn read(root: &Path, path: &str) -> Vec<u8> {
    fs::read(root.join(path)).unwrap_or_else(|err| panic!("{path}: {err}"))
}

fn write(root: &Path, path: &str, bytes: &[u8]) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("a parent")).expect("create");
    fs::write(path, bytes).expect("write");
}

fn request(recipient: &str) -> Request {
    Request {
        recipient: Some(recipient.to_string()),
        new_ids: (1..=4)
            .map(|n| format!("01jagc4k7pqw2xn8rvty5zb3m{n}"))
            .collect(),
        created_at: "2026-11-27T09:34:00Z".to_string(),
        generator: "fjord test".to_string(),
    }
}

/// Plan the repository at `root`, reading what a client reads.
fn plan_at(root: &Path, request: &Request) -> Result<Migration, Refusal> {
    let files = listing_of(root);
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    let mut manifest = Vec::new();
    let mut vault_manifests = BTreeMap::new();
    let mut gitignores = BTreeMap::new();
    let mut gitattributes = BTreeMap::new();
    let mut recipients = BTreeMap::new();
    // Read what the planner names; the manifests, once read, name the recipients files.
    for pass in 0..2 {
        for path in migrate::texts_needed(&files, &vault_manifests) {
            let Ok(bytes) = fs::read(root.join(&path)) else {
                continue;
            };
            let directory = path.rsplit_once('/').map_or("", |(d, _)| d).to_string();
            let text = || String::from_utf8_lossy(&bytes).into_owned();
            match path.rsplit('/').next() {
                Some("fjord.json") => manifest = bytes,
                Some("fjord.vault.json") => {
                    vault_manifests.insert(path, bytes);
                }
                Some(".gitignore") => {
                    gitignores.insert(directory, text());
                }
                Some(".gitattributes") => {
                    gitattributes.insert(directory, text());
                }
                _ if pass == 1 => {
                    recipients.insert(directory, text());
                }
                other => panic!("unexpected {other:?}"),
            }
        }
    }
    migrate::plan(
        &Source {
            files: &files,
            manifest: &manifest,
            vault_manifests: &vault_manifests,
            gitignores: &gitignores,
            gitattributes: &gitattributes,
            recipients: &recipients,
            checked_out: false,
        },
        request,
    )
}

/// A plan in one line, for the fixture table.
fn summary(outcome: &Result<Migration, Refusal>) -> String {
    match outcome {
        Err(refusal) => format!("refused: {}", refusal.code()),
        Ok(Migration::InPlace(plan)) => {
            let manifest: serde_json::Value = serde_json::from_str(&plan.manifest).expect("json");
            format!(
                "in place: content {}, {}, {} payloads, removes {}",
                manifest["content"].as_str().unwrap_or("-"),
                if plan.sealing.is_some() {
                    "encrypted"
                } else {
                    "plaintext"
                },
                plan.payloads.len(),
                plan.removals.len()
            )
        }
        Ok(Migration::Split(split)) => {
            let parts: Vec<String> = split
                .repositories
                .iter()
                .map(|r| {
                    let kind = if r.sealing.is_some() {
                        "encrypted"
                    } else {
                        "plaintext"
                    };
                    format!("{} {kind}", r.vault)
                })
                .collect();
            format!("split: {}", parts.join(", "))
        }
    }
}

/// Every committed version 1 fixture, and what migrating it does.
const FIXTURES: &[(&str, &str)] = &[
    ("broken/E101", "refused: unreadable"),
    ("broken/E102", "refused: unreadable"),
    ("broken/E103", "refused: not_version_1"),
    (
        "broken/E104",
        "in place: content Public, plaintext, 0 payloads, removes 1",
    ),
    (
        "broken/E105",
        "in place: content Public, plaintext, 0 payloads, removes 1",
    ),
    (
        "broken/E106",
        "in place: content Public, plaintext, 0 payloads, removes 1",
    ),
    (
        "broken/E108",
        "in place: content Public, plaintext, 0 payloads, removes 1",
    ),
    (
        "broken/E109",
        "in place: content Public, plaintext, 0 payloads, removes 1",
    ),
    (
        "broken/E110",
        "in place: content Public, plaintext, 0 payloads, removes 1",
    ),
    (
        "broken/E111",
        "in place: content -, plaintext, 0 payloads, removes 2",
    ),
    ("broken/E112", "refused: encrypted_site"),
    ("broken/E201", "refused: in_the_clear"),
    ("broken/E202", "refused: unreadable"),
    ("broken/E203", "refused: encryption"),
    (
        "broken/E204",
        "in place: content -, encrypted, 0 payloads, removes 3",
    ),
    (
        "broken/E206",
        "in place: content -, encrypted, 0 payloads, removes 4",
    ),
    ("broken/E207", "refused: nested_vaults"),
    (
        "broken/E208",
        "in place: content -, encrypted, 0 payloads, removes 3",
    ),
    (
        "broken/E209",
        "in place: content -, encrypted, 0 payloads, removes 4",
    ),
    (
        "broken/E301",
        "in place: content Private, encrypted, 1 payloads, removes 4",
    ),
    ("broken/E302", "refused: misplaced_payloads"),
    (
        "broken/E304",
        "in place: content Private, encrypted, 1 payloads, removes 4",
    ),
    ("broken/E305", "refused: encryption"),
    (
        "broken/E306",
        "in place: content Public, plaintext, 0 payloads, removes 1",
    ),
    (
        "broken/E401",
        "in place: content Public, plaintext, 0 payloads, removes 1",
    ),
    (
        "broken/E402",
        "in place: content Public, plaintext, 0 payloads, removes 1",
    ),
    (
        "broken/E403",
        "in place: content Public, plaintext, 0 payloads, removes 1",
    ),
    (
        "broken/E404",
        "in place: content Public, plaintext, 0 payloads, removes 1",
    ),
    (
        "broken/E405",
        "in place: content Public, plaintext, 0 payloads, removes 1",
    ),
    (
        "broken/E507",
        "in place: content Public, plaintext, 0 payloads, removes 1",
    ),
    (
        "broken/W601",
        "in place: content -, plaintext, 0 payloads, removes 2",
    ),
    (
        "broken/W602",
        "in place: content -, encrypted, 0 payloads, removes 4",
    ),
    (
        "broken/W606",
        "in place: content Public, plaintext, 0 payloads, removes 1",
    ),
    (
        "conforming",
        "in place: content Public, plaintext, 0 payloads, removes 4",
    ),
    (
        "depth",
        "in place: content src/content, plaintext, 0 payloads, removes 1",
    ),
    (
        "documents",
        "in place: content Public, plaintext, 0 payloads, removes 1",
    ),
    (
        "journal",
        "in place: content journal, plaintext, 0 payloads, removes 1",
    ),
    (
        "ssg",
        "in place: content content, plaintext, 0 payloads, removes 1",
    ),
];

fn committed() -> Vec<String> {
    let mut names: Vec<String> = ["conforming", "documents", "journal", "ssg", "depth"]
        .map(String::from)
        .to_vec();
    for entry in fs::read_dir(fixtures().join("broken")).expect("broken") {
        names.push(format!(
            "broken/{}",
            entry.expect("entry").file_name().to_string_lossy()
        ));
    }
    names.sort();
    names
}

#[test]
fn every_version_1_fixture_gets_its_plan() {
    let recipient = "age1ql3z7hjy54pw3hyww5ayyfg7zqgvc7w3j2elw8zmrj2kg5sfn9aqmcac8p";
    let found: Vec<(String, String)> = committed()
        .into_iter()
        .map(|name| {
            let outcome = plan_at(&fixtures().join(&name), &request(recipient));
            (name, summary(&outcome))
        })
        .collect();
    let expected: Vec<(String, String)> = FIXTURES
        .iter()
        .map(|(name, said)| (name.to_string(), said.to_string()))
        .collect();
    assert_eq!(found, expected);
}

// --- Round trips ----------------------------------------------------------------------------------------------

struct Key {
    recipient: String,
    secret: String,
}

impl Key {
    fn new() -> Self {
        let identity = crypto::generate_identity();
        Self {
            recipient: identity.recipient.clone(),
            secret: identity.secret.to_string(),
        }
    }

    fn identities(&self) -> Identities {
        crypto::parse_identities(&self.secret).expect("identities")
    }
}

fn identities_of(keys: &[&Key]) -> Identities {
    let text: Vec<&str> = keys.iter().map(|k| k.secret.as_str()).collect();
    crypto::parse_identities(&text.join("\n")).expect("identities")
}

fn manifest_json(root: &Path) -> serde_json::Value {
    serde_json::from_slice(&read(root, "fjord.json")).expect("json")
}

/// A version 1 repository as `fjord init` makes it, `Private` encrypted to `recipients`.
fn version_1_drive(recipients: &[&Key]) -> tempfile::TempDir {
    let temp = tempfile::tempdir().expect("temporary directory");
    let plan = scaffold::plan(&scaffold::Settings {
        name: "Drive".to_string(),
        encrypt_private: true,
        generator: "fjord 0.5.0".to_string(),
    });
    scaffold::write(temp.path(), &plan).expect("write");
    set_recipients(temp.path(), "Private", recipients);
    temp
}

/// A version 1 journal, encrypted, ids and tar containers, to `recipients`.
fn version_1_journal(recipients: &[&Key]) -> tempfile::TempDir {
    let temp = tempfile::tempdir().expect("temporary directory");
    let plan = scaffold::plan_kind(&scaffold::KindSettings {
        name: "Journal".to_string(),
        generator: "fjord 0.5.0".to_string(),
        kind: scaffold::KindChoice::Journal { encrypted: true },
    });
    scaffold::write(temp.path(), &plan).expect("write");
    set_recipients(temp.path(), "journal", recipients);
    temp
}

fn set_recipients(root: &Path, vault: &str, recipients: &[&Key]) {
    let text: String = recipients
        .iter()
        .map(|k| format!("{}\n", k.recipient))
        .collect();
    write(root, &format!("{vault}/recipients.txt"), text.as_bytes());
}

/// Write a document into a version 1 vault, as the version 1 tools do.
fn add_document(root: &Path, vault_dir: &str, folder: &str, name: &str, text: &str) -> String {
    let vault = vault::find(root, vault_dir)
        .expect("vaults")
        .expect("the vault");
    let recipients =
        crypto::parse_recipients(&vault.read_recipients().expect("read")).expect("recipients");
    let id = fjord_core::scalar::new_ulid();
    let leaf = fjord_core::store::on_disk_name(&vault, name, Some(&id)).expect("name");
    let path = [vault_dir, folder, &leaf]
        .iter()
        .filter(|part| !part.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join("/");
    let bytes =
        fjord_core::store::store(&vault, name, text.as_bytes(), Some(&recipients)).expect("store");
    write(root, &path, &bytes);
    path
}

/// What every payload of the version 1 repository holds: the name its container carries, and its bytes.
type Documents = BTreeMap<String, (Option<String>, Vec<u8>)>;

fn documents_v1(root: &Path, readers: &Identities) -> Documents {
    let mut found = Documents::new();
    for vault in vault::discover(root).expect("vaults") {
        for content in vault.contents().expect("contents") {
            if content.is_payload {
                let path = format!("{}/{}", vault.directory, content.relative);
                let loaded = fjord_core::store::load(&vault, &read(root, &path), Some(readers))
                    .expect("load");
                found.insert(path, (loaded.name, loaded.plaintext.to_vec()));
            }
        }
    }
    found
}

/// The same, read as a version 2 repository with only the owner's key.
fn documents_v2(root: &Path, paths: &[String], own: &Identities) -> Documents {
    let manifest = Manifest::parse(&read(root, "fjord.json")).expect("manifest");
    let layout = Layout::of_repository(&manifest).expect("layout");
    paths
        .iter()
        .map(|path| {
            let loaded = layout.load(&read(root, path), Some(own)).expect("load");
            (path.clone(), (loaded.name, loaded.plaintext.to_vec()))
        })
        .collect()
}

fn apply_setup(root: &Path, file: &SetupFile) {
    match file.change {
        FileChange::Create => assert!(!root.join(&file.path).exists(), "{}", file.path),
        FileChange::Append => assert!(
            file.contents
                .as_bytes()
                .starts_with(&read(root, &file.path)),
            "{} would change what is there",
            file.path
        ),
    }
    write(root, &file.path, file.contents.as_bytes());
}

fn reseal(
    root: &Path,
    path: &str,
    sealing: &migrate::Sealing,
    own: &Key,
    readers: &Identities,
) -> bool {
    let own = crypto::identity_for(&own.secret, &sealing.recipient).expect("own");
    let again = migrate::reseal(
        &read(root, path),
        &sealing.recipient,
        &own,
        readers,
        sealing.armor,
    )
    .unwrap_or_else(|err| panic!("{path}: {err}"));
    match again {
        Some(bytes) => {
            write(root, path, &bytes);
            true
        }
        None => false,
    }
}

/// Apply an in-place migration as a client does, in the plan's order; the payloads encrypted again are returned. Every removal
/// is checked to be one of version 1's own files.
fn apply_in_place(
    root: &Path,
    plan: &migrate::InPlace,
    own: &Key,
    readers: &Identities,
) -> Vec<String> {
    for file in plan.guard.iter().chain(&plan.merge_guard) {
        apply_setup(root, file);
    }
    if let Some(keep) = &plan.keep {
        write(root, keep, b"");
    }
    let mut resealed = Vec::new();
    for payload in &plan.payloads {
        let sealing = plan.sealing.as_ref().expect("sealing");
        if reseal(root, payload, sealing, own, readers) {
            resealed.push(payload.clone());
        }
    }
    write(root, "fjord.json", plan.manifest.as_bytes());
    for path in &plan.removals {
        let name = path.rsplit('/').next().expect("a name");
        assert!(
            matches!(name, "fjord.vault.json" | "recipients.txt" | ".gitignore"),
            "{path} is not a version 1 file of its own"
        );
        fs::remove_file(root.join(path)).expect("remove");
    }
    resealed
}

fn assert_clean_version_2(root: &Path) {
    let report = verify::verify(root, &Options::default()).expect("verify");
    assert!(report.diagnostics.is_empty(), "{:#?}", report.diagnostics);
    assert_eq!(report.version, Some(2));
}

fn in_place(root: &Path, recipient: &str) -> migrate::InPlace {
    match plan_at(root, &request(recipient)).expect("a plan") {
        Migration::InPlace(plan) => plan,
        other => panic!("expected in place, got {other:?}"),
    }
}

#[test]
fn a_drive_as_init_made_it_migrates_in_place_to_a_plaintext_drive() {
    let owner = Key::new();
    let temp = version_1_drive(&[&owner]);
    let root = temp.path();
    let welcome = read(root, "Public/welcome.md");
    let readme = read(root, "README.md");
    let plan = in_place(root, &owner.recipient);
    assert_eq!(plan.empty_vaults, ["Private"]);
    apply_in_place(root, &plan, &owner, &owner.identities());
    assert_clean_version_2(root);
    assert_eq!(read(root, "Public/welcome.md"), welcome);
    assert_eq!(read(root, "README.md"), readme);
    assert_eq!(manifest_json(root)["content"], "Public");
}

#[test]
fn an_encrypted_journal_migrates_to_its_owners_key_alone_and_reads_back() {
    // Written to two keys; moved to the first, which one of them is.
    let (owner, other) = (Key::new(), Key::new());
    let temp = version_1_journal(&[&owner, &other]);
    let root = temp.path();
    let first = add_document(
        root,
        "journal",
        "2026-11-26",
        "21-10.md",
        "---\nid: 01jagc4k7pt8y3wqnmzv5xrb7h\n---\nOne.\n",
    );
    let second = add_document(root, "journal", "2026-11-27", "08-14.md", "Two.\n");
    let before = documents_v1(root, &owner.identities());

    let plan = in_place(root, &owner.recipient);
    assert_eq!(plan.payloads, [first.clone(), second.clone()]);
    assert_eq!(
        plan.former_recipients,
        std::slice::from_ref(&other.recipient)
    );
    let resealed = apply_in_place(root, &plan, &owner, &owner.identities());
    assert_eq!(resealed, plan.payloads, "both were written to two keys");
    assert_clean_version_2(root);
    assert_eq!(
        documents_v2(root, &plan.payloads, &owner.identities()),
        before
    );
    assert!(crypto::decrypt(&read(root, &first), &other.identities()).is_err());
    assert_eq!(manifest_json(root)["encryption"]["fileNaming"], "id");
}

#[test]
fn a_payload_written_to_the_owners_key_alone_stays_byte_for_byte() {
    let owner = Key::new();
    let temp = version_1_journal(&[&owner]);
    let root = temp.path();
    let entry = add_document(root, "journal", "2026-11-27", "08-14.md", "Mine.\n");
    let bytes = read(root, &entry);
    let plan = in_place(root, &owner.recipient);
    assert!(apply_in_place(root, &plan, &owner, &owner.identities()).is_empty());
    assert_eq!(read(root, &entry), bytes);
    assert_clean_version_2(root);
}

#[test]
fn a_key_not_in_the_list_takes_over_with_the_old_one_to_read() {
    // The list says one key, the chosen key is another: a header of one X25519 recipient does not say whose.
    let (old, new) = (Key::new(), Key::new());
    let temp = version_1_journal(&[&old]);
    let root = temp.path();
    let entry = add_document(root, "journal", "", "note.md", "Old.\n");
    let before = documents_v1(root, &old.identities());
    let plan = in_place(root, &new.recipient);
    let sealing = plan.sealing.clone().expect("sealing");
    // Without the old key nothing opens, and nothing is written.
    let new_only = crypto::identity_for(&new.secret, &new.recipient).expect("own");
    assert!(matches!(
        migrate::reseal(
            &read(root, &entry),
            &sealing.recipient,
            &new_only,
            &new.identities(),
            false
        ),
        Err(migrate::ResealError::CannotOpen(_))
    ));
    // Nor is a bag of keys taken for the owner's own.
    assert!(matches!(
        migrate::reseal(
            &read(root, &entry),
            &sealing.recipient,
            &identities_of(&[&old, &new]),
            &old.identities(),
            false
        ),
        Err(migrate::ResealError::NotOnlyYourKey)
    ));
    let resealed = apply_in_place(root, &plan, &new, &identities_of(&[&old, &new]));
    assert_eq!(resealed, [entry]);
    assert_clean_version_2(root);
    assert_eq!(
        documents_v2(root, &plan.payloads, &new.identities()),
        before
    );
}

#[test]
fn an_armored_vault_below_the_root_keeps_its_armor_and_what_it_does_not_know() {
    let owner = Key::new();
    let temp = tempfile::tempdir().expect("temporary directory");
    let root = temp.path();
    let directory = "work/private";
    for file in vault_files(
        "Private",
        "01jagc4k7psd5vnz8qmt3yxb4k",
        "2026-10-16T09:34:00Z",
        true,
        "plain",
        std::slice::from_ref(&owner.recipient),
    ) {
        let mut contents = file.contents;
        if file.path == "fjord.vault.json" {
            contents = contents
                .replace("\"armor\": false", "\"armor\": true")
                .replace(
                    "\"name\": \"Private\",",
                    "\"name\": \"Private\",\n  \"colour\": \"red\",",
                );
        }
        write(
            root,
            &format!("{directory}/{}", file.path),
            contents.as_bytes(),
        );
    }
    write(
        root,
        "fjord.json",
        br#"{"fjord":1,"id":"01jagc4k7pqw2xn8rvty5zb3md","name":"Deep","createdAt":"2026-10-16T09:34:00Z","vaults":[{"path":"work/private","id":"01jagc4k7psd5vnz8qmt3yxb4k"}]}"#,
    );
    write(root, ".gitattributes", b"*.age binary -diff -merge\n");
    let doc = add_document(root, directory, "plans", "q1.md", "Plans.\n");
    let before = documents_v1(root, &owner.identities());

    let plan = in_place(root, &owner.recipient);
    apply_in_place(root, &plan, &owner, &owner.identities());
    assert_clean_version_2(root);
    let manifest = manifest_json(root);
    assert_eq!(manifest["content"], directory);
    assert_eq!(manifest["colour"], "red");
    assert_eq!(manifest["encryption"]["armor"], true);
    assert!(read(root, &doc).starts_with(b"-----BEGIN AGE"));
    assert_eq!(
        documents_v2(root, &plan.payloads, &owner.identities()),
        before
    );
}

/// Every file of a repository and its bytes, to show it is left alone.
fn snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
    listing_of(root)
        .into_iter()
        .map(|path| (path.clone(), read(root, &path)))
        .collect()
}

fn apply_split(original: &Path, split: &Split, owner: &Key, target: &Path) {
    for repository in &split.repositories {
        let root = target.join(&repository.name);
        for file in &repository.writes {
            write(&root, &file.path, file.contents.as_bytes());
        }
        for copy in repository.copies.iter().chain(&repository.payloads) {
            write(&root, &copy.to, &read(original, &copy.from));
        }
        for copy in &repository.payloads {
            let sealing = repository.sealing.as_ref().expect("sealing");
            reseal(&root, &copy.to, sealing, owner, &owner.identities());
        }
        assert_clean_version_2(&root);
    }
}

#[test]
fn a_drive_with_two_vaults_in_use_is_split_into_repositories_leaving_the_original() {
    let owner = Key::new();
    let temp = version_1_drive(&[&owner]);
    let root = temp.path();
    let secret = add_document(root, "Private", "", "diary.md", "Secret.\n");
    let before = documents_v1(root, &owner.identities());
    let untouched = snapshot(root);
    let split = match plan_at(root, &request(&owner.recipient)).expect("a plan") {
        Migration::Split(split) => split,
        other => panic!("expected a split, got {other:?}"),
    };
    assert_eq!(
        split.left_behind,
        [".gitattributes", ".gitignore", "README.md", "fjord.json"]
    );

    let target = tempfile::tempdir().expect("temporary directory");
    apply_split(root, &split, &owner, target.path());
    assert_eq!(snapshot(root), untouched, "the original is left as it was");

    let private = target.path().join("Private");
    let moved = secret.trim_start_matches("Private/").to_string();
    assert_eq!(
        documents_v2(&private, std::slice::from_ref(&moved), &owner.identities())[&moved],
        before[&secret]
    );
    assert_eq!(
        read(&target.path().join("Public"), "welcome.md"),
        read(root, "Public/welcome.md")
    );
}

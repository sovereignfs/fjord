// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Version 2 repositories for the command tests. `fjord init` still makes version 1, so these are made with the library's
//! own planners and writer, and then worked on by the binary.

#![allow(dead_code)]

pub mod v1;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use fjord_core::manifest::Manifest;
use fjord_core::scaffold::{self, v2};
use fjord_core::store::Writer;
use fjord_core::{crypto, doc};

/// A person: where their identity is, and their public key.
pub struct Person {
    pub temp: tempfile::TempDir,
    pub config: PathBuf,
    pub recipient: String,
}

pub fn person() -> Person {
    let temp = tempfile::tempdir().expect("temporary directory");
    let config = temp.path().join("config");
    let generated = Command::new(env!("CARGO_BIN_EXE_fjord"))
        .args(["key", "new", "--json"])
        .env("NO_COLOR", "1")
        .env("FJORD_CONFIG_DIR", &config)
        .env_remove("FJORD_IDENTITY")
        .current_dir(temp.path())
        .output()
        .expect("key new");
    assert!(generated.status.success(), "{}", err(&generated));
    let report: serde_json::Value = serde_json::from_slice(&generated.stdout).expect("json");
    let recipient = report["recipient"].as_str().expect("recipient").to_string();
    Person {
        temp,
        config,
        recipient,
    }
}

impl Person {
    pub fn identity(&self) -> PathBuf {
        self.config.join("identity.txt")
    }

    pub fn identity_text(&self) -> String {
        std::fs::read_to_string(self.identity()).expect("identity")
    }

    /// `fjord -C <root> …` as this person.
    pub fn command(&self, root: &Path) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_fjord"));
        command
            .arg("-C")
            .arg(root)
            .env("NO_COLOR", "1")
            .env("FJORD_CONFIG_DIR", &self.config)
            .env("TMPDIR", self.temp.path())
            .env("GIT_AUTHOR_NAME", "Fjord Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
            .env("GIT_COMMITTER_NAME", "Fjord Test")
            .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
            .env_remove("FJORD_IDENTITY")
            .env_remove("EDITOR")
            .env_remove("VISUAL");
        command
    }

    pub fn run(&self, root: &Path, arguments: &[&str]) -> Output {
        self.command(root)
            .args(arguments)
            .output()
            .expect("run fjord")
    }

    /// Run, expect success, and return what was printed.
    pub fn ok(&self, root: &Path, arguments: &[&str]) -> String {
        let output = self.run(root, arguments);
        assert!(
            output.status.success(),
            "fjord {arguments:?}: {}{}",
            out(&output),
            err(&output)
        );
        out(&output)
    }

    /// A new version 2 repository in its own directory, committed.
    pub fn repository(&self, name: &str, kind: v2::NewKind) -> PathBuf {
        let root = self.temp.path().join(name);
        let plan = v2::plan_new(&v2::NewRepository {
            name: name.to_string(),
            generator: "test".to_string(),
            kind,
        })
        .expect("a plan");
        scaffold::write(&root, &plan).expect("write the repository");
        git(&root, &["init", "-q", "-b", "main"]);
        commit_all(&root, "Start");
        root
    }

    pub fn encrypted(&self, name: &str) -> PathBuf {
        let to = v2::Encryption::To(self.recipient.clone());
        self.repository(name, v2::NewKind::Drive(to))
    }

    pub fn plaintext(&self, name: &str) -> PathBuf {
        self.repository(name, v2::NewKind::Drive(v2::Encryption::Plaintext))
    }

    /// An encrypted repository whose files are named by their ids, each in a tar container (spec §7.2).
    pub fn encrypted_by_id(&self, name: &str) -> PathBuf {
        let root = self.encrypted(name);
        let manifest = text(&root, "fjord.json")
            .replace("\"fileNaming\": \"plain\"", "\"fileNaming\": \"id\"")
            .replace("\"container\": \"none\"", "\"container\": \"tar\"");
        assert!(
            manifest.contains("\"id\"") && manifest.contains("\"tar\""),
            "{manifest}"
        );
        write(&root, "fjord.json", manifest.as_bytes());
        commit_all(&root, "Name files by id");
        root
    }

    /// Write an executable stand-in for an editor, running `body` with the document's path as `$1`.
    #[cfg(unix)]
    pub fn editor(&self, name: &str, body: &str) -> String {
        use std::os::unix::fs::PermissionsExt;
        let path = self.temp.path().join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write script");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        path.to_string_lossy().into_owned()
    }

    /// Write `plaintext` as the payload at `path.age`, as the repository lays files down.
    pub fn seal(&self, root: &Path, path: &str, plaintext: &[u8]) {
        let manifest = Manifest::parse(&read(root, "fjord.json")).expect("fjord.json");
        let identities = crypto::parse_identities(&self.identity_text()).expect("identities");
        let writer = Writer::new(&manifest, &identities).expect("a writer");
        let leaf = path.rsplit('/').next().expect("a leaf");
        let payload = writer.seal(leaf, plaintext).expect("seal");
        write(root, &format!("{path}.age"), &payload);
    }

    /// The plaintext of the payload at `path`, read with this person's identity.
    pub fn open(&self, root: &Path, path: &str) -> Vec<u8> {
        let identities = crypto::parse_identities(&self.identity_text()).expect("identities");
        crypto::decrypt(&read(root, path), &identities)
            .expect("decrypt")
            .to_vec()
    }

    pub fn open_text(&self, root: &Path, path: &str) -> String {
        String::from_utf8(self.open(root, path)).expect("text")
    }
}

/// A Doc's text: frontmatter with a new id, and `body`.
pub fn document(title: &str, body: &str) -> String {
    let text = doc::new_document(
        &fjord_core::scalar::new_ulid(),
        title,
        "2026-11-27T09:34:00Z",
    )
    .expect("a document");
    format!("{text}{body}")
}

pub fn read(root: &Path, path: &str) -> Vec<u8> {
    std::fs::read(root.join(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
}

pub fn text(root: &Path, path: &str) -> String {
    String::from_utf8(read(root, path)).expect("text")
}

pub fn write(root: &Path, path: &str, contents: &[u8]) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("create");
    std::fs::write(path, contents).expect("write");
}

pub fn git(root: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(root)
        .args(["-c", "core.excludesFile=/dev/null"])
        .args(arguments)
        .env("GIT_AUTHOR_NAME", "Fjord Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
        .env("GIT_COMMITTER_NAME", "Fjord Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
        .output()
        .expect("git");
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    out(&output)
}

pub fn commit_all(root: &Path, message: &str) {
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "--allow-empty", "-m", message]);
}

pub fn commits(root: &Path) -> usize {
    git(root, &["rev-list", "--count", "HEAD"])
        .trim()
        .parse()
        .expect("a count")
}

/// Every file of the repository but git's, with its bytes: what a refused command must leave as it was.
pub fn digest(root: &Path) -> Vec<(String, Vec<u8>)> {
    files(root)
        .into_iter()
        .map(|path| {
            let bytes = read(root, &path);
            (path, bytes)
        })
        .collect()
}

/// Every file of the repository but git's, from the root, sorted.
pub fn files(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).expect("read_dir") {
            let path = entry.expect("entry").path();
            if path.file_name().is_some_and(|name| name == ".git") {
                continue;
            }
            if path.is_dir() {
                pending.push(path);
            } else {
                let relative = path.strip_prefix(root).expect("below the root");
                found.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    found.sort();
    found
}

pub fn code(output: &Output) -> i32 {
    output.status.code().expect("an exit code")
}

pub fn out(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

pub fn err(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

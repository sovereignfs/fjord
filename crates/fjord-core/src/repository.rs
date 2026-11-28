// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A version 2 repository on disk: one `fjord.json` and no vaults. Spec §2, §3, §6, §7.
//!
//! What each file is, is [`crate::listing`]'s to say, as it is for [`crate::verify`]; this walks the disk and asks it. No
//! payload is read and nothing is decrypted.

use std::fs;
use std::path::{Path, PathBuf};

use crate::listing::{self, FileKind, RepositorySettings};
use crate::manifest::Manifest;
use crate::store::Layout;
use crate::vault::Content;
use crate::{NEWEST_READABLE_VERSION, REPOSITORY_MANIFEST, RESERVED_DIRECTORY};

/// Why a repository could not be read.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    /// `encryption` is neither an object nor `null` (`E307`).
    #[error("fjord.json's encryption is neither an object nor null, so whether the files are encrypted cannot be told (E307)")]
    EncryptionUnreadable,
}

/// A version 2 repository: its root, its manifest and how its files are laid down.
#[derive(Debug, Clone)]
pub struct Repository {
    root: PathBuf,
    manifest: Manifest,
    settings: RepositorySettings,
    layout: Layout,
}

impl Repository {
    /// The repository at `root` if its `fjord.json` declares version 2. `None` if it declares another version, is not JSON,
    /// or is not there: those are for the version 1 reader, or for [`crate::verify`], to say something about.
    pub fn open(root: &Path) -> Result<Option<Self>, Error> {
        let path = root.join(REPOSITORY_MANIFEST);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(source) if source.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(source) => return Err(io(&path, source)),
        };
        let Ok(manifest) = Manifest::parse(&bytes) else {
            return Ok(None);
        };
        if manifest.version() != Some(i64::from(NEWEST_READABLE_VERSION)) {
            return Ok(None);
        }
        let layout = Layout::of_repository(&manifest).ok_or(Error::EncryptionUnreadable)?;
        let settings = RepositorySettings::from_manifest(&manifest);
        Ok(Some(Self {
            root: root.to_path_buf(),
            manifest,
            settings,
            layout,
        }))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn is_encrypted(&self) -> bool {
        self.layout.is_encrypted()
    }

    /// The content directory from the root, `""` for the root itself, and `None` when `content` is unusable. Spec §3.3.
    pub fn content_directory(&self) -> Option<&str> {
        self.settings.content.as_deref()
    }

    /// What the file at a repository-relative path is, or `None` when it is no part of the content.
    pub fn classify(&self, path: &str) -> Option<FileKind> {
        listing::classify_repository_file(path, &self.settings)
    }

    /// Every file that is content, sorted by path: in a plaintext repository the files of its content directory; in an
    /// encrypted one every file but the four spec §6.5 names, those in the clear included. Paths are from the root.
    /// Symbolic links are listed and never followed.
    pub fn contents(&self) -> Result<Vec<Content>, Error> {
        let mut found = Vec::new();
        self.collect("", &mut found)?;
        found.sort_by(|a, b| a.relative.cmp(&b.relative));
        Ok(found)
    }

    fn collect(&self, relative: &str, found: &mut Vec<Content>) -> Result<(), Error> {
        let directory = self.root.join(relative);
        let entries = fs::read_dir(&directory).map_err(|source| io(&directory, source))?;
        for entry in entries {
            let entry = entry.map_err(|source| io(&directory, source))?;
            let name = entry.file_name().to_string_lossy().to_string();
            if name == ".git" || (relative.is_empty() && name == RESERVED_DIRECTORY) {
                continue;
            }
            let child = if relative.is_empty() {
                name
            } else {
                format!("{relative}/{name}")
            };
            let metadata =
                fs::symlink_metadata(entry.path()).map_err(|source| io(&entry.path(), source))?;
            if metadata.is_dir() {
                self.collect(&child, found)?;
                continue;
            }
            let Some(kind) = self.classify(&child) else {
                continue;
            };
            let is_payload = kind == FileKind::Payload;
            let logical = match child.strip_suffix(self.layout.suffix()) {
                Some(logical) if is_payload => logical.to_string(),
                _ => child.clone(),
            };
            found.push(Content {
                relative: child,
                logical,
                is_payload,
                size: metadata.len(),
                modified: metadata.modified().ok(),
            });
        }
        Ok(())
    }
}

fn io(path: &Path, source: std::io::Error) -> Error {
    Error::Io {
        path: path.display().to_string(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repository(manifest: &str, files: &[&str]) -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::tempdir().expect("temp");
        let root = temp.path().to_path_buf();
        fs::write(root.join(REPOSITORY_MANIFEST), manifest).expect("manifest");
        for file in files {
            let path = root.join(file);
            fs::create_dir_all(path.parent().expect("parent")).expect("directory");
            fs::write(path, "x").expect("file");
        }
        (temp, root)
    }

    fn paths(root: &Path) -> Vec<(String, String, bool)> {
        Repository::open(root)
            .expect("open")
            .expect("version 2")
            .contents()
            .expect("contents")
            .into_iter()
            .map(|content| (content.relative, content.logical, content.is_payload))
            .collect()
    }

    const FILES: &[&str] = &[
        "README.md",
        ".gitignore",
        ".gitattributes",
        "a.md",
        "a.md.age",
        "site/b.md",
        "site/README.md",
        ".git/config",
        "deep/.git/config",
        ".fjord/local/x.json",
    ];

    #[test]
    fn an_encrypted_repository_is_everything_but_the_four_clear_files() {
        let (_temp, root) = repository(
            r#"{"fjord":2,"encryption":{"tool":"age","suffix":".age"},"content":"site"}"#,
            FILES,
        );
        let found = paths(&root);
        let expected = [
            ("a.md", "a.md", false),
            ("a.md.age", "a.md", true),
            ("site/README.md", "site/README.md", false),
            ("site/b.md", "site/b.md", false),
        ];
        assert_eq!(
            found,
            expected.map(|(a, b, c)| (a.to_string(), b.to_string(), c))
        );
    }

    #[test]
    fn a_plaintext_repository_is_its_content() {
        let (_temp, root) = repository(r#"{"fjord":2,"content":"site"}"#, FILES);
        let found: Vec<String> = paths(&root).into_iter().map(|(path, ..)| path).collect();
        assert_eq!(found, ["site/README.md", "site/b.md"]);
    }

    #[test]
    fn only_version_2_is_this_modules() {
        for manifest in [
            r#"{"fjord":1}"#,
            r#"{"fjord":3}"#,
            r#"{"fjord":"2"}"#,
            "nonsense",
        ] {
            let (_temp, root) = repository(manifest, &[]);
            assert!(
                Repository::open(&root).expect("open").is_none(),
                "{manifest}"
            );
        }
        let empty = tempfile::tempdir().expect("temp");
        assert!(Repository::open(empty.path()).expect("open").is_none());
    }

    #[test]
    fn an_encryption_that_says_nothing_is_refused() {
        let (_temp, root) = repository(r#"{"fjord":2,"encryption":"yes"}"#, &[]);
        assert!(matches!(
            Repository::open(&root),
            Err(Error::EncryptionUnreadable)
        ));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_directory_is_listed_and_not_followed() {
        let (_temp, root) = repository(r#"{"fjord":2}"#, &["a.md"]);
        std::os::unix::fs::symlink(&root, root.join("loop")).expect("link");
        let found: Vec<String> = paths(&root).into_iter().map(|(path, ..)| path).collect();
        assert_eq!(found, ["a.md", "loop"]);
    }
}

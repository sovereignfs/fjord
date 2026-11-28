// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Vaults and their files, from a listing of paths. Spec §2.1–§2.3, §4, §6.3.
//!
//! A client with no filesystem (a web page that has read a repository's tree from a git host, a
//! phone) has a list of paths and sizes, and fetches a few small files on demand. Everything it
//! needs to know about the *shape* of the repository follows from that list and the vault
//! manifests' bytes: which directories are vaults, which manifests are where §2.3 does not allow
//! them, and what each file in a vault is. This module is that and nothing more: pure, with no
//! filesystem, no `std::path` and no I/O, so it compiles to WebAssembly.
//!
//! It is also the **only** place those rules are written. The filesystem walk the CLI performs
//! ([`crate::vault`], [`crate::verify`]) does not restate them: it lists the files it finds and asks
//! this module, so the web client and the CLI cannot disagree about what a vault is. A test holds
//! both to what the walk said about every fixture before this module existed
//! (`tests/fixtures/discovery.json`).
//!
//! # What a listing cannot say
//!
//! Whether a Markdown file is a Doc (has an `id` in its frontmatter) needs its contents, not its
//! name. A listing classifies by name only: a file that *could* carry frontmatter is a
//! [`FileKind::Doc`] (any `.md`; there is one kind of Doc, spec §8.4), and a client reads it, lazily,
//! to find out whether it is one.

use crate::manifest::{self, ContentField, EncryptionField, Manifest};
use crate::{REPOSITORY_MANIFEST, RESERVED_DIRECTORY, VAULT_MANIFEST};
use std::collections::BTreeMap;

/// One file in a listing: a repository-relative path with forward slashes, and its size in bytes.
///
/// A listing is of files, not directories; a directory exists because a file is inside it. A
/// symbolic link is a file here, as it is in git.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedFile {
    pub path: String,
    pub size: u64,
}

/// Whether a path is invisible to the format: anything inside `.git`, and anything under the root
/// `.fjord/`, which §2.2 reserves for client machinery to be ignored and preserved (§12).
pub(crate) fn ignored(path: &str) -> bool {
    let mut parts = path.split('/');
    if parts.next() == Some(RESERVED_DIRECTORY) && path.contains('/') {
        return true;
    }
    path.split('/').any(|part| part == ".git")
}

/// What a path says about vaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestAt {
    /// Not a vault manifest.
    NotAManifest,
    /// The manifest of the vault in this directory, at any depth below the root. §2.1, §2.3. (Whether
    /// another vault contains it is for [`locate_vaults`], which sees the whole listing.)
    Vault(String),
    /// A vault manifest at the repository root, which would make the root a vault. §2.3. Holds the
    /// file, which is what to report it at.
    Nested(String),
}

/// Whether `path` is a vault manifest, and if so whether it is where one may be: anywhere but the
/// repository root, and not under `.git` or the root `.fjord/`.
pub fn vault_manifest_at(path: &str) -> ManifestAt {
    if ignored(path) {
        return ManifestAt::NotAManifest;
    }
    let (parent, name) = match path.rsplit_once('/') {
        Some((parent, name)) => (Some(parent), name),
        None => (None, path),
    };
    if name != VAULT_MANIFEST {
        return ManifestAt::NotAManifest;
    }
    match parent {
        None => ManifestAt::Nested(path.to_string()),
        Some(parent) => ManifestAt::Vault(parent.to_string()),
    }
}

/// The vaults in a listing, and the manifests that are where they should not be.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Located {
    /// Directories that hold a vault manifest and are inside no other vault, sorted. At any depth.
    pub vaults: Vec<String>,
    /// Where vault manifests are that may not be, in path order: at the repository root, which would
    /// make the root a vault (the file is reported), and inside another vault (the directory is). §2.3.
    pub nested: Vec<String>,
}

/// Which directories are vaults. A directory is a vault **if and only if** it contains
/// `fjord.vault.json`; it may be at any depth below the root, and none is inside another. §2.1, §2.3.
pub fn locate_vaults(files: &[ListedFile]) -> Located {
    let mut sorted: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
    sorted.sort_unstable();

    let mut located = Located::default();
    let mut candidates = Vec::new();
    for path in sorted {
        match vault_manifest_at(path) {
            ManifestAt::NotAManifest => {}
            ManifestAt::Vault(directory) => candidates.push(directory),
            ManifestAt::Nested(at) => located.nested.push(at),
        }
    }
    candidates.sort();
    candidates.dedup();

    // Sorted, a directory comes before everything inside it, so the last vault kept is the only one
    // that can contain the next candidate.
    for directory in candidates {
        let inside = located
            .vaults
            .last()
            .is_some_and(|outer| is_inside(&directory, outer));
        if inside {
            located.nested.push(directory);
        } else {
            located.vaults.push(directory);
        }
    }
    located.nested.sort();
    located
}

/// Whether `path` is `directory` or something inside it.
fn is_inside(path: &str, directory: &str) -> bool {
    path.strip_prefix(directory)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The repository-relative paths of the manifests a client has to read to go on: the vault manifests. (`fjord.json` is the repository's own, and is always at `fjord.json`.)
pub fn manifest_paths(files: &[ListedFile]) -> Vec<String> {
    locate_vaults(files)
        .vaults
        .into_iter()
        .map(|directory| format!("{directory}/{VAULT_MANIFEST}"))
        .collect()
}

/// What a vault's manifest says that decides what its files are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultSettings {
    /// Whether the files are encrypted. §4. An `encryption` that is not an object is not encryption,
    /// as far as reading goes: the caller will already have reported it.
    pub encrypted: bool,
    /// The suffix of an encrypted payload. §6.3. `.age` when the manifest omits it, which `verify`
    /// reports as a missing field, but a reader should still be able to open the vault.
    pub suffix: String,
    /// Files §2.2 reserves, vault-relative: never user documents and never vault content. The
    /// manifest, `.gitignore`, and the recipients file if the manifest declares a usable path (a
    /// manifest is untrusted input: an absolute path, `..` or a backslash is not followed, §5, §11.5).
    pub machinery: Vec<String>,
}

impl VaultSettings {
    pub fn from_manifest(manifest: &Manifest) -> Self {
        let encryption = match manifest.encryption() {
            EncryptionField::Object(object) => Some(object),
            _ => None,
        };
        let suffix = encryption
            .and_then(|object| manifest::object_string(object, manifest::field::SUFFIX))
            .unwrap_or(manifest::SUFFIX_AGE)
            .to_string();

        let mut machinery = vec![VAULT_MANIFEST.to_string(), ".gitignore".to_string()];
        if let Some(declared) = encryption
            .and_then(|object| manifest::object_string(object, manifest::field::RECIPIENTS))
        {
            if crate::path::check_manifest_path(declared).is_none() {
                machinery.push(declared.to_string());
            }
        }

        Self {
            encrypted: encryption.is_some(),
            suffix,
            machinery,
        }
    }
}

/// What a content file is, by its name: of a version 2 repository, or of a version 1 vault. Machinery is not listed: it is not
/// content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    /// An encrypted payload: a file in an encrypted repository (or vault) that ends in the suffix. §6.3.
    Payload,
    /// A file in an encrypted repository (or vault) that is **not** a payload: plaintext where plaintext must never
    /// be (invariant 1). Reported as [`crate::diagnostics::Code::PlaintextInEncryptedVault`].
    Stray,
    /// A file in a plaintext repository (or vault) that ends in the encryption suffix. Reported as
    /// [`crate::diagnostics::Code::EncryptedFileInPlaintextVault`].
    MisplacedPayload,
    /// A `.md` file of plaintext content: a **Doc**, if its frontmatter has a valid `id` (whether it
    /// does is for its contents to say, §8). There is one kind of Doc, and its name says nothing more
    /// about it. §8.4.
    Doc,
    /// Any other plaintext content.
    Other,
}

/// What a vault-relative path is, or `None` if it is machinery.
pub fn classify(relative: &str, settings: &VaultSettings) -> Option<FileKind> {
    if settings
        .machinery
        .iter()
        .any(|reserved| reserved == relative)
    {
        return None;
    }
    let has_suffix = relative.ends_with(settings.suffix.as_str());
    Some(match (settings.encrypted, has_suffix) {
        (true, true) => FileKind::Payload,
        (true, false) => FileKind::Stray,
        (false, true) => FileKind::MisplacedPayload,
        (false, false) if relative.ends_with(".md") => FileKind::Doc,
        (false, false) => FileKind::Other,
    })
}

// --- Version 2 repositories -----------------------------------------------

/// The format's own files at the root of a version 2 repository, plaintext whatever its encryption. §2.2, §6.5.
pub const REPOSITORY_MACHINERY: &[&str] = &[REPOSITORY_MANIFEST, ".gitattributes", ".gitignore"];

/// Plaintext even in an encrypted repository, and no part of its content. §6.5.
pub const ROOT_README: &str = "README.md";

/// What a version 2 repository's `fjord.json` says that decides what its files are. §3.2, §3.3.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositorySettings {
    /// `Some(true)` encrypted, `Some(false)` plaintext, and `None` when `encryption` is present and is neither an object
    /// nor `null`: whether the files are encrypted cannot be told, so none is classified.
    pub encrypted: Option<bool>,
    /// The suffix of a payload. §6.3. `.age` when the manifest omits it.
    pub suffix: String,
    /// Whether files are named by their ids. §7.
    pub id_naming: bool,
    /// The content directory from the root, `""` for the root itself, and `None` when `content` is present and unusable
    /// ([`usable_content`]): then nothing of a plaintext repository is known to be content. §3.3.
    pub content: Option<String>,
}

impl RepositorySettings {
    pub fn from_manifest(manifest: &Manifest) -> Self {
        let (encrypted, encryption) = match manifest.encryption() {
            EncryptionField::Absent | EncryptionField::Null => (Some(false), None),
            EncryptionField::Object(object) => (Some(true), Some(object)),
            EncryptionField::NotAnObject => (None, None),
        };
        let text = |key: &str| encryption.and_then(|object| manifest::object_string(object, key));
        let content = match manifest.content() {
            ContentField::Absent => Some(String::new()),
            ContentField::Path(path) if usable_content(path) => Some(path.to_string()),
            ContentField::Path(_) | ContentField::NotAString => None,
        };
        Self {
            encrypted,
            suffix: text(manifest::field::SUFFIX)
                .unwrap_or(manifest::SUFFIX_AGE)
                .to_string(),
            id_naming: text(manifest::field::FILE_NAMING) == Some("id"),
            content,
        }
    }
}

/// Whether a `content` path can name a directory of the repository: relative, `/`-separated, with no empty, `.` or `..`
/// component, and not git's or the reserved `.fjord/`. §3.3, §5. Whether the directory is there is not a path's to say.
pub fn usable_content(path: &str) -> bool {
    crate::path::check_manifest_path(path).is_none()
        && !ignored_directory(path)
        && path
            .split('/')
            .all(|component| !component.is_empty() && component != ".")
}

fn ignored_directory(path: &str) -> bool {
    path.split('/').next() == Some(RESERVED_DIRECTORY)
        || path.split('/').any(|component| component == ".git")
}

/// What a file of a version 2 repository is, by its repository-relative path, or `None` when it is no part of the content:
/// the format's own files, what git or `.fjord/` hides, a root `README.md` of an encrypted repository, what is outside the
/// content of a plaintext one, and every file when it cannot be told whether the repository is encrypted.
///
/// In an encrypted repository every other file, **at any depth and wherever `content` is**, has to be a payload: `content`
/// says what the kind's content is and relaxes nothing. §6.5.
pub fn classify_repository_file(path: &str, settings: &RepositorySettings) -> Option<FileKind> {
    if ignored(path) || REPOSITORY_MACHINERY.contains(&path) {
        return None;
    }
    let has_suffix = path.ends_with(settings.suffix.as_str());
    match settings.encrypted? {
        true if path == ROOT_README => None,
        true if has_suffix => Some(FileKind::Payload),
        true => Some(FileKind::Stray),
        false => {
            let content = settings.content.as_deref()?;
            if !content.is_empty() && !(path != content && is_inside(path, content)) {
                return None;
            }
            Some(if has_suffix {
                FileKind::MisplacedPayload
            } else if path.ends_with(".md") {
                FileKind::Doc
            } else {
                FileKind::Other
            })
        }
    }
}

/// The name a person knows a file by: a payload without its suffix (`notes.md.age` is `notes.md`);
/// anything else as it is. §6.3.
pub fn logical_name<'a>(relative: &'a str, kind: FileKind, settings: &VaultSettings) -> &'a str {
    match kind {
        FileKind::Payload => relative
            .strip_suffix(settings.suffix.as_str())
            .unwrap_or(relative),
        _ => relative,
    }
}

/// One file of a vault, classified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassifiedFile {
    /// Repository-relative.
    pub path: String,
    /// Relative to the vault's directory.
    pub relative: String,
    /// See [`logical_name`].
    pub logical: String,
    pub kind: FileKind,
    pub size: u64,
}

/// Every file of the vault in `directory`, machinery left out, sorted by path. A vault is nested
/// directories as deep as the user likes (§2.1), and they are all vault content.
pub fn classify_vault(
    directory: &str,
    settings: &VaultSettings,
    files: &[ListedFile],
) -> Vec<ClassifiedFile> {
    let prefix = format!("{directory}/");
    let mut found: Vec<ClassifiedFile> = files
        .iter()
        .filter(|file| !ignored(&file.path))
        .filter_map(|file| {
            let relative = file.path.strip_prefix(&prefix)?;
            let kind = classify(relative, settings)?;
            Some(ClassifiedFile {
                path: file.path.clone(),
                relative: relative.to_string(),
                logical: logical_name(relative, kind, settings).to_string(),
                kind,
                size: file.size,
            })
        })
        .collect();
    found.sort_by(|a, b| a.relative.cmp(&b.relative));
    found
}

/// A vault found in a listing.
#[derive(Debug, Clone)]
pub struct VaultListing {
    /// Repository-relative directory: the vault's address. §2.3.
    pub directory: String,
    /// The parsed manifest, or why it could not be read (it was not provided, or is not JSON). A vault
    /// whose manifest cannot be read has no known content, as in `verify`: whether its files are
    /// encrypted is the manifest's to say.
    pub manifest: Result<Manifest, String>,
    /// What the manifest decides about the files; absent when the manifest could not be read.
    pub settings: Option<VaultSettings>,
    pub files: Vec<ClassifiedFile>,
}

/// What a listing says about a repository's vaults.
#[derive(Debug, Clone, Default)]
pub struct Discovery {
    /// The vaults, at any depth, sorted by directory.
    pub vaults: Vec<VaultListing>,
    /// Vault manifests where they may not be. See [`Located::nested`].
    pub nested: Vec<String>,
}

impl Discovery {
    /// The vault a repository-relative path is inside (or is), if any. A file outside every vault is in
    /// none, which is not a mistake.
    pub fn vault_containing(&self, path: &str) -> Option<&VaultListing> {
        self.vaults
            .iter()
            .find(|vault| is_inside(path, &vault.directory))
    }
}

/// The vaults of a repository and what is in them, from its listing and the bytes of its vault
/// manifests, keyed by repository-relative path (see [`manifest_paths`]). Pure: nothing is read, so a
/// client fetches the manifests it needs and calls this.
pub fn discover(files: &[ListedFile], manifests: &BTreeMap<String, Vec<u8>>) -> Discovery {
    let located = locate_vaults(files);
    let vaults = located
        .vaults
        .into_iter()
        .map(|directory| {
            let at = format!("{directory}/{VAULT_MANIFEST}");
            let manifest = match manifests.get(&at) {
                Some(bytes) => Manifest::parse(bytes).map_err(|err| err.to_string()),
                None => Err(format!("{at}: its bytes were not provided")),
            };
            let settings = manifest.as_ref().ok().map(VaultSettings::from_manifest);
            let files = settings
                .as_ref()
                .map(|settings| classify_vault(&directory, settings, files))
                .unwrap_or_default();
            VaultListing {
                directory,
                manifest,
                settings,
                files,
            }
        })
        .collect();
    Discovery {
        vaults,
        nested: located.nested,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(paths: &[&str]) -> Vec<ListedFile> {
        paths
            .iter()
            .map(|path| ListedFile {
                path: (*path).to_string(),
                size: 10,
            })
            .collect()
    }

    const PLAIN: &[u8] = br#"{"id":"01J8Z3K9T2V4W5X6Y7Z8A9B0C1","name":"Notes","version":1,"createdAt":"2026-01-01T00:00:00Z","fileNaming":"plain","encryption":null}"#;
    const ENCRYPTED: &[u8] =
        br#"{"name":"Private","encryption":{"tool":"age","recipients":"keys/recipients.txt","suffix":".age","container":"none","armor":false}}"#;

    #[test]
    fn a_directory_is_a_vault_if_and_only_if_it_holds_a_vault_manifest() {
        let files = listed(&[
            "fjord.json",
            "Notes/fjord.vault.json",
            "Notes/a.md",
            "Plain/b.md",
            "README.md",
        ]);
        let located = locate_vaults(&files);
        assert_eq!(located.vaults, ["Notes"]);
        assert!(located.nested.is_empty());
    }

    #[test]
    fn vaults_come_back_sorted_by_directory_whatever_order_they_were_listed_in() {
        let files = listed(&[
            "B/fjord.vault.json",
            "A-b/fjord.vault.json",
            "A/fjord.vault.json",
        ]);
        assert_eq!(locate_vaults(&files).vaults, ["A", "A-b", "B"]);
    }

    #[test]
    fn a_manifest_at_the_root_or_inside_another_vault_is_nested_and_is_not_a_vault() {
        let files = listed(&[
            "fjord.vault.json",
            "Notes/fjord.vault.json",
            "Notes/Inner/fjord.vault.json",
            "Notes/Inner/Deeper/fjord.vault.json",
        ]);
        let located = locate_vaults(&files);
        assert_eq!(located.vaults, ["Notes"]);
        // The root one is reported at the file, the others at their directory, in path order.
        assert_eq!(
            located.nested,
            ["Notes/Inner", "Notes/Inner/Deeper", "fjord.vault.json"]
        );
    }

    #[test]
    fn a_vault_may_be_at_any_depth_below_the_root() {
        let files = listed(&[
            "src/content/fjord.vault.json",
            "src/content/posts/a.md",
            "Private/fjord.vault.json",
            "A/B/C/fjord.vault.json",
        ]);
        let located = locate_vaults(&files);
        assert_eq!(located.vaults, ["A/B/C", "Private", "src/content"]);
        assert!(located.nested.is_empty());
    }

    #[test]
    fn a_directory_that_only_shares_a_name_prefix_with_a_vault_is_not_inside_it() {
        // `Notes-old` is beside `Notes`, not inside it.
        let files = listed(&["Notes/fjord.vault.json", "Notes-old/fjord.vault.json"]);
        let located = locate_vaults(&files);
        assert_eq!(located.vaults, ["Notes", "Notes-old"]);
        assert!(located.nested.is_empty());
    }

    #[test]
    fn a_path_is_in_the_vault_that_contains_it_at_any_depth() {
        let files = listed(&["src/content/fjord.vault.json", "src/content/posts/a.md"]);
        let mut manifests = BTreeMap::new();
        manifests.insert("src/content/fjord.vault.json".to_string(), PLAIN.to_vec());
        let found = discover(&files, &manifests);
        let of = |path: &str| found.vault_containing(path).map(|v| v.directory.as_str());
        assert_eq!(of("src/content/posts/a.md"), Some("src/content"));
        assert_eq!(of("src/content"), Some("src/content"));
        assert_eq!(of("src/layouts/a.astro"), None);
        assert_eq!(of("src/content-old/a.md"), None);
        assert_eq!(of("README.md"), None);
    }

    #[test]
    fn the_git_directory_and_the_roots_fjord_directory_are_not_part_of_the_repository() {
        let files = listed(&[
            ".git/x/fjord.vault.json",
            ".fjord/fjord.vault.json",
            ".fjord/cache/fjord.vault.json",
            "V/fjord.vault.json",
            "V/.git/hooks",
        ]);
        let located = locate_vaults(&files);
        assert_eq!(located.vaults, ["V"]);
        assert!(located.nested.is_empty());
        // `.fjord` is only reserved at the root: a vault may have a directory of that name.
        assert_eq!(
            vault_manifest_at("V/.fjord/fjord.vault.json"),
            ManifestAt::Vault("V/.fjord".to_string())
        );
        assert_eq!(vault_manifest_at(".fjord"), ManifestAt::NotAManifest);
    }

    #[test]
    fn the_manifests_to_read_are_the_roots_vaults() {
        let files = listed(&[
            "fjord.json",
            "B/fjord.vault.json",
            "A/fjord.vault.json",
            "A/deep/fjord.vault.json",
        ]);
        assert_eq!(
            manifest_paths(&files),
            ["A/fjord.vault.json", "B/fjord.vault.json"]
        );
    }

    #[test]
    fn settings_come_from_the_manifest() {
        let plain = VaultSettings::from_manifest(&Manifest::parse(PLAIN).unwrap());
        assert!(!plain.encrypted);
        assert_eq!(plain.suffix, ".age");
        assert_eq!(plain.machinery, ["fjord.vault.json", ".gitignore"]);

        let encrypted = VaultSettings::from_manifest(&Manifest::parse(ENCRYPTED).unwrap());
        assert!(encrypted.encrypted);
        assert_eq!(
            encrypted.machinery,
            ["fjord.vault.json", ".gitignore", "keys/recipients.txt"]
        );
    }

    #[test]
    fn a_recipients_path_that_escapes_the_vault_is_not_machinery() {
        // §11.5: a manifest is untrusted input.
        for declared in ["../../etc/passwd", "/etc/passwd", "a\\b"] {
            let text = format!(
                r#"{{"encryption":{{"tool":"age","recipients":{declared:?},"suffix":".age","container":"none","armor":false}}}}"#
            );
            let settings = VaultSettings::from_manifest(&Manifest::parse(text.as_bytes()).unwrap());
            assert_eq!(
                settings.machinery,
                ["fjord.vault.json", ".gitignore"],
                "{declared}"
            );
        }
    }

    #[test]
    fn an_encryption_that_is_not_an_object_is_not_encryption() {
        for text in [r#"{"encryption":null}"#, r#"{"encryption":5}"#, r#"{}"#] {
            assert!(
                !VaultSettings::from_manifest(&Manifest::parse(text.as_bytes()).unwrap()).encrypted,
                "{text}"
            );
        }
    }

    #[test]
    fn files_are_classified_by_name_and_by_the_vault_they_are_in() {
        let plain = VaultSettings::from_manifest(&Manifest::parse(PLAIN).unwrap());
        assert_eq!(classify("a.md", &plain), Some(FileKind::Doc));
        assert_eq!(classify("deep/er/a.md", &plain), Some(FileKind::Doc));
        assert_eq!(classify("a.fj.md", &plain), Some(FileKind::Doc));
        assert_eq!(classify("deep/er/a.fj.md", &plain), Some(FileKind::Doc));
        assert_eq!(classify("photo.png", &plain), Some(FileKind::Other));
        assert_eq!(
            classify("a.md.age", &plain),
            Some(FileKind::MisplacedPayload)
        );
        assert_eq!(classify(".gitignore", &plain), None);
        assert_eq!(classify("fjord.vault.json", &plain), None);

        let encrypted = VaultSettings::from_manifest(&Manifest::parse(ENCRYPTED).unwrap());
        assert_eq!(classify("a.md.age", &encrypted), Some(FileKind::Payload));
        assert_eq!(classify("a.md", &encrypted), Some(FileKind::Stray));
        assert_eq!(classify("keys/recipients.txt", &encrypted), None);
        // Machinery is exactly the declared path, not a file of the same name elsewhere.
        assert_eq!(
            classify("other/recipients.txt", &encrypted),
            Some(FileKind::Stray)
        );
    }

    #[test]
    fn a_payload_is_known_by_its_name_without_the_suffix() {
        let encrypted = VaultSettings::from_manifest(&Manifest::parse(ENCRYPTED).unwrap());
        assert_eq!(
            logical_name("notes.md.age", FileKind::Payload, &encrypted),
            "notes.md"
        );
        assert_eq!(
            logical_name("notes.md", FileKind::Stray, &encrypted),
            "notes.md"
        );
        let plain = VaultSettings::from_manifest(&Manifest::parse(PLAIN).unwrap());
        assert_eq!(
            logical_name("a.md.age", FileKind::MisplacedPayload, &plain),
            "a.md.age"
        );
    }

    #[test]
    fn a_vaults_files_are_everything_under_it_but_machinery_sorted() {
        let files = listed(&[
            "Notes/z.md",
            "Notes/a.md",
            "Notes/sub/b.md",
            "Notes/.gitignore",
            "Notes/fjord.vault.json",
            "Other/c.md",
            "Notes.md",
        ]);
        let settings = VaultSettings::from_manifest(&Manifest::parse(PLAIN).unwrap());
        let found = classify_vault("Notes", &settings, &files);
        assert_eq!(
            found
                .iter()
                .map(|f| f.relative.as_str())
                .collect::<Vec<_>>(),
            ["a.md", "sub/b.md", "z.md"]
        );
        assert_eq!(found[1].path, "Notes/sub/b.md");
        assert!(found
            .iter()
            .all(|f| f.kind == FileKind::Doc && f.size == 10));
    }

    #[test]
    fn discovery_puts_it_together_from_a_listing_and_the_manifests_bytes() {
        let files = listed(&[
            "fjord.json",
            "Notes/fjord.vault.json",
            "Notes/a.md",
            "Secret/fjord.vault.json",
            "Secret/x.md.age",
            "Secret/keys/recipients.txt",
        ]);
        let mut manifests = BTreeMap::new();
        manifests.insert("Notes/fjord.vault.json".to_string(), PLAIN.to_vec());
        manifests.insert("Secret/fjord.vault.json".to_string(), ENCRYPTED.to_vec());

        let found = discover(&files, &manifests);
        let directories: Vec<_> = found.vaults.iter().map(|v| v.directory.as_str()).collect();
        assert_eq!(directories, ["Notes", "Secret"]);
        assert_eq!(found.vaults[0].files.len(), 1);
        assert_eq!(
            found.vaults[1]
                .files
                .iter()
                .map(|f| (f.relative.as_str(), f.logical.as_str(), f.kind))
                .collect::<Vec<_>>(),
            [("x.md.age", "x.md", FileKind::Payload)]
        );
        assert_eq!(
            found
                .vault_containing("Secret/x.md.age")
                .map(|v| v.directory.as_str()),
            Some("Secret")
        );
        assert!(found.vault_containing("README.md").is_none());
        assert!(found.vault_containing("").is_none());
    }

    #[test]
    fn a_vault_whose_manifest_is_missing_or_unreadable_is_listed_with_no_known_content() {
        let files = listed(&[
            "A/fjord.vault.json",
            "A/a.md",
            "B/fjord.vault.json",
            "B/b.md",
        ]);
        let mut manifests = BTreeMap::new();
        manifests.insert("B/fjord.vault.json".to_string(), b"not json".to_vec());
        let found = discover(&files, &manifests);
        for vault in &found.vaults {
            assert!(vault.manifest.is_err(), "{}", vault.directory);
            assert!(vault.settings.is_none());
            assert!(vault.files.is_empty());
        }
    }

    fn repository(text: &str) -> RepositorySettings {
        RepositorySettings::from_manifest(&Manifest::parse(text.as_bytes()).unwrap())
    }

    const V2_ENCRYPTED: &str = r#"{"fjord":2,"encryption":{"tool":"age","recipient":"age1x","suffix":".age","container":"tar","armor":false,"fileNaming":"id"}}"#;

    #[test]
    fn a_version_2_repository_is_read_from_its_manifest() {
        let plain = repository(r#"{"fjord":2}"#);
        assert_eq!(plain.encrypted, Some(false));
        assert_eq!(plain.content.as_deref(), Some(""));
        assert!(!plain.id_naming);
        // Absent and null alike are plaintext. §3.2.
        assert_eq!(repository(r#"{"encryption":null}"#), plain);

        let sealed = repository(V2_ENCRYPTED);
        assert_eq!(sealed.encrypted, Some(true));
        assert_eq!(sealed.suffix, ".age");
        assert!(sealed.id_naming);
    }

    #[test]
    fn an_encryption_that_cannot_be_read_classifies_nothing() {
        for text in [
            r#"{"encryption":true}"#,
            r#"{"encryption":"age"}"#,
            r#"{"encryption":[]}"#,
        ] {
            let settings = repository(text);
            assert_eq!(settings.encrypted, None, "{text}");
            for path in ["a.md", "a.md.age", "src/b.txt"] {
                assert_eq!(
                    classify_repository_file(path, &settings),
                    None,
                    "{text}: {path}"
                );
            }
        }
    }

    #[test]
    fn an_unusable_content_is_no_content() {
        for content in [
            r#""..""#,
            r#""/abs""#,
            r#""a\\b""#,
            r#""""#,
            r#""a//b""#,
            r#""a/""#,
            r#""./a""#,
            r#"".git""#,
            r#""a/.git""#,
            r#"".fjord""#,
            r#"".fjord/cache""#,
            "7",
            "null",
        ] {
            let settings = repository(&format!(r#"{{"content":{content}}}"#));
            assert_eq!(settings.content, None, "{content}");
            assert_eq!(
                classify_repository_file("a.md", &settings),
                None,
                "{content}"
            );
        }
        for content in ["src/content", "_posts", "entries", "a.fjord"] {
            assert!(usable_content(content), "{content}");
        }
    }

    #[test]
    fn a_plaintext_repositorys_content_is_what_is_inside_its_content_directory() {
        let all = repository(r#"{"fjord":2}"#);
        let of = |path: &str, s: &RepositorySettings| classify_repository_file(path, s);
        assert_eq!(of("notes/a.md", &all), Some(FileKind::Doc));
        assert_eq!(of("README.md", &all), Some(FileKind::Doc));
        assert_eq!(of("a.png", &all), Some(FileKind::Other));
        assert_eq!(of("a.md.age", &all), Some(FileKind::MisplacedPayload));
        for machinery in [
            "fjord.json",
            ".gitignore",
            ".gitattributes",
            ".fjord/x",
            "a/.git/b",
        ] {
            assert_eq!(of(machinery, &all), None, "{machinery}");
        }
        // A `.gitignore` below the root is a file like any other.
        assert_eq!(of("notes/.gitignore", &all), Some(FileKind::Other));

        let site = repository(r#"{"fjord":2,"content":"src/content"}"#);
        assert_eq!(of("src/content/post.md", &site), Some(FileKind::Doc));
        assert_eq!(
            of("src/content/deep/er/post.md", &site),
            Some(FileKind::Doc)
        );
        for outside in [
            "src/layouts/a.md",
            "src/content-old/a.md",
            "src/content",
            "README.md",
            "x.age",
        ] {
            assert_eq!(of(outside, &site), None, "{outside}");
        }
    }

    #[test]
    fn everything_in_an_encrypted_repository_is_a_payload_or_a_stray() {
        // `content` relaxes nothing. §6.5.
        let sealed = repository(
            r#"{"content":"entries","encryption":{"tool":"age","recipient":"age1x","suffix":".age","container":"none","armor":false,"fileNaming":"plain"}}"#,
        );
        let of = |path: &str| classify_repository_file(path, &sealed);
        assert_eq!(of("entries/a.md.age"), Some(FileKind::Payload));
        assert_eq!(of("elsewhere/a.md.age"), Some(FileKind::Payload));
        assert_eq!(of("entries/a.md"), Some(FileKind::Stray));
        assert_eq!(of("elsewhere/a.md"), Some(FileKind::Stray));
        // Only the root's own README, the manifest and git's two files are plaintext.
        assert_eq!(of("README.md"), None);
        assert_eq!(of("fjord.json"), None);
        assert_eq!(of(".gitignore"), None);
        assert_eq!(of(".gitattributes"), None);
        for stray in [
            "entries/README.md",
            "entries/.gitignore",
            "readme.md",
            "fjord.vault.json",
        ] {
            assert_eq!(of(stray), Some(FileKind::Stray), "{stray}");
        }
    }

    #[test]
    fn a_fj_md_name_means_nothing_more_than_md() {
        let plain = VaultSettings::from_manifest(&Manifest::parse(PLAIN).unwrap());
        // Spec §8.4: the name says only that it is Markdown, whatever is in it.
        assert_eq!(classify("a.fj.md", &plain), Some(FileKind::Doc));
        assert_eq!(classify("a.fj.md/b.md", &plain), Some(FileKind::Doc));
        assert_eq!(classify("fj.md", &plain), Some(FileKind::Doc));
        assert_eq!(classify(".fj.md", &plain), Some(FileKind::Doc));
        // And a `.fj` that is not Markdown is not a Doc.
        assert_eq!(classify("a.fj", &plain), Some(FileKind::Other));
    }

    #[test]
    fn a_vault_lists_every_markdown_file_as_a_doc_whatever_its_name() {
        let files = listed(&[
            "Notes/fjord.vault.json",
            "Notes/plan.fj.md",
            "Notes/idea.md",
            "Notes/sub/deep.fj.md",
        ]);
        let settings = VaultSettings::from_manifest(&Manifest::parse(PLAIN).unwrap());
        let kinds: Vec<(&str, FileKind)> = classify_vault("Notes", &settings, &files)
            .iter()
            .map(|f| (f.relative.clone(), f.kind))
            .map(|(r, k)| (Box::leak(r.into_boxed_str()) as &str, k))
            .collect();
        assert_eq!(
            kinds,
            [
                ("idea.md", FileKind::Doc),
                ("plan.fj.md", FileKind::Doc),
                ("sub/deep.fj.md", FileKind::Doc)
            ]
        );
    }
}

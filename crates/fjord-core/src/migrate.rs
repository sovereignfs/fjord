// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Moving a version 1 repository (vaults) to version 2. Spec Appendix A.8, RFC 0005 §8.
//!
//! [`plan`] decides, from the paths of a repository and the text of a few of its files, what a migration does. It is pure: it
//! reads and writes nothing and decrypts nothing, so the web client can run it too. A client then applies it, in the order the
//! plan's fields are listed, in **one commit**, and only after the person asked for it.
//!
//! # What a repository becomes
//!
//! - With **one vault that holds files** (a vault with none but its own counts for nothing): that vault becomes the repository,
//!   in place. Its encryption becomes the repository's, `content` names its directory, and its guard moves to the root.
//! - With **several** vaults that hold files, or one encrypted vault beside files that version 2 would not allow in the clear:
//!   it is not changed in place. Each vault that holds files can become a repository of its own ([`Split`]), only on the person's
//!   confirmation, and the original keeps its history and everything else.
//!
//! # What it never does
//!
//! It removes only version 1's own files (a vault's manifest and, of an encrypted vault, its recipients file and a guard that
//! says nothing but the version 1 guard's rules), and only after writing what takes their place. It refuses rather than lose
//! anything: a repository with a checkout under way, a file in the clear in an encrypted vault, a guard a person added rules to,
//! or a manifest it cannot read.

use crate::listing::{self, FileKind, ListedFile, VaultSettings};
use crate::manifest::{self, field, EncryptionField, Kind, Manifest, SUFFIX_AGE, TOOL_AGE};
use crate::scaffold::v2::{self, VERSION};
use crate::scaffold::{self, FileChange, PlannedFile, SetupFile, GITIGNORE, SETUP_GITATTRIBUTES};
use crate::{REPOSITORY_MANIFEST, VAULT_MANIFEST};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// What is known of the repository to migrate.
#[derive(Debug, Clone, Copy)]
pub struct Source<'a> {
    /// The path of **every file on disk** but what is under `.git/` or the root `.fjord/`, relative with forward slashes, as
    /// `verify` walks them: **ignored files too**. A file in the clear in an encrypted vault is ignored by its guard, and
    /// leaving it out would let a migration remove that guard and the next commit take it. A client with no disk gives the
    /// files of the git host's tree, which holds nothing ignored.
    pub files: &'a [&'a str],
    /// `fjord.json`.
    pub manifest: &'a [u8],
    /// Each `fjord.vault.json`, by its path.
    pub vault_manifests: &'a BTreeMap<String, Vec<u8>>,
    /// The text of each `.gitignore` at the root (key `""`) and at a vault's root (key: the vault's directory).
    pub gitignores: &'a BTreeMap<String, String>,
    /// The same for `.gitattributes`.
    pub gitattributes: &'a BTreeMap<String, String>,
    /// The text of each encrypted vault's recipients file, by the vault's directory: whose keys the migration leaves behind.
    pub recipients: &'a BTreeMap<String, String>,
    /// A checkout is under way (spec §6.6): `.fjord/local/checkouts/` holds a record. The caller says, since a listing leaves
    /// out `.fjord/`.
    pub checked_out: bool,
}

/// What the person chose, and what a split needs to make repositories with.
#[derive(Debug, Clone, Default)]
pub struct Request {
    /// The person's own age public key: what every encrypted repository is written to from now on. Needed only if one is.
    pub recipient: Option<String>,
    /// New repository identifiers for a split, one per vault that holds files, in order of directory.
    pub new_ids: Vec<String>,
    /// `createdAt` of the repositories a split makes.
    pub created_at: String,
    /// `generator` of the repositories a split makes.
    pub generator: String,
}

/// How payloads are written from now on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sealing {
    pub recipient: String,
    pub armor: bool,
}

/// A field of a vault's manifest with no place in `fjord.json`, because one of its name is there already or version 2 gives
/// that name a meaning. The client tells the person; the original keeps it in its history (spec A.8).
#[derive(Debug, Clone, PartialEq)]
pub struct Clash {
    pub vault: String,
    pub field: String,
    pub value: Value,
}

/// A migration of the repository itself. Applied in this order: the guard, the merge guard and `.gitkeep`; each payload
/// confirmed or re-encrypted ([`reseal`]); `fjord.json`; the removals.
#[derive(Debug, Clone, PartialEq)]
pub struct InPlace {
    /// The root `.gitignore` with the §6.5 guard, for an encrypted repository that does not have it.
    pub guard: Option<SetupFile>,
    /// `.gitattributes` with spec §9's merge guard, if it is not there.
    pub merge_guard: Option<SetupFile>,
    /// An empty file that keeps a plaintext repository's empty content directory in Git.
    pub keep: Option<String>,
    /// Every payload: each must open with the person's key alone, or be encrypted again to it, before anything is removed.
    pub payloads: Vec<String>,
    /// `fjord.json`, version 2: every field it had but `vaults`, and what the vault's manifest brings.
    pub manifest: String,
    /// Version 1's files that go: vault manifests, and encrypted vaults' recipients files and guards.
    pub removals: Vec<String>,
    /// `None` for a plaintext repository.
    pub sealing: Option<Sealing>,
    /// Vaults that held no files of their own, which go: their directories are not repositories.
    pub empty_vaults: Vec<String>,
    /// Keys the vaults were written to besides the chosen one: they open nothing written from now on, and **still open every
    /// version in the history** (spec §11.4), which the client says.
    pub former_recipients: Vec<String>,
    pub clashes: Vec<Clash>,
}

/// A copy a split makes, from the original to a new repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copy {
    /// In the original repository.
    pub from: String,
    /// In the new one.
    pub to: String,
}

/// A vault made a repository of its own: new files, then the copies, then each payload confirmed or re-encrypted ([`reseal`]).
#[derive(Debug, Clone, PartialEq)]
pub struct SplitRepository {
    /// The vault's directory in the original.
    pub vault: String,
    /// The new repository's name: the vault's.
    pub name: String,
    pub writes: Vec<PlannedFile>,
    /// Files of a plaintext vault, copied byte for byte.
    pub copies: Vec<Copy>,
    /// Payloads of an encrypted vault.
    pub payloads: Vec<Copy>,
    pub sealing: Option<Sealing>,
    pub clashes: Vec<Clash>,
}

/// A repository that is not changed in place: repositories to make from it, when the person confirms. The original is left as
/// it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Split {
    pub repositories: Vec<SplitRepository>,
    /// Files of the original that go to none of them.
    pub left_behind: Vec<String>,
    pub empty_vaults: Vec<String>,
    /// As [`InPlace::former_recipients`].
    pub former_recipients: Vec<String>,
}

/// What a migration of a repository does.
#[derive(Debug, Clone, PartialEq)]
// One is made per migration, and read once: the difference in size between its variants costs nothing.
#[allow(clippy::large_enum_variant)]
pub enum Migration {
    InPlace(InPlace),
    Split(Split),
}

/// Why a repository is not migrated. Nothing is written when one is returned.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    /// `fjord.json` declares another version than 1 (2 needs no migration; a newer one is never written).
    #[error("only a version 1 repository is migrated; this one declares {}", .0.map_or("no version".to_string(), |v| v.to_string()))]
    NotVersion1(Option<i64>),
    /// A manifest that cannot be read, or that says nothing a migration could keep.
    #[error("{path} cannot be used: {reason}")]
    Unreadable { path: String, reason: String },
    /// A file the plan needs the text of was not given.
    #[error("{0} is there but its text was not supplied")]
    NotRead(String),
    #[error("a vault is checked out; check it in first (spec §6.6)")]
    CheckedOut,
    #[error("vaults are inside one another or at the root: {}", .0.join(", "))]
    NestedVaults(Vec<String>),
    #[error("files in the clear in an encrypted vault: {}", .0.join(", "))]
    InTheClear(Vec<String>),
    #[error(".age files in a plaintext vault: {}", .0.join(", "))]
    MisplacedPayloads(Vec<String>),
    #[error("the {vault} vault's encryption cannot be used: {reason}")]
    Encryption { vault: String, reason: String },
    #[error("a site is never encrypted (spec §3.1), and the {0} vault is: decrypt it first")]
    EncryptedSite(String),
    #[error("{0} has rules of your own: move them somewhere else first, since it cannot stay in an encrypted repository")]
    EditedGuard(String),
    #[error("fjord.json already has a \"{0}\" field, which version 2 would use")]
    ManifestClash(String),
    #[error("the only vault is empty, and these files cannot be in the clear in an encrypted repository: {}", .0.join(", "))]
    OutsideFiles(Vec<String>),
    #[error("an encrypted repository needs your age public key")]
    NeedsRecipient,
    #[error("the recipient is not an age X25519 public key (age1…)")]
    NotARecipient,
    #[error("{needed} new identifiers are needed and {given} were supplied")]
    TooFewIds { needed: usize, given: usize },
    #[error("\"{0}\" cannot be a new repository's id: it must be a ULID, and one of its own")]
    InvalidId(String),
    #[error("\"{0}\" is not an RFC 3339 time in UTC")]
    InvalidTimestamp(String),
    #[error("{0} would clash with a new repository's own file")]
    NameClash(String),
}

impl Refusal {
    /// A stable name for the refusal, for a client that reports it.
    pub fn code(&self) -> &'static str {
        match self {
            Refusal::NotVersion1(_) => "not_version_1",
            Refusal::Unreadable { .. } => "unreadable",
            Refusal::NotRead(_) => "not_read",
            Refusal::CheckedOut => "checked_out",
            Refusal::NestedVaults(_) => "nested_vaults",
            Refusal::InTheClear(_) => "in_the_clear",
            Refusal::MisplacedPayloads(_) => "misplaced_payloads",
            Refusal::Encryption { .. } => "encryption",
            Refusal::EncryptedSite(_) => "encrypted_site",
            Refusal::EditedGuard(_) => "edited_guard",
            Refusal::ManifestClash(_) => "manifest_clash",
            Refusal::OutsideFiles(_) => "outside_files",
            Refusal::NeedsRecipient => "needs_recipient",
            Refusal::NotARecipient => "not_a_recipient",
            Refusal::TooFewIds { .. } => "too_few_ids",
            Refusal::InvalidId(_) => "invalid_id",
            Refusal::InvalidTimestamp(_) => "invalid_timestamp",
            Refusal::NameClash(_) => "name_clash",
        }
    }
}

/// The paths whose text [`plan`] needs besides the listing: `fjord.json`, every vault manifest, `.gitignore` and
/// `.gitattributes` at the root and at each vault's root, where they are, and the recipients file each manifest given
/// declares. Call it with no manifests first, read what it names, and call it again with the vault manifests read.
pub fn texts_needed(files: &[&str], vault_manifests: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    let listed = listed(files);
    let vaults = listing::locate_vaults(&listed).vaults;
    let mut needed = vec![REPOSITORY_MANIFEST.to_string()];
    needed.extend(vaults.iter().map(|dir| format!("{dir}/{VAULT_MANIFEST}")));
    for directory in std::iter::once("").chain(vaults.iter().map(String::as_str)) {
        for name in [".gitignore", ".gitattributes"] {
            let path = join(directory, name);
            if files.contains(&path.as_str()) {
                needed.push(path);
            }
        }
    }
    for directory in &vaults {
        let declared = vault_manifests
            .get(&join(directory, VAULT_MANIFEST))
            .and_then(|bytes| Manifest::parse(bytes).ok())
            .and_then(|manifest| recipients_file(&manifest, directory));
        needed.extend(declared.filter(|path| files.contains(&path.as_str())));
    }
    needed
}

/// The recipients file a vault's manifest declares, repository-relative, if it is encrypted and the path is usable.
fn recipients_file(manifest: &Manifest, directory: &str) -> Option<String> {
    // The one file of the vault's own besides its manifest and `.gitignore`.
    VaultSettings::from_manifest(manifest)
        .machinery
        .iter()
        .find(|name| manifest.is_encrypted() && *name != VAULT_MANIFEST && *name != ".gitignore")
        .map(|name| join(directory, name))
}

/// The names `fjord.json` gives a meaning in version 2, which a vault's own fields never take.
const RESERVED: &[&str] = &[
    field::ENCRYPTION,
    field::CONTENT,
    field::VAULTS,
    field::KIND,
    Kind::DRIVE,
    Kind::JOURNAL,
    Kind::SSG,
];

/// A vault's own fields that the migration uses up: its place is taken by the repository's.
const VAULT_FIELDS: &[&str] = &[
    field::FJORD,
    field::ID,
    field::NAME,
    field::CREATED_AT,
    field::ENCRYPTION,
    field::FILE_NAMING,
];

/// The files an encrypted version 2 repository keeps in the clear (spec §6.5).
const IN_THE_CLEAR: &[&str] = &[
    REPOSITORY_MANIFEST,
    ".gitattributes",
    ".gitignore",
    listing::ROOT_README,
];

/// One vault of the source.
struct Vault {
    directory: String,
    raw: Map<String, Value>,
    encrypted: bool,
    /// Its files but for its own (the manifest, its `.gitignore`, its recipients file), repository-relative.
    contents: Vec<String>,
    recipients_file: Option<String>,
    /// The keys its recipients file lists.
    recipients: Vec<String>,
}

impl Vault {
    fn manifest_path(&self) -> String {
        join(&self.directory, VAULT_MANIFEST)
    }

    fn guard_path(&self) -> String {
        join(&self.directory, ".gitignore")
    }

    /// Whether `guard`, this vault's `.gitignore`, says anything the version 1 guard does not: a rule a person added, which
    /// removing the file would lose. Comments and blank lines say nothing to Git, and a guard with fewer rules loses nothing.
    fn added_to_guard(&self, guard: &str) -> bool {
        let recipients = self
            .recipients_file
            .as_deref()
            .map(|path| format!("!{}", &path[self.directory.len() + 1..]));
        rules(guard).any(|rule| {
            !rules(scaffold::vault_guard()).any(|own| own == rule)
                && recipients.as_deref() != Some(rule)
        })
    }

    fn armor(&self) -> bool {
        self.raw
            .get(field::ENCRYPTION)
            .and_then(|e| e.get(field::ARMOR))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }
}

/// The lines of a `.gitignore` that are rules.
fn rules(gitignore: &str) -> impl Iterator<Item = &str> {
    gitignore
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
}

fn join(directory: &str, name: &str) -> String {
    if directory.is_empty() {
        name.to_string()
    } else {
        format!("{directory}/{name}")
    }
}

fn listed(files: &[&str]) -> Vec<ListedFile> {
    files
        .iter()
        .map(|path| ListedFile {
            path: (*path).to_string(),
            size: 0,
        })
        .collect()
}

/// Decide what migrating the repository does, or why it is not migrated.
pub fn plan(source: &Source<'_>, request: &Request) -> Result<Migration, Refusal> {
    let files: Vec<&str> = source
        .files
        .iter()
        .copied()
        .filter(|path| !listing::ignored(path))
        .collect();
    let repository = repository_manifest(source.manifest)?;
    if source.checked_out {
        return Err(Refusal::CheckedOut);
    }
    let vaults = vaults(source, &files)?;
    let kind = repository.kind().declared();

    let holding: Vec<&Vault> = vaults.iter().filter(|v| !v.contents.is_empty()).collect();
    if holding.len() > 1 {
        return split(source, request, &repository, &vaults, &files);
    }
    // The vault that becomes the repository: the one that holds files; when none does, the first encrypted one, so that what was
    // meant to be private stays so, else the only one.
    let chosen: Option<&Vault> = match holding.first() {
        Some(vault) => Some(vault),
        None => vaults
            .iter()
            .find(|v| v.encrypted)
            .or_else(|| (vaults.len() == 1).then(|| &vaults[0])),
    };
    let encrypted = chosen.is_some_and(|v| v.encrypted);
    if kind == Kind::Ssg {
        if let Some(vault) = chosen.filter(|v| v.encrypted) {
            return Err(Refusal::EncryptedSite(vault.directory.clone()));
        }
    }

    let removals = removals(&vaults, &files);
    if encrypted {
        let chosen_files: &[String] = chosen.map_or(&[], |v| v.contents.as_slice());
        let outside: Vec<String> = files
            .iter()
            .filter(|path| {
                !IN_THE_CLEAR.contains(path)
                    && !chosen_files.iter().any(|f| f == *path)
                    && !removals.iter().any(|f| f == *path)
            })
            .map(|path| (*path).to_string())
            .collect();
        if !outside.is_empty() {
            return if holding.is_empty() {
                Err(Refusal::OutsideFiles(outside))
            } else {
                split(source, request, &repository, &vaults, &files)
            };
        }
    }
    in_place(
        source,
        request,
        &repository,
        &vaults,
        chosen,
        &files,
        removals,
    )
}

fn repository_manifest(bytes: &[u8]) -> Result<Manifest, Refusal> {
    let repository = Manifest::parse(bytes).map_err(|err| Refusal::Unreadable {
        path: REPOSITORY_MANIFEST.to_string(),
        reason: err.to_string(),
    })?;
    if repository.version() != Some(1) {
        return Err(Refusal::NotVersion1(repository.version()));
    }
    for name in [field::ENCRYPTION, field::CONTENT] {
        if repository.has(name) {
            return Err(Refusal::ManifestClash(name.to_string()));
        }
    }
    Ok(repository)
}

/// Every vault of the repository, each readable, and with nothing in the clear where it must not be.
fn vaults(source: &Source<'_>, files: &[&str]) -> Result<Vec<Vault>, Refusal> {
    let listed = listed(files);
    let located = listing::locate_vaults(&listed);
    if !located.nested.is_empty() {
        return Err(Refusal::NestedVaults(located.nested));
    }
    let mut found = Vec::new();
    let mut in_the_clear = Vec::new();
    let mut misplaced = Vec::new();
    for directory in located.vaults {
        let path = join(&directory, VAULT_MANIFEST);
        let unreadable = |reason: &str| Refusal::Unreadable {
            path: path.clone(),
            reason: reason.to_string(),
        };
        let bytes = source
            .vault_manifests
            .get(&path)
            .ok_or_else(|| Refusal::NotRead(path.clone()))?;
        let manifest = Manifest::parse(bytes).map_err(|err| unreadable(&err.to_string()))?;
        if manifest.version() != Some(1) {
            return Err(unreadable("it does not declare version 1"));
        }
        let encrypted = match manifest.encryption() {
            EncryptionField::Null => false,
            EncryptionField::Object(encryption) => {
                check_encryption(&manifest, encryption).map_err(|reason| Refusal::Encryption {
                    vault: directory.clone(),
                    reason,
                })?;
                true
            }
            EncryptionField::Absent | EncryptionField::NotAnObject => {
                return Err(unreadable("whether it is encrypted cannot be told"))
            }
        };
        let settings = VaultSettings::from_manifest(&manifest);
        let recipients_file = recipients_file(&manifest, &directory);
        let recipients = match recipients_file.as_deref() {
            Some(file) if files.contains(&file) => source
                .recipients
                .get(&directory)
                .ok_or_else(|| Refusal::NotRead(file.to_string()))?
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with('#'))
                .map(String::from)
                .collect(),
            _ => Vec::new(),
        };
        let classified = listing::classify_vault(&directory, &settings, &listed);
        for file in &classified {
            match file.kind {
                FileKind::Stray => in_the_clear.push(file.path.clone()),
                FileKind::MisplacedPayload => misplaced.push(file.path.clone()),
                FileKind::Payload | FileKind::Doc | FileKind::Other => {}
            }
        }
        found.push(Vault {
            contents: classified.into_iter().map(|file| file.path).collect(),
            raw: manifest.raw().clone(),
            encrypted,
            recipients_file,
            recipients,
            directory,
        });
    }
    if !in_the_clear.is_empty() {
        return Err(Refusal::InTheClear(in_the_clear));
    }
    if !misplaced.is_empty() {
        return Err(Refusal::MisplacedPayloads(misplaced));
    }
    Ok(found)
}

/// A version 1 vault's `encryption`, as far as moving it needs it to be right (spec A.3, §6.4, §7.2).
fn check_encryption(manifest: &Manifest, encryption: &Map<String, Value>) -> Result<(), String> {
    let text = |key: &str| manifest::object_string(encryption, key);
    if text(field::TOOL) != Some(TOOL_AGE) {
        return Err("its tool is not \"age\"".to_string());
    }
    if text(field::SUFFIX) != Some(SUFFIX_AGE) {
        return Err("its suffix is not \".age\"".to_string());
    }
    let container = text(field::CONTAINER);
    if !matches!(container, Some("none" | "tar")) {
        return Err("its container is neither \"none\" nor \"tar\"".to_string());
    }
    if !encryption.get(field::ARMOR).is_some_and(Value::is_boolean) {
        return Err("its armor is not true or false".to_string());
    }
    match (manifest.file_naming(), container) {
        (Some("plain"), _) | (Some("id"), Some("tar")) => Ok(()),
        (Some("id"), _) => Err("it names files by id without a tar container".to_string()),
        _ => Err("its fileNaming is neither \"plain\" nor \"id\"".to_string()),
    }
}

/// Version 1's own files, which an in-place migration removes: each vault's manifest, and an encrypted vault's recipients file
/// and guard. A plaintext vault's `.gitignore` is the person's, and stays.
fn removals(vaults: &[Vault], files: &[&str]) -> Vec<String> {
    let mut removals = Vec::new();
    for vault in vaults {
        removals.push(vault.manifest_path());
        if vault.encrypted {
            removals.extend(vault.recipients_file.clone());
            removals.push(vault.guard_path());
        }
    }
    removals.retain(|path| files.contains(&path.as_str()));
    removals.sort();
    removals
}

/// The keys the vaults were written to besides the chosen one, sorted and without repeats.
fn former_recipients(vaults: &[Vault], chosen: Option<&Sealing>) -> Vec<String> {
    let mut former: Vec<String> = vaults
        .iter()
        .flat_map(|vault| vault.recipients.iter())
        .filter(|key| chosen.is_none_or(|sealing| sealing.recipient != **key))
        .cloned()
        .collect();
    former.sort();
    former.dedup();
    former
}

fn sealing(request: &Request, armor: bool) -> Result<Sealing, Refusal> {
    let recipient = request.recipient.as_ref().ok_or(Refusal::NeedsRecipient)?;
    if !v2::is_recipient(recipient) {
        return Err(Refusal::NotARecipient);
    }
    Ok(Sealing {
        recipient: recipient.clone(),
        armor,
    })
}

/// The `encryption` of spec §3.2 that a vault's becomes: its settings, the one recipient in place of the recipients file, its
/// file naming, and any field of it that this revision does not know.
fn encryption_of(vault: &Vault, sealing: &Sealing, clashes: &mut Vec<Clash>) -> Value {
    let old = vault
        .raw
        .get(field::ENCRYPTION)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let naming = vault.raw.get(field::FILE_NAMING).cloned();
    let mut new = Map::new();
    new.insert(field::TOOL.into(), json!(TOOL_AGE));
    new.insert(field::RECIPIENT.into(), json!(sealing.recipient));
    new.insert(field::SUFFIX.into(), json!(SUFFIX_AGE));
    for key in [field::CONTAINER, field::ARMOR] {
        if let Some(value) = old.get(key) {
            new.insert(key.into(), value.clone());
        }
    }
    if let Some(naming) = naming {
        new.insert(field::FILE_NAMING.into(), naming);
    }
    for (key, value) in old {
        match key.as_str() {
            field::TOOL | field::SUFFIX | field::CONTAINER | field::ARMOR | field::RECIPIENTS => {}
            _ if new.contains_key(&key) => clashes.push(Clash {
                vault: vault.directory.clone(),
                field: format!("{}.{key}", field::ENCRYPTION),
                value,
            }),
            _ => {
                new.insert(key, value);
            }
        }
    }
    Value::Object(new)
}

/// Give a vault's unknown fields a place in `into`, or say they have none (spec A.8, §10.1).
fn move_fields(vault: &Vault, into: &mut Map<String, Value>, clashes: &mut Vec<Clash>) {
    for (key, value) in &vault.raw {
        if VAULT_FIELDS.contains(&key.as_str()) {
            continue;
        }
        if into.contains_key(key) || RESERVED.contains(&key.as_str()) {
            clashes.push(Clash {
                vault: vault.directory.clone(),
                field: key.clone(),
                value: value.clone(),
            });
        } else {
            into.insert(key.clone(), value.clone());
        }
    }
}

/// `text` required for a file that is listed.
fn text_of<'a>(
    texts: &'a BTreeMap<String, String>,
    files: &[&str],
    directory: &str,
    name: &str,
) -> Result<Option<&'a str>, Refusal> {
    let path = join(directory, name);
    if !files.contains(&path.as_str()) {
        return Ok(None);
    }
    texts
        .get(directory)
        .map(|text| Some(text.as_str()))
        .ok_or(Refusal::NotRead(path))
}

fn in_place(
    source: &Source<'_>,
    request: &Request,
    repository: &Manifest,
    vaults: &[Vault],
    chosen: Option<&Vault>,
    files: &[&str],
    removals: Vec<String>,
) -> Result<Migration, Refusal> {
    let encrypted = chosen.filter(|v| v.encrypted);
    // A guard someone changed would be a file in the clear in the new repository, and removing it would lose what they wrote.
    for vault in vaults.iter().filter(|v| v.encrypted) {
        if let Some(guard) = text_of(source.gitignores, files, &vault.directory, ".gitignore")? {
            if vault.added_to_guard(guard) {
                return Err(Refusal::EditedGuard(vault.guard_path()));
            }
        }
    }

    // Without `vaults`, and every other field where it was (`Map::remove` would move one).
    let mut raw: Map<String, Value> = repository
        .raw()
        .iter()
        .filter(|(key, _)| *key != field::VAULTS)
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    raw.insert(field::FJORD.into(), json!(VERSION));
    let mut clashes = Vec::new();
    for vault in vaults {
        move_fields(vault, &mut raw, &mut clashes);
    }
    let sealing = match encrypted {
        Some(vault) => {
            let sealing = sealing(request, vault.armor())?;
            raw.insert(
                field::ENCRYPTION.into(),
                encryption_of(vault, &sealing, &mut clashes),
            );
            Some(sealing)
        }
        None => None,
    };
    // The content is the vault's directory, unless it holds nothing: an encrypted repository then names none, and a plaintext one
    // keeps it with an empty file, since Git keeps no empty folder.
    let mut keep = None;
    if let Some(vault) = chosen {
        if !vault.contents.is_empty() {
            raw.insert(field::CONTENT.into(), json!(vault.directory));
        } else if !vault.encrypted {
            raw.insert(field::CONTENT.into(), json!(vault.directory));
            keep = Some(join(&vault.directory, ".gitkeep"));
        }
    }

    let guard = match &sealing {
        Some(_) => v2::guard_added(text_of(source.gitignores, files, "", ".gitignore")?),
        None => None,
    };
    let merge_guard = match text_of(source.gitattributes, files, "", ".gitattributes")? {
        None => Some(SetupFile {
            path: ".gitattributes".to_string(),
            contents: SETUP_GITATTRIBUTES.to_string(),
            change: FileChange::Create,
        }),
        Some(text) => scaffold::merge_guard_added(Some(text)).map(|contents| SetupFile {
            path: ".gitattributes".to_string(),
            contents,
            change: FileChange::Append,
        }),
    };
    let payloads = encrypted.map(|v| v.contents.clone()).unwrap_or_default();

    Ok(Migration::InPlace(InPlace {
        guard,
        merge_guard,
        keep,
        payloads,
        manifest: scaffold::pretty(&Value::Object(raw)),
        removals,
        empty_vaults: empty_vaults(vaults, chosen),
        former_recipients: former_recipients(vaults, sealing.as_ref()),
        sealing,
        clashes,
    }))
}

fn empty_vaults(vaults: &[Vault], chosen: Option<&Vault>) -> Vec<String> {
    vaults
        .iter()
        .filter(|v| v.contents.is_empty())
        .filter(|v| chosen.is_none_or(|c| c.directory != v.directory))
        .map(|v| v.directory.clone())
        .collect()
}

fn split(
    source: &Source<'_>,
    request: &Request,
    repository: &Manifest,
    vaults: &[Vault],
    files: &[&str],
) -> Result<Migration, Refusal> {
    let holding: Vec<&Vault> = vaults.iter().filter(|v| !v.contents.is_empty()).collect();
    if request.new_ids.len() < holding.len() {
        return Err(Refusal::TooFewIds {
            needed: holding.len(),
            given: request.new_ids.len(),
        });
    }
    if !crate::scalar::is_rfc3339_utc(&request.created_at) {
        return Err(Refusal::InvalidTimestamp(request.created_at.clone()));
    }
    let ids = &request.new_ids[..holding.len()];
    if let Some((_, id)) = ids.iter().enumerate().find(|(n, id)| {
        !crate::scalar::is_ulid(id)
            || ids[..*n].contains(id)
            || repository.string(field::ID) == Some(id)
    }) {
        return Err(Refusal::InvalidId(id.clone()));
    }
    let journal = repository.kind().declared() == Kind::Journal;
    if repository.kind().declared() == Kind::Ssg {
        if let Some(vault) = holding.iter().find(|v| v.encrypted) {
            return Err(Refusal::EncryptedSite(vault.directory.clone()));
        }
    }

    let mut repositories = Vec::new();
    for (vault, id) in holding.iter().zip(&request.new_ids) {
        repositories.push(split_one(source, request, vault, id, journal, files)?);
    }

    // Left behind: everything outside every vault, and a guard someone changed, which the new repositories do not take.
    let mut left_behind: Vec<String> = files
        .iter()
        .filter(|path| {
            !vaults
                .iter()
                .any(|v| path.starts_with(&format!("{}/", v.directory)))
        })
        .map(|path| (*path).to_string())
        .collect();
    for vault in vaults.iter().filter(|v| v.encrypted) {
        if let Some(guard) = text_of(source.gitignores, files, &vault.directory, ".gitignore")? {
            if vault.added_to_guard(guard) {
                left_behind.push(vault.guard_path());
            }
        }
    }
    left_behind.sort();

    let sealed = repositories.iter().find_map(|r| r.sealing.as_ref());
    Ok(Migration::Split(Split {
        former_recipients: former_recipients(vaults, sealed),
        repositories,
        left_behind,
        empty_vaults: empty_vaults(vaults, None),
    }))
}

fn split_one(
    source: &Source<'_>,
    request: &Request,
    vault: &Vault,
    id: &str,
    journal: bool,
    files: &[&str],
) -> Result<SplitRepository, Refusal> {
    let name = vault
        .raw
        .get(field::NAME)
        .and_then(Value::as_str)
        .map(String::from)
        .unwrap_or_else(|| {
            let leaf = vault.directory.rsplit('/').next();
            leaf.unwrap_or(&vault.directory).to_string()
        });
    let mut clashes = Vec::new();
    let mut raw = Map::new();
    raw.insert(field::FJORD.into(), json!(VERSION));
    raw.insert(field::ID.into(), json!(id));
    raw.insert(field::NAME.into(), json!(name));
    raw.insert(field::CREATED_AT.into(), json!(request.created_at));
    raw.insert(field::GENERATOR.into(), json!(request.generator));
    if journal {
        raw.insert(field::KIND.into(), json!(Kind::JOURNAL));
    }
    move_fields(vault, &mut raw, &mut clashes);
    let sealing = if vault.encrypted {
        let sealing = sealing(request, vault.armor())?;
        raw.insert(
            field::ENCRYPTION.into(),
            encryption_of(vault, &sealing, &mut clashes),
        );
        Some(sealing)
    } else {
        None
    };

    let relative = |path: &str| path[vault.directory.len() + 1..].to_string();
    let attributes = text_of(
        source.gitattributes,
        files,
        &vault.directory,
        ".gitattributes",
    )?;
    let mut copies = Vec::new();
    let mut payloads = Vec::new();
    for path in &vault.contents {
        let to = relative(path);
        // The vault's own `.gitattributes` is written with the merge guard, below.
        if to == ".gitattributes" {
            continue;
        }
        if scaffold::fold(&to) == REPOSITORY_MANIFEST {
            return Err(Refusal::NameClash(path.clone()));
        }
        let copy = Copy {
            from: path.clone(),
            to,
        };
        if vault.encrypted {
            payloads.push(copy);
        } else {
            copies.push(copy);
        }
    }

    let gitattributes = match attributes {
        Some(text) => scaffold::merge_guard_added(Some(text)).unwrap_or_else(|| text.to_string()),
        None => v2::GITATTRIBUTES.to_string(),
    };
    let gitignore = if vault.encrypted {
        v2::GUARD.to_string()
    } else {
        match text_of(source.gitignores, files, &vault.directory, ".gitignore")? {
            Some(own) => format!("{GITIGNORE}\n{own}"),
            None => GITIGNORE.to_string(),
        }
    };
    let mut writes = vec![
        PlannedFile {
            path: REPOSITORY_MANIFEST.to_string(),
            contents: scaffold::pretty(&Value::Object(raw)),
        },
        PlannedFile {
            path: ".gitattributes".to_string(),
            contents: gitattributes,
        },
        PlannedFile {
            path: ".gitignore".to_string(),
            contents: gitignore,
        },
    ];
    // A README of the vault's own is the new repository's; otherwise it gets one.
    if !copies
        .iter()
        .any(|copy| scaffold::fold(&copy.to) == scaffold::fold(listing::ROOT_README))
    {
        writes.push(PlannedFile {
            path: listing::ROOT_README.to_string(),
            contents: v2::readme(journal, vault.encrypted),
        });
    }

    Ok(SplitRepository {
        vault: vault.directory.clone(),
        name,
        writes,
        copies,
        payloads,
        sealing,
        clashes,
    })
}

// --- Re-encrypting ---------------------------------------------------------------------------------------------

/// Why a payload could not be made the new repository's.
#[cfg(feature = "crypto")]
#[derive(Debug, thiserror::Error)]
pub enum ResealError {
    /// `own` must hold exactly the one identity of the recipient, or a payload for another of its keys would be kept.
    #[error("the identity given as your own must be the recipient's, and no other")]
    NotOnlyYourKey,
    /// None of the identities opens the payload.
    #[error("none of your identities opens this file: {0}")]
    CannotOpen(crate::crypto::Error),
    #[error(transparent)]
    Crypto(#[from] crate::crypto::Error),
    /// Spec §6.6 (8): what was written did not open to the same bytes, so nothing may be removed.
    #[error("the file encrypted again did not open to the same bytes")]
    Mismatch,
}

/// A payload of a repository being migrated to `recipient`: `None` when it is written to that key alone, as it must be, and so
/// stays byte for byte; otherwise the same bytes (a tar container included) encrypted to that key alone, confirmed to open
/// again to them. Spec A.8, §6.2.
///
/// `own` holds the recipient's identity and no other ([`crate::crypto::identity_for`]); `readers` holds any identity that opens
/// the old payloads, `own`'s included or not.
#[cfg(feature = "crypto")]
pub fn reseal(
    payload: &[u8],
    recipient: &str,
    own: &crate::crypto::Identities,
    readers: &crate::crypto::Identities,
    armor: bool,
) -> Result<Option<Vec<u8>>, ResealError> {
    if own.len() != 1 || !own.holds(recipient) {
        return Err(ResealError::NotOnlyYourKey);
    }
    let one_x25519 =
        crate::crypto::recipient_stanzas(payload).is_some_and(|stanzas| stanzas == ["X25519"]);
    if one_x25519 && crate::crypto::decrypt(payload, own).is_ok() {
        return Ok(None);
    }
    let plaintext = crate::crypto::decrypt(payload, readers).map_err(ResealError::CannotOpen)?;
    let to = crate::crypto::one_recipient(recipient)?;
    let sealed = crate::crypto::encrypt(&plaintext, &to, armor)?;
    if crate::crypto::decrypt(&sealed, own)?[..] != plaintext[..] {
        return Err(ResealError::Mismatch);
    }
    Ok(Some(sealed))
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: &str = "age1ql3z7hjy54pw3hyww5ayyfg7zqgvc7w3j2elw8zmrj2kg5sfn9aqmcac8p";
    const ID: &str = "01jagc4k7pqw2xn8rvty5zb3md";

    /// A repository as a listing and the texts a plan reads.
    #[derive(Default, Clone)]
    struct Repo {
        files: Vec<String>,
        manifest: String,
        vault_manifests: BTreeMap<String, Vec<u8>>,
        gitignores: BTreeMap<String, String>,
        gitattributes: BTreeMap<String, String>,
        recipients: BTreeMap<String, String>,
        checked_out: bool,
    }

    fn vault_manifest(name: &str, encryption: &str, naming: &str, extra: &str) -> String {
        format!(
            r#"{{"fjord":1,"id":"01jagc4k7pr9tbm3ykwx6zq2h{n}","name":"{name}","createdAt":"2026-10-16T09:34:00Z","encryption":{encryption},"fileNaming":"{naming}"{extra}}}"#,
            n = name.len() % 10
        )
    }

    const SEALED: &str = r#"{"tool":"age","recipients":"recipients.txt","suffix":".age","container":"none","armor":false}"#;

    impl Repo {
        fn new(kind: &str) -> Self {
            let kind = if kind.is_empty() {
                String::new()
            } else {
                format!(r#""kind":"{kind}","#)
            };
            let mut repo = Repo {
                manifest: format!(
                    r#"{{"fjord":1,"id":"{ID}","name":"R",{kind}"createdAt":"2026-10-16T09:34:00Z","vaults":[],"later":true,"last":1}}"#
                ),
                ..Repo::default()
            };
            repo.add("fjord.json");
            repo
        }

        fn add(&mut self, path: &str) -> &mut Self {
            self.files.push(path.to_string());
            self
        }

        fn plain_vault(&mut self, dir: &str, files: &[&str]) -> &mut Self {
            let at = format!("{dir}/fjord.vault.json");
            self.add(&at);
            self.vault_manifests
                .insert(at, vault_manifest(dir, "null", "plain", "").into_bytes());
            for file in files {
                self.add(&format!("{dir}/{file}"));
            }
            self
        }

        fn sealed_vault(&mut self, dir: &str, files: &[&str]) -> &mut Self {
            let at = format!("{dir}/fjord.vault.json");
            self.add(&at);
            self.vault_manifests
                .insert(at, vault_manifest(dir, SEALED, "plain", "").into_bytes());
            self.add(&format!("{dir}/recipients.txt"));
            self.recipients
                .insert(dir.to_string(), format!("# keys\n{R}\n"));
            self.add(&format!("{dir}/.gitignore"));
            self.gitignores
                .insert(dir.to_string(), scaffold::vault_guard().to_string());
            for file in files {
                self.add(&format!("{dir}/{file}"));
            }
            self
        }

        fn plan_with(&self, request: &Request) -> Result<Migration, Refusal> {
            let files: Vec<&str> = self.files.iter().map(String::as_str).collect();
            plan(
                &Source {
                    files: &files,
                    manifest: self.manifest.as_bytes(),
                    vault_manifests: &self.vault_manifests,
                    gitignores: &self.gitignores,
                    gitattributes: &self.gitattributes,
                    recipients: &self.recipients,
                    checked_out: self.checked_out,
                },
                request,
            )
        }

        fn plan(&self) -> Result<Migration, Refusal> {
            self.plan_with(&request())
        }

        fn refusal(&self) -> Refusal {
            self.plan().expect_err("refused")
        }

        fn in_place(&self) -> InPlace {
            match self.plan().expect("a plan") {
                Migration::InPlace(plan) => plan,
                other => panic!("expected in place, got {other:?}"),
            }
        }

        fn split(&self) -> Split {
            match self.plan().expect("a plan") {
                Migration::Split(split) => split,
                other => panic!("expected a split, got {other:?}"),
            }
        }
    }

    fn request() -> Request {
        Request {
            recipient: Some(R.to_string()),
            new_ids: vec![
                "01jagc4k7pqw2xn8rvty5zb3m1".to_string(),
                "01jagc4k7pqw2xn8rvty5zb3m2".to_string(),
            ],
            created_at: "2026-11-27T09:34:00Z".to_string(),
            generator: "test".to_string(),
        }
    }

    fn json_of(text: &str) -> Value {
        serde_json::from_str(text).expect("json")
    }

    #[test]
    fn a_fresh_drive_with_an_empty_private_vault_migrates_in_place() {
        let mut repo = Repo::new("");
        repo.plain_vault("Public", &["welcome.md"])
            .sealed_vault("Private", &[]);
        repo.add("README.md");
        let plan = repo.in_place();
        let manifest = json_of(&plan.manifest);
        // Every field but `vaults` stays where it was.
        let keys: Vec<&String> = manifest.as_object().expect("object").keys().collect();
        assert_eq!(
            keys,
            [
                "fjord",
                "id",
                "name",
                "createdAt",
                "later",
                "last",
                "content"
            ]
        );
        assert_eq!(manifest["fjord"], 2);
        assert_eq!(manifest["content"], "Public");
        assert_eq!(manifest["later"], true);
        assert!(manifest.get("vaults").is_none() && manifest.get("encryption").is_none());
        assert_eq!(plan.empty_vaults, ["Private"]);
        assert!(plan.payloads.is_empty() && plan.sealing.is_none() && plan.guard.is_none());
        assert_eq!(
            plan.removals,
            [
                "Private/.gitignore",
                "Private/fjord.vault.json",
                "Private/recipients.txt",
                "Public/fjord.vault.json"
            ]
        );
        // It needs no key: nothing is encrypted.
        let no_key = Request {
            recipient: None,
            ..request()
        };
        repo.plan_with(&no_key).expect("a plan");
    }

    #[test]
    fn an_encrypted_vault_becomes_the_repository_with_its_settings_and_one_recipient() {
        let mut repo = Repo::new("journal");
        let at = "private/journal/fjord.vault.json";
        repo.add(at)
            .add("private/journal/keys/r.txt")
            .add("private/journal/a/x.age");
        repo.vault_manifests.insert(
            at.to_string(),
            vault_manifest(
                "journal",
                r#"{"tool":"age","recipients":"keys/r.txt","suffix":".age","container":"tar","armor":true,"later":7}"#,
                "id",
                r#","color":"blue","content":"x","name2":"y""#,
            )
            .into_bytes(),
        );
        repo.recipients
            .insert("private/journal".to_string(), format!("{R}\n"));
        repo.add(".gitignore");
        repo.gitignores
            .insert(String::new(), "node_modules/\n".to_string());
        let plan = repo.in_place();
        let manifest = json_of(&plan.manifest);
        assert_eq!(manifest["kind"], "journal");
        assert_eq!(manifest["content"], "private/journal");
        assert_eq!(
            manifest["encryption"],
            json!({"tool":"age","recipient":R,"suffix":".age","container":"tar","armor":true,"fileNaming":"id","later":7})
        );
        assert_eq!(manifest["color"], "blue");
        assert_eq!(manifest["name2"], "y");
        // `content` has a meaning of its own, so the vault's field is reported and not taken.
        assert_eq!(
            plan.clashes,
            [Clash {
                vault: "private/journal".to_string(),
                field: "content".to_string(),
                value: json!("x")
            }]
        );
        assert_eq!(plan.payloads, ["private/journal/a/x.age"]);
        assert_eq!(
            plan.removals,
            [
                "private/journal/fjord.vault.json",
                "private/journal/keys/r.txt"
            ]
        );
        assert_eq!(plan.sealing.as_ref().unwrap().recipient, R);
        assert!(plan.sealing.unwrap().armor);
        let guard = plan.guard.expect("a guard");
        assert!(
            guard.contents.starts_with("node_modules/\n") && guard.contents.ends_with(v2::GUARD)
        );
        assert!(scaffold::has_merge_guard(
            &plan.merge_guard.unwrap().contents
        ));
    }

    #[test]
    fn an_empty_vault_keeps_its_encryption_and_a_plaintext_one_its_folder() {
        let mut journal = Repo::new("journal");
        journal.sealed_vault("journal", &[]);
        let plan = journal.in_place();
        assert!(plan.sealing.is_some() && plan.keep.is_none());
        assert!(json_of(&plan.manifest).get("content").is_none());

        let mut plain = Repo::new("journal");
        plain.plain_vault("journal", &[]);
        let plan = plain.in_place();
        assert_eq!(plan.keep.as_deref(), Some("journal/.gitkeep"));
        assert_eq!(json_of(&plan.manifest)["content"], "journal");

        // Several empty ones: the private choice is kept.
        let mut both = Repo::new("");
        both.plain_vault("A", &[]).sealed_vault("B", &[]);
        assert!(both.in_place().sealing.is_some());

        // No vault at all: a plaintext repository.
        let plan = Repo::new("").in_place();
        assert!(plan.sealing.is_none() && plan.removals.is_empty());
    }

    #[test]
    fn several_vaults_with_files_or_outside_files_beside_an_encrypted_one_are_split() {
        let mut drive = Repo::new("");
        drive
            .plain_vault("Public", &["welcome.md", ".gitattributes"])
            .sealed_vault("Private", &["a.md.age"]);
        drive.add("README.md").add("Public/.gitignore");
        drive
            .gitignores
            .insert("Public".to_string(), "*.bak\n".to_string());
        drive
            .gitattributes
            .insert("Public".to_string(), "*.md text\n".to_string());
        let split = drive.split();
        assert_eq!(split.left_behind, ["README.md", "fjord.json"]);
        let vaults: Vec<&str> = split
            .repositories
            .iter()
            .map(|r| r.vault.as_str())
            .collect();
        assert_eq!(vaults, ["Private", "Public"]);
        let private = &split.repositories[0];
        assert_eq!(
            private.payloads,
            [Copy {
                from: "Private/a.md.age".into(),
                to: "a.md.age".into()
            }]
        );
        assert!(private.copies.is_empty());
        let manifest = json_of(&private.writes[0].contents);
        assert_eq!(manifest["id"], "01jagc4k7pqw2xn8rvty5zb3m1");
        assert_eq!(manifest["name"], "Private");
        assert!(manifest.get("content").is_none());
        let public = &split.repositories[1];
        assert_eq!(
            public.copies,
            [Copy {
                from: "Public/welcome.md".into(),
                to: "welcome.md".into()
            }]
        );
        let write = |path: &str| {
            public
                .writes
                .iter()
                .find(|w| w.path == path)
                .map(|w| w.contents.as_str())
        };
        assert!(write(".gitignore").unwrap().ends_with("\n*.bak\n"));
        assert!(write(".gitattributes").unwrap().starts_with("*.md text\n"));
        assert!(scaffold::has_merge_guard(write(".gitattributes").unwrap()));
        assert!(write("README.md").is_some());

        // One encrypted vault beside code is split too; a plaintext one is not.
        let mut beside = Repo::new("");
        beside.sealed_vault("Private", &["a.md.age"]);
        beside.add("package.json");
        assert_eq!(beside.split().left_behind, ["fjord.json", "package.json"]);
        let mut site = Repo::new("ssg");
        site.plain_vault("content", &["post.md"]);
        site.add("package.json");
        site.in_place();
    }

    #[test]
    fn a_plaintext_vaults_gitignore_is_the_persons_and_stays_in_place() {
        let mut repo = Repo::new("");
        repo.plain_vault("notes", &["a.md"]);
        repo.add("notes/.gitignore");
        repo.gitignores
            .insert("notes".to_string(), "*.bak\n".to_string());
        assert_eq!(repo.in_place().removals, ["notes/fjord.vault.json"]);
    }

    #[test]
    fn a_split_leaves_a_guard_someone_added_to_in_the_original() {
        let mut repo = Repo::new("");
        repo.plain_vault("A", &["a.md"])
            .sealed_vault("B", &["b.age"]);
        repo.gitignores.insert(
            "B".to_string(),
            format!("{}!keep.md\n", scaffold::vault_guard()),
        );
        let split = repo.split();
        assert_eq!(split.left_behind, ["B/.gitignore", "fjord.json"]);
    }

    #[test]
    fn a_splits_own_readme_is_kept_and_a_manifest_name_is_refused() {
        let mut drive = Repo::new("");
        drive
            .plain_vault("A", &["Readme.md"])
            .plain_vault("B", &["b.md"]);
        let split = drive.split();
        assert!(split.repositories[0]
            .writes
            .iter()
            .all(|w| w.path != "README.md"));
        drive.add("B/Fjord.json");
        assert_eq!(
            drive.refusal(),
            Refusal::NameClash("B/Fjord.json".to_string())
        );
        let few = Request {
            new_ids: vec![ID.to_string()],
            ..request()
        };
        assert_eq!(
            Repo::new("")
                .plain_vault("A", &["a"])
                .plain_vault("B", &["b"])
                .plan_with(&few),
            Err(Refusal::TooFewIds {
                needed: 2,
                given: 1
            })
        );
    }

    #[test]
    fn nothing_is_migrated_that_would_lose_or_expose_something() {
        let version = |v: &str| {
            let mut repo = Repo::new("");
            repo.manifest = repo.manifest.replace(r#""fjord":1"#, v);
            repo.refusal()
        };
        assert_eq!(version(r#""fjord":2"#), Refusal::NotVersion1(Some(2)));
        assert_eq!(version(r#""fjord":3"#), Refusal::NotVersion1(Some(3)));
        assert_eq!(version(r#""x":1"#), Refusal::NotVersion1(None));
        for field in ["content", "encryption"] {
            assert_eq!(
                version(&format!(r#""fjord":1,"{field}":null"#)),
                Refusal::ManifestClash(field.to_string())
            );
        }

        let mut repo = Repo::new("");
        repo.sealed_vault("Private", &["a.md.age"]);
        let mut checked = repo.clone();
        checked.checked_out = true;
        assert_eq!(checked.refusal(), Refusal::CheckedOut);
        let mut clear = repo.clone();
        clear.add("Private/a.md");
        assert_eq!(
            clear.refusal(),
            Refusal::InTheClear(vec!["Private/a.md".to_string()])
        );
        let mut edited = repo.clone();
        edited.gitignores.insert(
            "Private".to_string(),
            format!("{}!keep.md\n", scaffold::vault_guard()),
        );
        assert_eq!(
            edited.refusal(),
            Refusal::EditedGuard("Private/.gitignore".to_string())
        );
        // Windows line endings, other comments, fewer rules and the vault's own recipients file add nothing.
        for guard in [
            scaffold::vault_guard().replace('\n', "\r\n"),
            "# mine\n*\n!*/\n!*.age\n!recipients.txt\n".to_string(),
            "*\n!*.age\n".to_string(),
        ] {
            let mut kept = repo.clone();
            kept.gitignores.insert("Private".to_string(), guard);
            kept.in_place();
        }
        let mut unread = repo.clone();
        unread.gitignores.clear();
        assert_eq!(
            unread.refusal(),
            Refusal::NotRead("Private/.gitignore".to_string())
        );

        let keyless = Request {
            recipient: None,
            ..request()
        };
        assert_eq!(repo.plan_with(&keyless), Err(Refusal::NeedsRecipient));
        let wrong = Request {
            recipient: Some("ssh-ed25519 AAAA".to_string()),
            ..request()
        };
        assert_eq!(repo.plan_with(&wrong), Err(Refusal::NotARecipient));

        let mut site = Repo::new("ssg");
        site.sealed_vault("content", &["post.md.age"]);
        assert_eq!(
            site.refusal(),
            Refusal::EncryptedSite("content".to_string())
        );
        let mut sites = Repo::new("ssg");
        sites
            .sealed_vault("a", &["x.age"])
            .plain_vault("b", &["y.md"]);
        assert_eq!(sites.refusal(), Refusal::EncryptedSite("a".to_string()));

        let mut nested = Repo::new("");
        nested.plain_vault("A", &["a"]).plain_vault("A/B", &[]);
        assert_eq!(
            nested.refusal(),
            Refusal::NestedVaults(vec!["A/B".to_string()])
        );
        let mut misplaced = Repo::new("");
        misplaced.plain_vault("A", &["x.age"]);
        assert_eq!(
            misplaced.refusal(),
            Refusal::MisplacedPayloads(vec!["A/x.age".to_string()])
        );
        let mut empty = Repo::new("journal");
        empty.sealed_vault("journal", &[]);
        empty.add("notes.md");
        assert_eq!(
            empty.refusal(),
            Refusal::OutsideFiles(vec!["notes.md".to_string()])
        );
    }

    #[test]
    fn a_vault_manifest_that_says_nothing_usable_is_refused() {
        let with = |manifest: &str| {
            let mut repo = Repo::new("");
            repo.add("V/fjord.vault.json");
            repo.vault_manifests.insert(
                "V/fjord.vault.json".to_string(),
                manifest.as_bytes().to_vec(),
            );
            repo.refusal()
        };
        for manifest in [
            "not json".to_string(),
            vault_manifest("V", "null", "plain", "").replace(r#""fjord":1"#, r#""fjord":2"#),
            vault_manifest("V", "true", "plain", ""),
            vault_manifest("V", "null", "plain", "").replace(r#""encryption":null,"#, ""),
        ] {
            assert!(
                matches!(with(&manifest), Refusal::Unreadable { .. }),
                "{manifest}"
            );
        }
        for (encryption, naming) in [
            (SEALED.replace("\"age\"", "\"pgp\""), "plain"),
            (SEALED.replace(".age", ".enc"), "plain"),
            (SEALED.replace("\"none\"", "\"zip\""), "plain"),
            (SEALED.replace("false", "\"no\""), "plain"),
            (SEALED.to_string(), "id"),
            (SEALED.to_string(), "slug"),
        ] {
            assert!(
                matches!(
                    with(&vault_manifest("V", &encryption, naming, "")),
                    Refusal::Encryption { .. }
                ),
                "{encryption} {naming}"
            );
        }
        let mut missing = Repo::new("");
        missing.add("V/fjord.vault.json");
        assert_eq!(
            missing.refusal(),
            Refusal::NotRead("V/fjord.vault.json".to_string())
        );
    }

    #[test]
    fn a_file_hidden_by_an_empty_looking_vaults_guard_is_not_left_to_be_committed() {
        // `Private` looks empty to anything that lists what git would commit: the file is ignored by its guard.
        let mut repo = Repo::new("");
        repo.plain_vault("Public", &["welcome.md"])
            .sealed_vault("Private", &[]);
        repo.add("Private/notes.md");
        assert_eq!(
            repo.refusal(),
            Refusal::InTheClear(vec!["Private/notes.md".to_string()])
        );
    }

    #[test]
    fn the_keys_left_behind_are_named_once_each() {
        let other = "age1zvkyg2lqzraa2lnjvqej32nkuu0ues2s82hzrye869xeexvn73equnujwj";
        let mut repo = Repo::new("");
        repo.sealed_vault("A", &["a.age"]).sealed_vault("B", &[]);
        repo.recipients.insert(
            "A".to_string(),
            format!("# team\n{R}\n  {other}  \nssh-ed25519 AAAA\n\n"),
        );
        repo.recipients
            .insert("B".to_string(), format!("{other}\n"));
        assert_eq!(
            repo.in_place().former_recipients,
            [other, "ssh-ed25519 AAAA"]
        );
        // With nothing encrypted left, every key an empty vault had is left behind.
        let mut plain = Repo::new("");
        plain.plain_vault("A", &["a"]).sealed_vault("B", &[]);
        assert_eq!(plain.in_place().former_recipients, [R]);
        let mut split = Repo::new("");
        split.plain_vault("A", &["a"]).sealed_vault("B", &["b.age"]);
        assert!(split.split().former_recipients.is_empty());
        let mut unread = repo.clone();
        unread.recipients.remove("A");
        assert_eq!(
            unread.refusal(),
            Refusal::NotRead("A/recipients.txt".to_string())
        );
    }

    #[test]
    fn a_split_is_given_ids_and_a_time_that_can_be_written() {
        let mut repo = Repo::new("");
        repo.plain_vault("A", &["a"]).plain_vault("B", &["b"]);
        let with = |ids: [&str; 2], at: &str| {
            repo.plan_with(&Request {
                new_ids: ids.map(String::from).to_vec(),
                created_at: at.to_string(),
                ..request()
            })
        };
        let good = ["01jagc4k7pqw2xn8rvty5zb3m1", "01jagc4k7pqw2xn8rvty5zb3m2"];
        let now = "2026-11-27T09:34:00Z";
        with(good, now).expect("a plan");
        for ids in [
            ["", good[1]],
            [good[0], good[0]],
            [good[0], ID],
            ["not-a-ulid", good[1]],
        ] {
            assert!(
                matches!(with(ids, now), Err(Refusal::InvalidId(_))),
                "{ids:?}"
            );
        }
        for at in ["", "2026-11-27", "2026-11-27T09:34:00+01:00"] {
            assert_eq!(
                with(good, at),
                Err(Refusal::InvalidTimestamp(at.to_string()))
            );
        }
        assert!(matches!(
            Repo::new("")
                .plain_vault("A", &["a"])
                .plain_vault("B", &["b"])
                .plan_with(&Request::default()),
            Err(Refusal::TooFewIds { .. })
        ));
    }

    #[test]
    fn the_texts_a_plan_reads_are_the_manifests_and_the_roots_git_files() {
        let files = [
            "fjord.json",
            ".gitignore",
            "A/fjord.vault.json",
            "A/.gitignore",
            "A/deep/.gitignore",
            "A/.gitattributes",
            "README.md",
        ];
        let none = BTreeMap::new();
        assert_eq!(
            texts_needed(&files, &none),
            [
                "fjord.json",
                "A/fjord.vault.json",
                ".gitignore",
                "A/.gitignore",
                "A/.gitattributes"
            ]
        );
        // Once the manifests are read, the recipients file one declares is asked for too.
        let mut files = files.to_vec();
        files.push("A/keys.txt");
        let manifests = BTreeMap::from([(
            "A/fjord.vault.json".to_string(),
            vault_manifest(
                "A",
                &SEALED.replace("recipients.txt", "keys.txt"),
                "plain",
                "",
            )
            .into_bytes(),
        )]);
        assert_eq!(
            texts_needed(&files, &manifests).last().map(String::as_str),
            Some("A/keys.txt")
        );
    }
}

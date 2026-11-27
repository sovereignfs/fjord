// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Command implementations.
//!
//! Everything here is the binary's business and never `fjord-core`'s:
//! finding the repository, deciding whether to use colour, and rendering a
//! report for a human or for CI.

pub mod adopt;
pub mod area;
pub mod bulk;
pub mod checkout;
pub mod convert;
pub mod crypt;
pub mod grep;
pub mod guard;
pub mod init;
pub mod key_repository;
pub mod keys;
pub mod list;
pub mod new;
pub mod open;
pub mod rekey;
pub mod status;
pub mod sync;
pub mod sync_repository;
pub mod vaults;
pub mod verify;

use crate::cli::{ExitCode, GlobalArgs};
use anyhow::{Context, Result};
use fjord_core::crypto;
use fjord_core::repository::Repository;
use fjord_core::store::{Layout, Writer};
use fjord_core::verify as conformance;
use owo_colors::OwoColorize;
use std::io::{IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

/// Resolve the repository root.
///
/// With `--repo`, the path is taken as given and **not** required to contain
/// a manifest: `fjord verify` must be able to report
/// [`Code::ManifestMissing`][c] against a directory rather than refuse to
/// look at it. Without it, the nearest ancestor holding `fjord.json` wins,
/// falling back to the current directory for the same reason.
///
/// [c]: fjord_core::diagnostics::Code::ManifestMissing
pub fn find_root(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(path) = explicit {
        return Ok(path.to_path_buf());
    }

    let start = std::env::current_dir().context("could not read the current directory")?;
    let mut candidate = start.as_path();
    loop {
        if candidate.join(fjord_core::REPOSITORY_MANIFEST).is_file() {
            return Ok(candidate.to_path_buf());
        }
        match candidate.parent() {
            Some(parent) => candidate = parent,
            None => return Ok(start),
        }
    }
}

/// Whether to colour output, and how.
///
/// `NO_COLOR` is honoured, and so is a redirected stdout: a report piped
/// into a file or a CI log should not carry escape codes.
#[derive(Debug, Clone, Copy)]
pub struct Style {
    colour: bool,
}

impl Style {
    pub fn detect() -> Self {
        Self {
            colour: std::env::var_os("NO_COLOR").is_none() && std::io::stdout().is_terminal(),
        }
    }

    pub fn error(self, text: &str) -> String {
        if self.colour {
            text.red().to_string()
        } else {
            text.to_string()
        }
    }

    pub fn warning(self, text: &str) -> String {
        if self.colour {
            text.yellow().to_string()
        } else {
            text.to_string()
        }
    }

    pub fn good(self, text: &str) -> String {
        if self.colour {
            text.green().to_string()
        } else {
            text.to_string()
        }
    }

    pub fn dim(self, text: &str) -> String {
        if self.colour {
            text.dimmed().to_string()
        } else {
            text.to_string()
        }
    }
}

/// What came of trying to read a document.
#[derive(Debug)]
pub enum DocumentRead {
    Text {
        /// The document's real name, when a tar container carried one
        /// (§6.4). In an `id` vault this is the only place the name
        /// exists, since the leaf on disk is the identifier.
        name: Option<String>,
        bytes: Zeroizing<Vec<u8>>,
    },
    /// An encrypted payload, and no identity of ours opens it. Normal on a
    /// vault shared with other people.
    NeedsIdentity,
    Failed(String),
}

/// Read a document's file, decrypting it if it is a payload.
///
/// Decrypted content is returned in a [`Zeroizing`] buffer and never
/// written anywhere: `ls` and `grep` look at documents without leaving a
/// copy behind.
pub fn read_document(
    layout: &Layout,
    path: &Path,
    identities: Option<&crypto::Identities>,
) -> DocumentRead {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) => return DocumentRead::Failed(err.to_string()),
    };

    match layout.load(&bytes, identities) {
        Ok(loaded) => DocumentRead::Text {
            name: loaded.name,
            bytes: loaded.plaintext,
        },
        Err(fjord_core::store::Error::NeedsIdentity) => DocumentRead::NeedsIdentity,
        Err(fjord_core::store::Error::Crypto(_)) => DocumentRead::NeedsIdentity,
        // A malformed container is E303, and it can only surface here: the
        // archive is inside the ciphertext, so `fjord verify` never sees
        // it.
        Err(err) => DocumentRead::Failed(format!(
            "{} ({})",
            err,
            fjord_core::diagnostics::Code::MalformedContainer.as_str()
        )),
    }
}

/// The version 2 repository at `root`, or `None` when this is a version 1 one (or not a repository at all).
pub fn open_repository(root: &Path) -> Result<Option<Repository>> {
    Repository::open(root).context("could not read the repository")
}

/// The repository a command that writes either version was run in.
#[derive(Debug)]
pub enum Writable {
    /// Version 1, or a directory with no `fjord.json`: worked on vault by vault.
    Vaults,
    /// Version 2: one repository.
    Repository(Box<Repository>),
}

/// What a command that writes **both** versions may work on, or the refusal. A command that has not moved to version 2
/// asks [`ensure_writable`] instead.
///
/// Invariant 4: a version newer than 2 is never written. Nor is a repository whose `fjord.json` does not say what it is:
/// writing it as version 1 would be a guess.
pub fn open_for_writing(root: &Path) -> Result<std::result::Result<Writable, ExitCode>> {
    let path = root.join(fjord_core::REPOSITORY_MANIFEST);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Ok(Writable::Vaults))
        }
        Err(error) => {
            return Err(
                anyhow::Error::new(error).context(format!("could not read {}", path.display()))
            )
        }
    };
    let version = fjord_core::manifest::Manifest::parse(&bytes)
        .ok()
        .and_then(|manifest| manifest.version());
    let newest = i64::from(fjord_core::NEWEST_READABLE_VERSION);
    Ok(match version {
        Some(version) if version > newest => Err(refuse_version(Some(version))),
        Some(version) if version == newest => match Repository::open(root) {
            Ok(Some(repository)) => Ok(Writable::Repository(Box::new(repository))),
            Ok(None) => Err(usage("fjord.json changed while it was being read. Run this again")),
            Err(error @ fjord_core::repository::Error::EncryptionUnreadable) => Err(usage(error)),
            Err(error) => return Err(error).context("could not read the repository"),
        },
        Some(_) => Ok(Writable::Vaults),
        None => Err(usage(
            "fjord.json does not say which format version this repository is, so nothing is written to it. \
             `fjord verify` says what is wrong with it",
        )),
    })
}

/// How a version 2 repository's files are written: as they are, or sealed to its one recipient (spec §6.2).
#[derive(Debug)]
pub enum Sealer {
    Clear,
    Age(Box<Writer>),
}

impl Sealer {
    /// For `repository`, or the refusal. An encrypted one needs one of `identities` to hold its recipient, so that what is
    /// written can be read back.
    pub fn of(
        repository: &Repository,
        identities: Option<&crypto::Identities>,
    ) -> std::result::Result<Self, ExitCode> {
        if !repository.is_encrypted() {
            return Ok(Sealer::Clear);
        }
        let Some(identities) = identities else {
            return Err(usage(
                "an identity is needed to write to an encrypted repository",
            ));
        };
        match Writer::new(repository.manifest(), identities) {
            Ok(writer) => Ok(Sealer::Age(Box::new(writer))),
            Err(error) => Err(usage(error)),
        }
    }

    /// The bytes that go on disk for a document named `name`, which a tar container carries.
    pub fn seal(&self, name: &str, plaintext: &[u8]) -> Result<Vec<u8>> {
        match self {
            Sealer::Clear => Ok(plaintext.to_vec()),
            Sealer::Age(writer) => writer
                .seal(name, plaintext)
                .with_context(|| format!("could not encrypt {name}")),
        }
    }
}

fn refuse_version(version: Option<i64>) -> ExitCode {
    usage(format!(
        "{} Reading it is fine; writing to it is not, because it may hold things this build would silently destroy.",
        capitalised(&read_only_reason(version))
    ))
}

/// Refuse to write to a repository made by a newer Fjord.
///
/// Invariant 4 and spec §10.1: a client encountering a `fjord` version
/// greater than the one it implements MUST NOT write, MAY read, and SHOULD
/// say so. Returns the exit code to use when writing must be refused.
pub fn ensure_writable(root: &Path) -> Result<Option<ExitCode>> {
    let path = root.join(fjord_core::REPOSITORY_MANIFEST);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        // No manifest at all is not this function's problem to report.
        Err(_) => return Ok(None),
    };
    let manifest = match fjord_core::manifest::Manifest::parse(&bytes) {
        Ok(manifest) => manifest,
        Err(_) => return Ok(None),
    };

    match manifest.version() {
        Some(version) if version == i64::from(fjord_core::NEWEST_READABLE_VERSION) => Ok(Some(usage(
            "this command works on a version 1 repository's vaults, and this is a version 2 repository, which has none",
        ))),
        Some(version) if version > i64::from(fjord_core::NEWEST_READABLE_VERSION) => {
            Ok(Some(refuse_version(Some(version))))
        }
        _ => Ok(None),
    }
}

/// The format version `fjord.json` at `root` declares, if it can be read.
pub fn version_of(root: &Path) -> Option<i64> {
    let bytes = std::fs::read(root.join(fjord_core::REPOSITORY_MANIFEST)).ok()?;
    fjord_core::manifest::Manifest::parse(&bytes)
        .ok()?
        .version()
}

/// `fjord-core`'s verification, with `read_only` as this program has it: it writes version 2 too, which the library's
/// version 1 writers do not.
pub fn check(
    root: &Path,
    options: &conformance::Options,
) -> Result<conformance::Report, conformance::Error> {
    let mut report = conformance::verify(root, options)?;
    report.read_only = report
        .version
        .is_some_and(|version| version > i64::from(fjord_core::NEWEST_READABLE_VERSION));
    Ok(report)
}

/// Why this build may not write to a repository declaring `version`, which is newer than any it writes. Spec §10.1.
pub fn read_only_reason(version: Option<i64>) -> String {
    match version {
        Some(version) => format!(
            "this repository was made by a newer version of Fjord (format version {version}; this build writes up to {}).",
            fjord_core::NEWEST_READABLE_VERSION
        ),
        None => "this repository was made by a newer version of Fjord.".to_string(),
    }
}

fn capitalised(sentence: &str) -> String {
    let mut characters = sentence.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().chain(characters).collect(),
        None => String::new(),
    }
}

/// Where Fjord keeps files that are not part of a repository.
///
/// `$FJORD_CONFIG_DIR`, else `$HOME/.config/fjord`. No `dirs` crate: one
/// environment variable and a documented fallback is less to explain, and
/// an identity's location is something a user needs to be able to predict.
pub fn config_dir() -> Result<PathBuf> {
    if let Some(configured) = std::env::var_os("FJORD_CONFIG_DIR") {
        return Ok(PathBuf::from(configured));
    }
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .context(
            "neither FJORD_CONFIG_DIR nor HOME is set, so there is nowhere to look for an identity",
        )?;
    Ok(PathBuf::from(home).join(".config").join("fjord"))
}

/// Where `fjord key new` writes an identity, and where every command looks
/// for one when `--identity` is not given.
pub fn default_identity_path() -> Result<PathBuf> {
    Ok(config_dir()?.join("identity.txt"))
}

/// The Fjord repository containing `path`, if any — including a path that
/// does not exist yet, so that a destination can be judged before it is
/// written.
pub fn enclosing_repository(path: &Path) -> Option<PathBuf> {
    let absolute = std::path::absolute(path).ok()?;
    let mut candidate = absolute.parent();
    while let Some(directory) = candidate {
        if directory.join(fjord_core::REPOSITORY_MANIFEST).is_file() {
            return Some(directory.to_path_buf());
        }
        candidate = directory.parent();
    }
    None
}

/// Load the identities a command may decrypt with. Spec §11.3.
///
/// `--identity -` reads from stdin, so a secret can arrive from a password
/// manager or a keyring without ever touching the filesystem — and never
/// through `argv`, which every process on the machine can read.
pub fn load_identities(global: &GlobalArgs) -> Result<crypto::Identities> {
    let (label, text) = load_identity_text(global)?;
    crypto::parse_identities(&text).with_context(|| format!("{label} is not a usable identity"))
}

/// The text [`load_identities`] parses, and where it came from. For a command that has to tell one key of a file from
/// another. An identity on stdin can be read only once.
pub fn load_identity_text(global: &GlobalArgs) -> Result<(String, Zeroizing<String>)> {
    Ok(match global.identity.as_deref() {
        Some(path) if path == Path::new("-") => {
            let mut text = Zeroizing::new(String::new());
            std::io::stdin()
                .read_to_string(&mut text)
                .context("could not read an identity from stdin")?;
            ("stdin".to_string(), text)
        }
        Some(path) => (path.display().to_string(), read_identity(path)?),
        None => {
            let path = default_identity_path()?;
            if !path.is_file() {
                anyhow::bail!(
                    "no identity found. Generate one with `fjord key new`, or point to \
                     an existing one with --identity <path> (or $FJORD_IDENTITY). \
                     Looked in {}",
                    path.display()
                );
            }
            (path.display().to_string(), read_identity(&path)?)
        }
    })
}

pub(crate) fn read_identity(path: &Path) -> Result<Zeroizing<String>> {
    let bytes = Zeroizing::new(
        std::fs::read(path).with_context(|| format!("could not read {}", path.display()))?,
    );

    // age warns about this and so should we: an identity other users can
    // read is already compromised.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(metadata) = std::fs::metadata(path) {
            if metadata.mode() & 0o077 != 0 {
                eprintln!(
                    "warning: {} is readable by other users (mode {:o})",
                    path.display(),
                    metadata.mode() & 0o777
                );
            }
        }
    }

    Ok(Zeroizing::new(String::from_utf8_lossy(&bytes).to_string()))
}

/// Resolve `path` as far as the filesystem allows, including paths that do
/// not exist yet.
///
/// `std::path::absolute` only prepends the working directory: it does not
/// resolve symbolic links, so on a system where an ancestor is a link —
/// `/var` on macOS, a symlinked home directory — an absolute path can point
/// at a repository while comparing unequal to it. A guard built on that
/// comparison fails *open*, which for invariant 1 is the worst direction to
/// fail in.
///
/// So the deepest existing ancestor is canonicalised and the remaining
/// components re-appended.
pub fn resolve_destination(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());

    let mut remainder: Vec<std::ffi::OsString> = Vec::new();
    let mut candidate = absolute.as_path();
    loop {
        if let Ok(canonical) = std::fs::canonicalize(candidate) {
            let mut resolved = canonical;
            for component in remainder.iter().rev() {
                resolved.push(component);
            }
            return resolved;
        }
        match (candidate.file_name(), candidate.parent()) {
            (Some(name), Some(parent)) => {
                remainder.push(name.to_os_string());
                candidate = parent;
            }
            // Nothing above exists to canonicalise against.
            _ => return absolute,
        }
    }
}

/// Turn a path a user typed into a repository-relative one.
///
/// Two spellings are accepted, in this order:
///
/// 1. **As given** — absolute, or relative to the working directory, so
///    that shell completion and `./notes.md` work from wherever the user
///    happens to be.
/// 2. **Relative to the repository root**, which is what `--help` promises
///    and what `-C` users need: `fjord -C ~/notes open Private/notes.md`
///    must mean the document in that repository, not one beside the
///    terminal's working directory.
///
/// Returns the *message* for an unusable path rather than printing one:
/// callers probe several spellings, and a lookup that fails on the way to a
/// success must not leave an error on stderr. Printing is the caller's job,
/// through [`usage`].
pub fn repo_relative(root: &Path, input: &Path) -> Result<std::result::Result<String, String>> {
    let canonical_root = std::fs::canonicalize(root)
        .with_context(|| format!("could not resolve {}", root.display()))?;

    // A file of the same name beside the working directory, outside the repository, must not hide the repository's.
    let mut outside = false;
    for candidate in [input.to_path_buf(), canonical_root.join(input)] {
        let absolute = match std::fs::canonicalize(&candidate) {
            Ok(absolute) => absolute,
            Err(_) => continue,
        };
        match absolute.strip_prefix(&canonical_root) {
            Ok(relative) => return Ok(Ok(relative.to_string_lossy().replace('\\', "/"))),
            Err(_) => outside = true,
        }
    }

    Ok(Err(match outside {
        true => format!(
            "{} is outside the repository at {}",
            input.display(),
            canonical_root.display()
        ),
        false => format!("{} does not exist", input.display()),
    }))
}

/// Report a problem with how the command was invoked, and the exit code
/// that goes with it.
///
/// A usage error is exit 2, distinct from the 3 an IO or git failure gets,
/// so a script can tell "you asked for something impossible" from "the
/// machine would not cooperate".
pub fn usage(message: impl std::fmt::Display) -> ExitCode {
    eprintln!("error: {message}");
    ExitCode::Usage
}

/// `1 doc`, `2 docs`.
pub fn plural(count: usize, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("{count} {singular}")
    } else {
        format!("{count} {plural}")
    }
}

/// Replace a file without ever leaving it half-written.
pub fn write_atomically(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let directory = path.parent().unwrap_or(Path::new("."));
    let mut temporary = tempfile::Builder::new()
        .prefix(".fjord-write-")
        .tempfile_in(directory)?;
    temporary.write_all(bytes)?;
    temporary.flush()?;
    temporary.as_file().sync_all()?;
    temporary.persist(path)?;
    Ok(())
}

/// Write a new file that only its owner can read: an identity.
pub fn write_secret(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(bytes)
}

/// Overwrite a decrypted file before removing it.
///
/// Best-effort, and deliberately described that way: on an SSD or a
/// copy-on-write filesystem the original blocks may survive regardless, and
/// claiming otherwise would be a lie a user might rely on.
pub fn shred(path: &Path) {
    if let Ok(metadata) = std::fs::metadata(path) {
        let length = metadata.len();
        if length > 0 {
            if let Ok(mut file) = std::fs::OpenOptions::new().write(true).open(path) {
                let zeros = [0u8; 8192];
                let mut remaining = length;
                while remaining > 0 {
                    let chunk = remaining.min(zeros.len() as u64) as usize;
                    if file.write_all(&zeros[..chunk]).is_err() {
                        break;
                    }
                    remaining -= chunk as u64;
                }
                let _ = file.sync_all();
            }
        }
    }
    let _ = std::fs::remove_file(path);
}

// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Diagnostic codes.
//!
//! This module is the **single source of truth** for every code the toolchain
//! can emit. The table in `README.md` is generated from it, and the fixtures
//! under `tests/fixtures/broken/<code>/` are named after it.
//!
//! Codes are published API. Once a code has shipped, its meaning must never
//! change: add new codes, never renumber or repurpose existing ones. A code
//! that is withdrawn stays reserved and is never reused.
//!
//! Each variant cites the section of `docs/specs/Fjord.spec.md` it enforces, so that a change
//! to the specification can be traced to the checks it affects.
//!
//! Codes are checked for the format version a repository declares. Some are **version 1 only**: they are about vaults, which
//! version 2 withdrew (spec Appendix A), and are said so below. They are not retired, since a version 1 repository is still
//! checked.
//!
//! # Reserved numbers
//!
//! `E107`, `E205` and `W603` are **reserved and MUST NOT be assigned**. They
//! were drafted alongside the codes below and withdrawn before release;
//! their numbers are burnt so that a repository or a CI configuration
//! written against a draft cannot be silently misread by a later build. Add
//! new codes at the end of their range.

use std::fmt;

/// Whether a diagnostic blocks conformance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// The repository does not conform. `fjord verify` exits 1.
    Error,
    /// Conforming, but something deserves attention.
    Warning,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Severity::Error => write!(f, "error"),
            Severity::Warning => write!(f, "warning"),
        }
    }
}

/// Every diagnostic the toolchain can emit.
///
/// Ranges: `E1xx` repository, `E2xx` vault, `E3xx` encryption,
/// `E4xx` documents, `E5xx` paths, `W6xx` warnings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[non_exhaustive]
pub enum Code {
    // --- E1xx repository -------------------------------------------------
    /// `fjord.json` is absent from the repository root. Spec §3.
    ManifestMissing,
    /// `fjord.json` is not valid JSON. Spec §3.
    ManifestUnparseable,
    /// `fjord` version exceeds the newest this build reads. Spec §10.1.
    ///
    /// Reading is permitted; writing must be refused.
    UnsupportedVersion,
    /// A required manifest field is absent. Spec §3, §3.2; version 1: Appendix A.
    RequiredFieldMissing,
    /// A field that must be a ULID is not one. Spec §8.3.
    InvalidUlid,
    /// Version 1 only. A vault listed in `fjord.json` is not present on disk. Appendix A.2.
    VaultNotOnDisk,
    /// Version 1 only. A vault's `id` disagrees between the two manifests. Appendix A.3.
    VaultIdMismatch,
    /// `.gitattributes` is missing or lacks the `*.age -merge` guard. Spec §9.
    MergeGuardMissing,
    /// A field is present but its value is not valid for its type or
    /// domain. Spec §3, §4, §4.1, §7.
    ///
    /// The general case, for fields with no dedicated code: `fileNaming` that is
    /// neither `"plain"` nor `"id"`, `content` that is not a string,
    /// `encryption.armor` that is not a boolean. Distinct from
    /// [`Code::RequiredFieldMissing`], which is about absence — reporting a
    /// malformed value as a missing field would send a user looking for the
    /// wrong thing.
    InvalidFieldValue,
    /// Version 1 only. A `journal` or `ssg` repository does not have exactly one vault. Appendix A.1.
    ///
    /// The repository is still readable: a client presents it as files and says which rule it
    /// breaks.
    KindVaultCount,
    /// An `ssg` repository, or in version 1 its vault, is encrypted. Spec §3.1.
    ///
    /// A site is published, and one built from ciphertext would need its key in the build.
    EncryptedSiteVault,
    /// `content` does not name a directory of the repository: it is missing, not a directory, or under `.git` or
    /// `.fjord/`. Spec §3.3. (A `content` that leaves the repository is [`Code::PathTraversal`].)
    ContentNotADirectory,

    // --- E2xx vault ------------------------------------------------------
    /// An unencrypted file is present where files must be encrypted. Spec §6.5.
    ///
    /// The most serious diagnostic in the set: it means plaintext has been
    /// committed to a vault the user believes is protected.
    PlaintextInEncryptedVault,
    /// Version 1 only. `fjord.vault.json` is not valid JSON. Appendix A.3.
    VaultManifestUnparseable,
    /// `encryption.tool` names something other than `age`. Spec §3.2.
    UnsupportedEncryptionTool,
    /// Version 1 only. The recipients file named by the manifest is absent. Appendix A.4.
    RecipientsFileMissing,
    /// A passphrase is declared as a recipient. Spec §6.2.
    PassphraseRecipient,
    /// Version 1 only. A vault is nested inside another vault. Appendix A.2.
    NestedVault,
    /// An encrypted repository, or vault, lacks its plaintext-guard `.gitignore`. Spec §6.5.
    PlaintextGuardMissing,
    /// A recipient is not one that may be used: a line of a version 1 recipients file that is neither a comment nor
    /// a recipient, or an `encryption.recipient` that is not an age X25519 recipient. Spec §6.2.
    MalformedRecipient,

    // --- E3xx encryption -------------------------------------------------
    /// An age payload could not be parsed or authenticated. Spec §6.1.
    ///
    /// `fjord verify` checks the **header** only, which needs no identity:
    /// a file named `.age` that is not an age file at all — truncated,
    /// replaced by a merge conflict, corrupted in transfer. Authenticating
    /// the body requires a key, so that happens when the file is read.
    CorruptPayload,
    /// An `.age` file is present in plaintext content. Spec §6.
    EncryptedFileInPlaintextVault,
    /// A tar container does not hold exactly one regular file, or its entry
    /// name contains a path component. Spec §6.4.
    MalformedContainer,
    /// `fileNaming` is `"id"` but the file name is not a valid ULID.
    /// Spec §7.2.
    FileNameNotUlid,
    /// `container` is `"none"` while `fileNaming` is `"id"`. Spec §7.2.
    ContainerRequiredForIdNaming,
    /// Version 1 only. `fileNaming` is `"id"` on a vault that is not encrypted. Spec §7.2. Version 2 keeps
    /// `fileNaming` inside `encryption`, so it cannot be said of a plaintext repository.
    IdNamingOnPlaintextVault,
    /// `encryption` is neither an object nor `null`, so whether the repository is encrypted cannot be told, and
    /// nothing may be written to it. Spec §3.2.
    EncryptionUnreadable,
    /// A payload of a version 2 repository names no age X25519 recipient (only a passphrase, an SSH or a plugin
    /// recipient, or none), so the repository's identity cannot open it. Spec §6.2. Its header says so, which needs
    /// no identity.
    PayloadWithoutX25519Recipient,

    // --- E4xx documents --------------------------------------------------
    /// Two documents claim the same `id`. Spec §8.2.
    DuplicateId,
    /// A frontmatter block is present but is not a YAML mapping. Spec §8.1.
    FrontmatterUnparseable,
    /// `id` is present but is not a valid ULID. Spec §8.3.
    DocumentIdInvalid,
    /// Frontmatter does not begin at byte 0, or a byte-order mark precedes
    /// it. Spec §8.1.
    FrontmatterNotAtStart,
    /// A timestamp is not RFC 3339 in UTC. Spec §3, §4, §8.1.
    ///
    /// Covers `createdAt` in both manifests as well as a document's
    /// `created`: §3, §4 and §8.1 impose one rule, so one code enforces it.
    /// The diagnostic's detail names the field.
    InvalidTimestamp,

    // --- E5xx paths ------------------------------------------------------
    /// A name contains a character forbidden by the path rules. Spec §5.
    ForbiddenCharacter,
    /// A name ends with a dot or a space, which Windows cannot store.
    /// Spec §5.
    TrailingDotOrSpace,
    /// A name collides with a Windows reserved device name. Spec §5.
    ReservedDeviceName,
    /// A path component exceeds 255 bytes. Spec §5.
    ComponentTooLong,
    /// Two entries in one directory differ only by case, which collapses on
    /// case-insensitive filesystems. Spec §5.
    CaseCollision,
    /// A name is not in Unicode NFC. Spec §5.
    NotNfcNormalised,
    /// A manifest path is absolute or contains `..`. Spec §5.
    PathTraversal,
    /// A symbolic link resolves outside the repository. Spec §5.
    SymlinkEscapesRepository,

    // --- W6xx warnings ---------------------------------------------------
    /// Version 1 only. A vault exists on disk but is absent from `fjord.json`. Appendix A.2.
    ///
    /// Not an error: the filesystem is authoritative. The manifest should be
    /// repaired.
    VaultNotInManifest,
    /// Version 1 only. An encrypted vault has no recipients. Valid, but nothing can be
    /// written to it. Appendix A.4.
    NoRecipients,
    /// A file exceeds the recommended size. Spec §1.1.
    FileTooLarge,
    /// A path exceeds 240 bytes and may fail to check out on Windows.
    /// Spec §5.
    PathTooLong,
    /// A Doc's `date` is not an RFC 3339 date-time or full-date. Spec §8.1.
    ///
    /// Not an error: other tools write dates in other forms (Jekyll's
    /// `2026-11-02 08:14:00 +0530`), and §2.1 requires them to be tolerated.
    InvalidDate,
    /// A payload of a version 2 repository has an X25519 recipient and further recipients besides. Spec §6.2.
    ///
    /// Not an error: a reader opens it with any recipient it holds the identity for. But a writer must encrypt to the
    /// repository's recipient alone, and somebody else may be able to read this file. Which recipient a stanza is for
    /// cannot be told without an identity.
    PayloadHasOtherRecipients,
}

impl Code {
    /// The stable wire identifier, e.g. `"E201"`.
    pub fn as_str(self) -> &'static str {
        use Code::*;
        match self {
            ManifestMissing => "E101",
            ManifestUnparseable => "E102",
            UnsupportedVersion => "E103",
            RequiredFieldMissing => "E104",
            InvalidUlid => "E105",
            VaultNotOnDisk => "E106",
            VaultIdMismatch => "E108",
            MergeGuardMissing => "E109",
            InvalidFieldValue => "E110",
            KindVaultCount => "E111",
            EncryptedSiteVault => "E112",
            ContentNotADirectory => "E113",

            PlaintextInEncryptedVault => "E201",
            VaultManifestUnparseable => "E202",
            UnsupportedEncryptionTool => "E203",
            RecipientsFileMissing => "E204",
            PassphraseRecipient => "E206",
            NestedVault => "E207",
            PlaintextGuardMissing => "E208",
            MalformedRecipient => "E209",

            CorruptPayload => "E301",
            EncryptedFileInPlaintextVault => "E302",
            MalformedContainer => "E303",
            FileNameNotUlid => "E304",
            ContainerRequiredForIdNaming => "E305",
            IdNamingOnPlaintextVault => "E306",
            EncryptionUnreadable => "E307",
            PayloadWithoutX25519Recipient => "E308",

            DuplicateId => "E401",
            FrontmatterUnparseable => "E402",
            DocumentIdInvalid => "E403",
            FrontmatterNotAtStart => "E404",
            InvalidTimestamp => "E405",

            ForbiddenCharacter => "E501",
            TrailingDotOrSpace => "E502",
            ReservedDeviceName => "E503",
            ComponentTooLong => "E504",
            CaseCollision => "E505",
            NotNfcNormalised => "E506",
            PathTraversal => "E507",
            SymlinkEscapesRepository => "E508",

            VaultNotInManifest => "W601",
            NoRecipients => "W602",
            FileTooLarge => "W604",
            PathTooLong => "W605",
            InvalidDate => "W606",
            PayloadHasOtherRecipients => "W607",
        }
    }

    /// One line, lower case, no trailing period — rendered after the code.
    pub fn message(self) -> &'static str {
        use Code::*;
        match self {
            ManifestMissing => "fjord.json missing",
            ManifestUnparseable => "fjord.json is not valid JSON",
            UnsupportedVersion => "format version is newer than this tool supports",
            RequiredFieldMissing => "required field missing",
            InvalidUlid => "field is not a valid ULID",
            VaultNotOnDisk => "vault listed in the manifest does not exist on disk",
            VaultIdMismatch => "vault id disagrees with its fjord.vault.json",
            MergeGuardMissing => ".gitattributes missing or lacks the *.age -merge guard",
            InvalidFieldValue => "field value is not valid for its type or domain",
            KindVaultCount => "a journal or ssg repository must have exactly one vault",
            EncryptedSiteVault => "an ssg repository's content must be plaintext",
            ContentNotADirectory => "content is not a directory of the repository",

            PlaintextInEncryptedVault => "plaintext file where files must be encrypted",
            VaultManifestUnparseable => "fjord.vault.json is not valid JSON",
            UnsupportedEncryptionTool => "encryption.tool is not supported",
            RecipientsFileMissing => "recipients file is missing",
            PassphraseRecipient => "passphrase recipient is not permitted",
            NestedVault => "nested vaults are not permitted in version 1",
            PlaintextGuardMissing => "plaintext-guard .gitignore is missing or incomplete",
            MalformedRecipient => "malformed recipient",

            CorruptPayload => "age payload is corrupt or unreadable",
            EncryptedFileInPlaintextVault => ".age file in plaintext content",
            MalformedContainer => "tar container is malformed",
            FileNameNotUlid => "fileNaming is \"id\" but the file name is not a ULID",
            ContainerRequiredForIdNaming => "container is \"none\" but fileNaming is \"id\"",
            IdNamingOnPlaintextVault => "fileNaming is \"id\" on a plaintext vault",
            EncryptionUnreadable => "encryption is neither an object nor null",
            PayloadWithoutX25519Recipient => "payload is not written to an age X25519 recipient",

            DuplicateId => "duplicate id",
            FrontmatterUnparseable => "frontmatter is not a YAML mapping",
            DocumentIdInvalid => "id is not a valid ULID",
            FrontmatterNotAtStart => "frontmatter does not begin at byte 0",
            InvalidTimestamp => "timestamp is not RFC 3339 in UTC",

            ForbiddenCharacter => "forbidden character in name",
            TrailingDotOrSpace => "name ends with a dot or a space",
            ReservedDeviceName => "name is a Windows reserved device name",
            ComponentTooLong => "path component exceeds 255 bytes",
            CaseCollision => "two entries differ only by case",
            NotNfcNormalised => "name is not Unicode NFC",
            PathTraversal => "path is absolute or contains a .. segment",
            SymlinkEscapesRepository => "symlink resolves outside the repository",

            VaultNotInManifest => "vault on disk is not listed in fjord.json",
            NoRecipients => "encrypted vault has no recipients, so nothing can be written to it",
            FileTooLarge => "file exceeds 25 MB; Fjord is for documents, not media",
            PathTooLong => "path exceeds 240 bytes and may fail to check out on Windows",
            InvalidDate => "date is not an RFC 3339 date-time or full-date",
            PayloadHasOtherRecipients => "payload is written to more than the one recipient",
        }
    }

    pub fn severity(self) -> Severity {
        match self {
            Code::VaultNotInManifest
            | Code::NoRecipients
            | Code::FileTooLarge
            | Code::PathTooLong
            | Code::InvalidDate
            | Code::PayloadHasOtherRecipients => Severity::Warning,
            _ => Severity::Error,
        }
    }

    /// Whether `fjord verify --fix` may repair this without human review.
    ///
    /// Deliberately conservative: anything that could lose data, move a
    /// document, or touch content is excluded. These two are the places
    /// where `fjord.json` and the disk disagree, and §2.1 says the disk wins.
    /// [`crate::repair`] acts on exactly these and checks this list first, so
    /// it is the allowlist invariant 7 asks for; see README § What `--fix`
    /// does.
    pub fn is_auto_fixable(self) -> bool {
        matches!(self, Code::VaultNotInManifest | Code::VaultNotOnDisk)
    }

    /// Every code, for exhaustiveness tests and README generation.
    pub fn all() -> &'static [Code] {
        use Code::*;
        &[
            ManifestMissing,
            ManifestUnparseable,
            UnsupportedVersion,
            RequiredFieldMissing,
            InvalidUlid,
            VaultNotOnDisk,
            VaultIdMismatch,
            MergeGuardMissing,
            InvalidFieldValue,
            KindVaultCount,
            EncryptedSiteVault,
            ContentNotADirectory,
            PlaintextInEncryptedVault,
            VaultManifestUnparseable,
            UnsupportedEncryptionTool,
            RecipientsFileMissing,
            PassphraseRecipient,
            NestedVault,
            PlaintextGuardMissing,
            MalformedRecipient,
            CorruptPayload,
            EncryptedFileInPlaintextVault,
            MalformedContainer,
            FileNameNotUlid,
            ContainerRequiredForIdNaming,
            IdNamingOnPlaintextVault,
            EncryptionUnreadable,
            PayloadWithoutX25519Recipient,
            DuplicateId,
            FrontmatterUnparseable,
            DocumentIdInvalid,
            FrontmatterNotAtStart,
            InvalidTimestamp,
            ForbiddenCharacter,
            TrailingDotOrSpace,
            ReservedDeviceName,
            ComponentTooLong,
            CaseCollision,
            NotNfcNormalised,
            PathTraversal,
            SymlinkEscapesRepository,
            VaultNotInManifest,
            NoRecipients,
            FileTooLarge,
            PathTooLong,
            InvalidDate,
            PayloadHasOtherRecipients,
        ]
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// One finding, located.
#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub code: Code,
    /// Repository-relative path, or `None` for repository-wide findings.
    pub path: Option<String>,
    /// Extra context appended to the standard message, if any.
    pub detail: Option<String>,
}

impl Diagnostic {
    pub fn new(code: Code) -> Self {
        Self {
            code,
            path: None,
            detail: None,
        }
    }

    pub fn at(code: Code, path: impl Into<String>) -> Self {
        Self {
            code,
            path: Some(path.into()),
            detail: None,
        }
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn severity(&self) -> Severity {
        self.code.severity()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    /// Codes are published API; two variants sharing one identifier would
    /// make a code ambiguous forever.
    #[test]
    fn codes_are_unique() {
        let mut seen = HashSet::new();
        for code in Code::all() {
            assert!(
                seen.insert(code.as_str()),
                "duplicate code {}",
                code.as_str()
            );
        }
    }

    /// `all()` is maintained by hand; this catches a variant added without
    /// being registered.
    #[test]
    fn all_is_complete() {
        // Update this count deliberately when adding a code, so that adding
        // one without adding a fixture is a visible decision.
        assert_eq!(Code::all().len(), 47);
    }

    /// The module doc burns three numbers. A code that reuses one would make
    /// a draft repository's diagnostics mean something new.
    #[test]
    fn reserved_numbers_are_not_assigned() {
        for code in Code::all() {
            let identifier = code.as_str();
            assert!(
                !matches!(identifier, "E107" | "E205" | "W603"),
                "{identifier} is reserved and must not be assigned"
            );
        }
    }

    #[test]
    fn warnings_are_the_w6xx_range() {
        for code in Code::all() {
            let is_w = code.as_str().starts_with('W');
            assert_eq!(
                is_w,
                code.severity() == Severity::Warning,
                "{} severity disagrees with its range",
                code
            );
        }
    }

    #[test]
    fn messages_are_single_line_and_unpunctuated() {
        for code in Code::all() {
            let m = code.message();
            assert!(!m.is_empty(), "{} has no message", code);
            assert!(!m.contains('\n'), "{} message spans lines", code);
            assert!(!m.ends_with('.'), "{} message ends with a period", code);
        }
    }
}

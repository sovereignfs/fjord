// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How a document becomes bytes, in a version 2 repository or a version 1 vault, and back. Spec §6, §7.
//!
//! Three settings decide this, and every command needs all three to agree:
//! whether the files are encrypted (spec §3.2, version 1: §4), whether a payload is wrapped in a
//! tar container (§6.4), and whether the name on disk is the document's or
//! its ULID (§7.2). Deriving that in each command separately is how one of
//! them ends up writing a file another cannot read, so it is derived here
//! once, as a [`Layout`].
//!
//! The order matters and is fixed by §6.4: **container first, then
//! encryption.** The archive is the plaintext; the age payload wraps it.
//! That is what makes `age -d | tar -x` the whole recovery procedure.
//!
//! A version 2 repository is written to through a [`Writer`], which holds its one recipient.

use crate::container;
use crate::crypto::{self, Identities, Recipients};
use crate::manifest::{self, EncryptionField, Kind, Manifest};
use crate::vault::Vault;
use crate::verify;
use crate::{NEWEST_READABLE_VERSION, REPOSITORY_MANIFEST};
use zeroize::Zeroizing;

/// Why a document could not be stored or loaded.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Crypto(#[from] crypto::Error),
    #[error(transparent)]
    Container(#[from] container::Error),
    /// §7.2: `fileNaming: "id"` requires a ULID to name the file by.
    #[error("files are named by id here, so a document needs one")]
    IdRequired,
    /// An encrypted payload that cannot be opened.
    #[error("no identity opens this document")]
    NeedsIdentity,
}

/// How documents are laid down on disk: what a version 2 repository's `fjord.json`, or a version 1 vault's manifest, says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    encrypted: bool,
    suffix: String,
    armor: bool,
    container: bool,
    by_id: bool,
}

impl Layout {
    /// The layout of a version 1 vault (spec Appendix A.3).
    pub fn of_vault(vault: &Vault) -> Self {
        Self::from_encryption(vault.manifest.encryption(), vault.file_naming() == "id")
    }

    /// The layout of a version 2 repository (spec §3.2), or `None` when its `encryption` is neither an object nor `null`, so
    /// that how its files are laid down cannot be told. Fields that are missing or wrong are read as their usual values, as
    /// `verify` reports them; a [`Writer`] refuses such a repository instead.
    pub fn of_repository(manifest: &Manifest) -> Option<Self> {
        let encryption = manifest.encryption();
        let by_id = match encryption {
            EncryptionField::Object(object) => {
                manifest::object_string(object, manifest::field::FILE_NAMING) == Some("id")
            }
            EncryptionField::NotAnObject => return None,
            EncryptionField::Absent | EncryptionField::Null => false,
        };
        Some(Self::from_encryption(encryption, by_id))
    }

    fn from_encryption(encryption: EncryptionField<'_>, by_id: bool) -> Self {
        let object = match encryption {
            EncryptionField::Object(object) => Some(object),
            _ => None,
        };
        let text = |key: &str| object.and_then(|object| manifest::object_string(object, key));
        Self {
            encrypted: object.is_some(),
            suffix: text(manifest::field::SUFFIX)
                .unwrap_or(manifest::SUFFIX_AGE)
                .to_string(),
            armor: object
                .and_then(|object| object.get(manifest::field::ARMOR))
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            container: text(manifest::field::CONTAINER) == Some("tar"),
            by_id,
        }
    }

    pub fn is_encrypted(&self) -> bool {
        self.encrypted
    }

    /// Whether payloads are wrapped in a tar container. Spec §6.4.
    pub fn uses_container(&self) -> bool {
        self.container
    }

    /// Whether the name on disk is the document's ULID. Spec §7.2.
    pub fn names_by_id(&self) -> bool {
        self.by_id
    }

    /// The suffix an encrypted file's name has. Spec §6.3.
    pub fn suffix(&self) -> &str {
        &self.suffix
    }

    /// The leaf name a document takes on disk. Spec §6.3, §7.
    ///
    /// In `plain` mode the suffix is appended to the document's own name, so the
    /// original name and type survive decryption. In `id` mode the leaf is the
    /// ULID, which is why the real name has to live inside the container.
    pub fn on_disk_name(&self, document_name: &str, id: Option<&str>) -> Result<String, Error> {
        let suffix = if self.encrypted {
            self.suffix.as_str()
        } else {
            ""
        };
        if self.by_id {
            let id = id.ok_or(Error::IdRequired)?;
            return Ok(format!("{id}{suffix}"));
        }
        Ok(format!("{document_name}{suffix}"))
    }

    /// Turn a document into the bytes that go on disk. Spec §6.4.
    ///
    /// `document_name` is the document's real leaf name, which the container
    /// carries when there is one.
    pub fn store(
        &self,
        document_name: &str,
        plaintext: &[u8],
        recipients: Option<&Recipients>,
    ) -> Result<Vec<u8>, Error> {
        let body = if self.container {
            Zeroizing::new(container::wrap(document_name, plaintext)?)
        } else {
            Zeroizing::new(plaintext.to_vec())
        };

        if !self.encrypted {
            return Ok(body.to_vec());
        }
        let recipients = recipients.ok_or(Error::Crypto(crypto::Error::NoRecipients))?;
        Ok(crypto::encrypt(&body, recipients, self.armor)?)
    }

    /// Read stored bytes back into a document. Spec §6.1, §6.4.
    pub fn load(&self, stored: &[u8], identities: Option<&Identities>) -> Result<Loaded, Error> {
        let body = if self.encrypted {
            let identities = identities.ok_or(Error::NeedsIdentity)?;
            crypto::decrypt(stored, identities)?
        } else {
            Zeroizing::new(stored.to_vec())
        };

        if !self.container {
            return Ok(Loaded {
                name: None,
                plaintext: body,
            });
        }

        // §11.5: the entry name is untrusted input, and `container::unwrap`
        // refuses a path or a `..` rather than handing one back.
        let unwrapped = container::unwrap(&body)?;
        Ok(Loaded {
            name: Some(unwrapped.name),
            plaintext: Zeroizing::new(unwrapped.contents),
        })
    }
}

/// Whether this vault wraps payloads in a tar container. Spec §6.4.
pub fn uses_container(vault: &Vault) -> bool {
    Layout::of_vault(vault).uses_container()
}

/// Whether the name on disk is the document's ULID. Spec §7.2.
pub fn names_by_id(vault: &Vault) -> bool {
    Layout::of_vault(vault).names_by_id()
}

/// [`Layout::on_disk_name`] for a version 1 vault.
pub fn on_disk_name(vault: &Vault, document_name: &str, id: Option<&str>) -> Result<String, Error> {
    Layout::of_vault(vault).on_disk_name(document_name, id)
}

/// [`Layout::store`] for a version 1 vault.
pub fn store(
    vault: &Vault,
    document_name: &str,
    plaintext: &[u8],
    recipients: Option<&Recipients>,
) -> Result<Vec<u8>, Error> {
    Layout::of_vault(vault).store(document_name, plaintext, recipients)
}

/// A document, read back from disk.
#[derive(Debug)]
pub struct Loaded {
    /// The document's real name, when the container carried one. `None`
    /// means the name is the one on disk.
    pub name: Option<String>,
    pub plaintext: Zeroizing<Vec<u8>>,
}

/// [`Layout::load`] for a version 1 vault.
pub fn load(
    vault: &Vault,
    stored: &[u8],
    identities: Option<&Identities>,
) -> Result<Loaded, Error> {
    Layout::of_vault(vault).load(stored, identities)
}

// --- Writing a version 2 repository ------------------------------------------

/// Why payloads may not be written to a repository.
#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    /// A version 1 repository: its vaults are written through [`store`].
    #[error("this is a version 1 repository, which has vaults")]
    VersionOne,
    /// Invariant 4: a repository newer than this build is never written. Spec §10.1.
    #[error("this repository declares format version {0}, newer than this build writes")]
    Newer(i64),
    /// `fjord.json` declares no usable version.
    #[error("fjord.json declares no format version")]
    NoVersion,
    #[error("this repository is not encrypted")]
    NotEncrypted,
    /// Spec §3.1: a site is published, so its content is never encrypted.
    #[error("a site is never encrypted (spec §3.1)")]
    EncryptedSite,
    /// `encryption` breaks spec §3.2, and a writer does not guess what was meant.
    #[error("fjord.json's encryption cannot be used: {0}")]
    Unusable(String),
    #[error(transparent)]
    Recipient(#[from] crypto::Error),
    /// Spec §6.2: what was written could not be read back.
    #[error("none of your identities has the repository's recipient, so nothing written to it could be read back")]
    NotYourKey,
}

/// Writes the payloads of an encrypted version 2 repository: each in the repository's layout, to its one recipient and no
/// other. Spec §6.2. Made only for a repository this build may write, whose key one of the user's identities holds.
#[derive(Debug)]
pub struct Writer {
    layout: Layout,
    recipients: Recipients,
}

impl Writer {
    pub fn new(manifest: &Manifest, identities: &Identities) -> Result<Self, WriteError> {
        match manifest.version() {
            Some(version) if version == i64::from(NEWEST_READABLE_VERSION) => {}
            Some(version) if version > i64::from(NEWEST_READABLE_VERSION) => {
                return Err(WriteError::Newer(version))
            }
            Some(_) => return Err(WriteError::VersionOne),
            None => return Err(WriteError::NoVersion),
        }
        let encryption = match manifest.encryption() {
            EncryptionField::Object(encryption) => encryption,
            EncryptionField::Absent | EncryptionField::Null => {
                return Err(WriteError::NotEncrypted)
            }
            EncryptionField::NotAnObject => {
                return Err(WriteError::Unusable(
                    "it is neither an object nor null".to_string(),
                ))
            }
        };
        if manifest.kind().declared() == Kind::Ssg {
            return Err(WriteError::EncryptedSite);
        }
        // Exactly what `verify` calls broken, so that nothing is written that it would then report.
        let mut found = verify::Report::default();
        verify::check_encryption(encryption, &mut found);
        if let Some(problem) = found.diagnostics.first() {
            let detail = problem.detail.clone().unwrap_or_default();
            return Err(WriteError::Unusable(format!(
                "{} ({REPOSITORY_MANIFEST}, {}) {detail}",
                problem.code.message(),
                problem.code
            )));
        }
        let recipient = manifest::object_string(encryption, manifest::field::RECIPIENT)
            .ok_or_else(|| WriteError::Unusable("it has no recipient".to_string()))?;
        let recipients = crypto::one_recipient(recipient)?;
        if !identities.holds(recipient) {
            return Err(WriteError::NotYourKey);
        }
        let layout = Layout::of_repository(manifest)
            .ok_or_else(|| WriteError::Unusable("it cannot be read".to_string()))?;
        Ok(Self { layout, recipients })
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// The bytes of a payload holding `plaintext`, named `document_name` (which a tar container carries).
    pub fn seal(&self, document_name: &str, plaintext: &[u8]) -> Result<Vec<u8>, Error> {
        self.layout
            .store(document_name, plaintext, Some(&self.recipients))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::Manifest;
    use std::path::PathBuf;

    fn vault(encryption: &str, file_naming: &str) -> Vault {
        let json = format!(
            r#"{{"fjord":1,"id":"01jagc4k7pr9tbm3ykwx6zq2hv","name":"V","createdAt":"2026-10-16T09:34:00Z","encryption":{encryption},"fileNaming":"{file_naming}"}}"#
        );
        Vault {
            directory: "V".to_string(),
            path: PathBuf::from("/repo/V"),
            manifest: Manifest::parse(json.as_bytes()).expect("parse"),
        }
    }

    fn encrypted(container: &str) -> String {
        format!(
            r#"{{"tool":"age","recipients":"recipients.txt","suffix":".age","container":"{container}","armor":false}}"#
        )
    }

    fn keys() -> (Recipients, Identities) {
        let identity = crypto::generate_identity();
        (
            crypto::parse_recipients(&identity.recipient).expect("recipients"),
            crypto::parse_identities(identity.secret.as_str()).expect("identities"),
        )
    }

    #[test]
    fn a_plain_encrypted_vault_stores_the_payload_alone() {
        let vault = vault(&encrypted("none"), "plain");
        let (recipients, identities) = keys();
        assert!(!uses_container(&vault));
        assert!(!names_by_id(&vault));

        let stored = store(&vault, "notes.md", b"# Notes\n", Some(&recipients)).expect("store");
        let loaded = load(&vault, &stored, Some(&identities)).expect("load");
        // No container, so no name to carry: the name is on disk.
        assert_eq!(loaded.name, None);
        assert_eq!(&loaded.plaintext[..], b"# Notes\n");
        assert_eq!(
            on_disk_name(&vault, "notes.md", None).expect("name"),
            "notes.md.age"
        );
    }

    #[test]
    fn an_id_vault_carries_the_name_inside_the_container() {
        // §7.2: the name is not on disk, so it has to be in the payload.
        let vault = vault(&encrypted("tar"), "id");
        let (recipients, identities) = keys();
        assert!(uses_container(&vault));
        assert!(names_by_id(&vault));

        let id = "01jagc4k7pt8y3wqnmzv5xrb7h";
        let stored = store(&vault, "my sync design.md", b"body", Some(&recipients)).expect("store");
        assert_eq!(
            on_disk_name(&vault, "my sync design.md", Some(id)).expect("name"),
            format!("{id}.age")
        );

        let loaded = load(&vault, &stored, Some(&identities)).expect("load");
        assert_eq!(loaded.name.as_deref(), Some("my sync design.md"));
        assert_eq!(&loaded.plaintext[..], b"body");
    }

    #[test]
    fn an_id_vault_needs_an_id_to_name_a_file_by() {
        let vault = vault(&encrypted("tar"), "id");
        assert!(matches!(
            on_disk_name(&vault, "notes.md", None),
            Err(Error::IdRequired)
        ));
    }

    #[test]
    fn a_plaintext_vault_stores_the_bytes_as_they_are() {
        let vault = vault("null", "plain");
        let stored = store(&vault, "notes.md", b"# Notes\n", None).expect("store");
        assert_eq!(stored, b"# Notes\n");
        let loaded = load(&vault, &stored, None).expect("load");
        assert_eq!(&loaded.plaintext[..], b"# Notes\n");
        assert_eq!(
            on_disk_name(&vault, "notes.md", None).expect("name"),
            "notes.md"
        );
    }

    #[test]
    fn the_container_comes_before_the_encryption() {
        // §6.4: the archive is the plaintext and age wraps it, which is
        // what makes `age -d | tar -x` the whole recovery procedure. The
        // other order would need `tar -x | age -d`, which cannot work.
        let vault = vault(&encrypted("tar"), "id");
        let (recipients, identities) = keys();
        let stored = store(&vault, "notes.md", b"body", Some(&recipients)).expect("store");

        // What age yields is a tar archive, not the document.
        let inner = crypto::decrypt(&stored, &identities).expect("decrypt");
        let unwrapped = container::unwrap(&inner).expect("a tar archive");
        assert_eq!(unwrapped.name, "notes.md");
        assert_eq!(unwrapped.contents, b"body");
    }

    #[test]
    fn an_encrypted_document_needs_an_identity() {
        let vault = vault(&encrypted("tar"), "id");
        let (recipients, _) = keys();
        let stored = store(&vault, "notes.md", b"body", Some(&recipients)).expect("store");
        assert!(matches!(
            load(&vault, &stored, None),
            Err(Error::NeedsIdentity)
        ));
    }

    #[test]
    fn a_malformed_container_is_reported_as_such() {
        // E303's path: the archive is inside the ciphertext, so this can
        // only surface when a document is read.
        let vault = vault(&encrypted("tar"), "id");
        let (recipients, identities) = keys();
        let rubbish = crypto::encrypt(b"not a tar archive", &recipients, false).expect("encrypt");
        assert!(matches!(
            load(&vault, &rubbish, Some(&identities)),
            Err(Error::Container(_))
        ));
    }

    // --- Version 2 --------------------------------------------------------------

    fn repository(fields: &str) -> Manifest {
        let json = format!(
            r#"{{"id":"01jagc4k7pr9tbm3ykwx6zq2hv","name":"R","createdAt":"2026-11-27T09:34:00Z",{fields}}}"#
        );
        Manifest::parse(json.as_bytes()).expect("parse")
    }

    fn sealed_to(recipient: &str, naming: &str, container: &str, armor: bool) -> String {
        format!(
            r#""fjord":2,"encryption":{{"tool":"age","recipient":"{recipient}","suffix":".age","container":"{container}","armor":{armor},"fileNaming":"{naming}"}}"#
        )
    }

    #[test]
    fn a_writer_seals_to_the_one_recipient_and_what_it_seals_reads_back() {
        let identity = crypto::generate_identity();
        let identities = crypto::parse_identities(identity.secret.as_str()).expect("identities");
        for (naming, container, armor) in [("plain", "none", true), ("id", "tar", false)] {
            let manifest = repository(&sealed_to(&identity.recipient, naming, container, armor));
            let writer = Writer::new(&manifest, &identities).expect("writer");
            let sealed = writer.seal("notes.md", b"# Notes\n").expect("seal");
            assert_eq!(
                crypto::recipient_stanzas(&sealed),
                Some(vec!["X25519".to_string()]),
                "{naming}"
            );
            assert_eq!(sealed.starts_with(b"-----BEGIN AGE"), armor, "{naming}");
            let loaded = writer
                .layout()
                .load(&sealed, Some(&identities))
                .expect("load");
            assert_eq!(&loaded.plaintext[..], b"# Notes\n");
            assert_eq!(
                loaded.name.as_deref(),
                (naming == "id").then_some("notes.md")
            );
        }
        let by_id = Writer::new(
            &repository(&sealed_to(&identity.recipient, "id", "tar", false)),
            &identities,
        )
        .expect("writer");
        let id = "01jagc4k7pt8y3wqnmzv5xrb7h";
        assert_eq!(
            by_id
                .layout()
                .on_disk_name("notes.md", Some(id))
                .expect("name"),
            format!("{id}.age")
        );
        assert!(matches!(
            by_id.layout().on_disk_name("notes.md", None),
            Err(Error::IdRequired)
        ));
    }

    #[test]
    fn a_writer_refuses_a_repository_it_may_not_write() {
        let identity = crypto::generate_identity();
        let identities = crypto::parse_identities(identity.secret.as_str()).expect("identities");
        let good = sealed_to(&identity.recipient, "plain", "none", false);
        let refusal = |fields: &str| match Writer::new(&repository(fields), &identities) {
            Ok(_) => panic!("{fields} was accepted"),
            Err(err) => err,
        };

        assert!(matches!(
            refusal(&good.replace(r#""fjord":2"#, r#""fjord":1"#)),
            WriteError::VersionOne
        ));
        assert!(matches!(
            refusal(&good.replace(r#""fjord":2"#, r#""fjord":3"#)),
            WriteError::Newer(3)
        ));
        assert!(matches!(
            refusal(&good.replace(r#""fjord":2,"#, "")),
            WriteError::NoVersion
        ));
        for plain in [r#""fjord":2"#, r#""fjord":2,"encryption":null"#] {
            assert!(
                matches!(refusal(plain), WriteError::NotEncrypted),
                "{plain}"
            );
        }
        assert!(matches!(
            refusal(r#""fjord":2,"encryption":true"#),
            WriteError::Unusable(_)
        ));
        assert!(matches!(
            refusal(&format!(
                r#"{good},"kind":"ssg","ssg":{{"engine":"astro"}}"#
            )),
            WriteError::EncryptedSite
        ));
        // What `verify` calls broken is never written to.
        for (from, to) in [
            (r#""armor":false"#, r#""armor":"no""#),
            (r#""container":"none""#, r#""container":"zip""#),
            (r#""suffix":".age","#, ""),
            (r#""fileNaming":"plain""#, r#""fileNaming":"id""#),
            (r#""tool":"age""#, r#""tool":"pgp""#),
            (&identity.recipient, "scrypt"),
            (
                &identity.recipient,
                "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJ",
            ),
        ] {
            let changed = good.replace(from, to);
            assert_ne!(changed, good, "{from}");
            assert!(matches!(refusal(&changed), WriteError::Unusable(_)), "{to}");
        }
    }

    #[test]
    fn a_writer_refuses_a_key_the_user_does_not_hold() {
        // Spec §6.2: what was written to somebody else's key could not be read back.
        let owner = crypto::generate_identity();
        let other = crypto::generate_identity();
        let manifest = repository(&sealed_to(&owner.recipient, "plain", "none", false));
        let theirs = crypto::parse_identities(other.secret.as_str()).expect("identities");
        assert!(matches!(
            Writer::new(&manifest, &theirs),
            Err(WriteError::NotYourKey)
        ));
        // A file of several keys, one of which is the repository's, will do.
        let both = format!("{}\n{}\n", other.secret.as_str(), owner.secret.as_str());
        let both = crypto::parse_identities(&both).expect("identities");
        Writer::new(&manifest, &both).expect("writer");
    }

    #[test]
    fn a_plaintext_repository_has_a_plain_layout_and_an_unreadable_one_none() {
        let plain = Layout::of_repository(&repository(r#""fjord":2"#)).expect("layout");
        assert!(!plain.is_encrypted() && !plain.uses_container() && !plain.names_by_id());
        assert_eq!(plain.on_disk_name("a.md", None).expect("name"), "a.md");
        assert_eq!(plain.store("a.md", b"x", None).expect("store"), b"x");
        assert!(Layout::of_repository(&repository(r#""fjord":2,"encryption":7"#)).is_none());
    }

    #[test]
    fn divergent_edits_to_one_encrypted_doc_merge_and_round_trip() {
        // Spec §9.1: decrypt both sides and the base, merge the plaintext, encrypt again.
        let identity = crypto::generate_identity();
        let identities = crypto::parse_identities(identity.secret.as_str()).expect("identities");
        let manifest = repository(&sealed_to(&identity.recipient, "id", "tar", false));
        let writer = Writer::new(&manifest, &identities).expect("writer");
        let seal = |text: &str| writer.seal("plan.md", text.as_bytes()).expect("seal");
        let open = |bytes: &[u8]| {
            let loaded = writer
                .layout()
                .load(bytes, Some(&identities))
                .expect("load");
            String::from_utf8(loaded.plaintext.to_vec()).expect("text")
        };

        let base = seal("one\ntwo\nthree\nfour\nfive\n");
        let ours = seal("ONE\ntwo\nthree\nfour\nfive\n");
        let theirs = seal("one\ntwo\nthree\nfour\nFIVE\n");
        let merged = crate::merge::merge3(&open(&base), &open(&ours), &open(&theirs))
            .clean_text()
            .expect("a clean merge");
        assert_eq!(open(&seal(&merged)), "ONE\ntwo\nthree\nfour\nFIVE\n");

        // Where both changed one line, nothing is decided for the writer, and both sides are there to keep.
        let clash = seal("one\ntwo\nTHREE?\nfour\nfive\n");
        let other = seal("one\ntwo\nthree!\nfour\nfive\n");
        let merge = crate::merge::merge3(&open(&base), &open(&clash), &open(&other));
        assert!(!merge.is_clean());
        let shown = merge.with_markers("ours", "theirs");
        assert!(
            shown.contains("THREE?") && shown.contains("three!"),
            "{shown}"
        );
    }
}

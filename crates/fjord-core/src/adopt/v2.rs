// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Making a **version 2** repository of a directory that already has files, of any kind, writing over nothing. Spec §2, §3, §6.6.
//! Pure, like [`super::plan_adopt`], which does the same for version 1's vaults and which the writers still use until they move
//! (ROADMAP P24, P26).
//!
//! # What it never does
//!
//! - It never changes, renames or moves a file that is there: every file of the plan is new, but for `.gitattributes` and
//!   `.gitignore`, which only ever gain lines at their end.
//! - It never writes a starter document or a `README.md`.
//! - It never lets plaintext into an encrypted repository silently. Encrypting a directory with files makes **every** one of them
//!   a payload, at every depth and wherever the content is (spec §6.5): [`AdoptPlan::to_encrypt`] lists them, and the client must
//!   begin a checkout (§6.6) before it writes anything. Git's history keeps every version already committed.

use super::appended;
use crate::listing::{self, FileKind, RepositorySettings};
use crate::manifest::{Kind, Manifest};
use crate::path::{check_component, to_nfc};
use crate::scaffold::v2::{self, Encryption, ManifestFields};
use crate::scaffold::{
    fold, has_merge_guard, root_names, FileChange, SetupFile, SiteEngine, SETUP_GITATTRIBUTES,
};
use crate::{REPOSITORY_MANIFEST, VAULT_MANIFEST};

/// What the repository is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdoptKind {
    /// No `kind` is written (spec §3.1).
    Drive,
    Journal,
    /// A static site, never encrypted; its content is where its engine reads it ([`super::detect_site`]).
    Site(SiteEngine),
}

/// What to adopt.
#[derive(Debug, Clone)]
pub struct Adoption {
    /// `fjord.json`'s `name`.
    pub repository_name: String,
    /// Tool and version, recorded in `generator`.
    pub generator: String,
    pub kind: AdoptKind,
    /// The content directory, relative to the root with forward slashes (`src/content`), or `None` for the whole repository.
    /// Spec §3.3.
    pub content: Option<String>,
    pub encryption: Encryption,
}

/// Everything [`plan_adopt`] adds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdoptPlan {
    pub files: Vec<SetupFile>,
    pub repository_id: String,
    pub created_at: String,
    /// For an encrypted repository, every file that is in the clear and has to be a payload: what the checkout that follows
    /// has to encrypt (spec §6.6). Sorted; empty for plaintext.
    pub to_encrypt: Vec<String>,
    /// The repository is to be encrypted and already has a root `README.md`, which stays readable by anyone who reads the
    /// repository (spec §6.5): the client says so.
    pub readme_stays_readable: bool,
}

impl AdoptPlan {
    /// Whether files are in the clear that have to be encrypted, which only a checkout may leave for later (spec §6.6). A client
    /// that offers none adopts only where this is `false`.
    pub fn needs_checkout(&self) -> bool {
        !self.to_encrypt.is_empty()
    }
}

/// Why a directory cannot be adopted as asked.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AdoptError {
    /// There is a `fjord.json`: this is a Fjord repository already (a broken one is not ours to overwrite).
    #[error("this directory already has a fjord.json")]
    AlreadyFjord,
    /// Vault manifests with no `fjord.json`: version 1's, which adopting would neither read nor move.
    #[error("this directory holds version 1 vaults ({}), which adopting would leave behind", .0.join(", "))]
    HasVaults(Vec<String>),
    #[error("a site is never encrypted: it is published (spec §3.1)")]
    EncryptedSite,
    #[error("the recipient is not an age X25519 public key (age1…)")]
    NotARecipient,
    #[error("\"{path}\" cannot be the content: {reason}")]
    InvalidContent { path: String, reason: String },
    /// Git keeps no empty directory, so the repository would break after a clone (`E113`).
    #[error("\"{0}\" has no file in it, and Git keeps no empty directory")]
    EmptyContent(String),
    /// Files that would be taken for encrypted payloads: of unknown keys in an encrypted repository, misplaced in plaintext
    /// content.
    #[error("these end in .age and would be taken for encrypted files: {}", .0.join(", "))]
    HasPayloads(Vec<String>),
    #[error(".gitattributes is there but its text was not supplied")]
    GitattributesNotRead,
    #[error(".gitignore is there but its text was not supplied")]
    GitignoreNotRead,
}

impl AdoptError {
    /// A stable name for the kind of failure, for a caller that reports it.
    pub fn code(&self) -> &'static str {
        match self {
            AdoptError::AlreadyFjord => "already_fjord",
            AdoptError::HasVaults(_) => "has_vaults",
            AdoptError::EncryptedSite => "encrypted_site",
            AdoptError::NotARecipient => "not_a_recipient",
            AdoptError::InvalidContent { .. } => "invalid_content",
            AdoptError::EmptyContent(_) => "empty_content",
            AdoptError::HasPayloads(_) => "has_payloads",
            AdoptError::GitattributesNotRead => "gitattributes_not_read",
            AdoptError::GitignoreNotRead => "gitignore_not_read",
        }
    }
}

/// Decide what to add to a directory to make it a version 2 repository. Pure.
///
/// `existing` is the path of every file in the directory, relative with forward slashes (directories need not be listed; what is
/// under `.git/` or the root `.fjord/` is left out here too). `gitattributes` and `gitignore` are the text of those two files if
/// they are there. The identifier and the time are the caller's.
///
/// The plan is `fjord.json`; spec §9's merge guard in `.gitattributes`; and, for an encrypted repository, the §6.5 guard at the
/// end of the root `.gitignore`. Every file it makes is `Create`d, but for those two, which may be `Append`ed to.
pub fn plan_adopt<S: AsRef<str>>(
    adoption: &Adoption,
    repository_id: &str,
    created_at: &str,
    existing: &[S],
    gitattributes: Option<&str>,
    gitignore: Option<&str>,
) -> Result<AdoptPlan, AdoptError> {
    let present: Vec<&str> = existing
        .iter()
        .map(AsRef::as_ref)
        .filter(|path| !listing::ignored(path))
        .collect();
    let roots = root_names(&present);
    if roots.iter().any(|name| fold(name) == REPOSITORY_MANIFEST) {
        return Err(AdoptError::AlreadyFjord);
    }
    let vaults: Vec<String> = present
        .iter()
        .filter(|path| path.rsplit('/').next() == Some(VAULT_MANIFEST))
        .map(|path| (*path).to_string())
        .collect();
    if !vaults.is_empty() {
        return Err(AdoptError::HasVaults(vaults));
    }

    let encrypted = match &adoption.encryption {
        Encryption::Plaintext => None,
        Encryption::To(_) if matches!(adoption.kind, AdoptKind::Site(_)) => {
            return Err(AdoptError::EncryptedSite)
        }
        Encryption::To(recipient) if !v2::is_recipient(recipient) => {
            return Err(AdoptError::NotARecipient)
        }
        Encryption::To(recipient) => Some(v2::encryption_object(
            recipient,
            adoption.kind == AdoptKind::Journal,
        )),
    };
    let content = match &adoption.content {
        Some(path) => Some(check_content(path, &present)?),
        None => None,
    };
    let (kind, site) = match adoption.kind {
        AdoptKind::Drive => (None, None),
        AdoptKind::Journal => (Some(Kind::JOURNAL), None),
        AdoptKind::Site(engine) => (Some(Kind::SSG), Some(engine)),
    };

    let text = v2::manifest(ManifestFields {
        id: repository_id,
        name: &adoption.repository_name,
        created_at,
        generator: &adoption.generator,
        kind,
        site,
        encryption: encrypted.clone(),
        content: content.as_deref(),
    });

    // What the repository's files would be under that manifest, as `verify` will say: nothing of it may already look like a
    // payload, and in an encrypted repository whatever is in the clear has to be encrypted.
    let settings =
        RepositorySettings::from_manifest(&Manifest::parse(text.as_bytes()).map_err(|_| {
            AdoptError::InvalidContent {
                path: String::new(),
                reason: "the manifest could not be made".to_string(),
            }
        })?);
    let mut payloads = Vec::new();
    let mut to_encrypt = Vec::new();
    for path in &present {
        match listing::classify_repository_file(path, &settings) {
            Some(FileKind::Payload | FileKind::MisplacedPayload) => {
                payloads.push((*path).to_string())
            }
            Some(FileKind::Stray) => to_encrypt.push((*path).to_string()),
            Some(FileKind::Doc | FileKind::Other) | None => {}
        }
    }
    if !payloads.is_empty() {
        payloads.sort();
        return Err(AdoptError::HasPayloads(payloads));
    }
    to_encrypt.sort();

    let mut files = vec![SetupFile {
        path: REPOSITORY_MANIFEST.to_string(),
        contents: text,
        change: FileChange::Create,
    }];
    // Spec §9, in every repository: it may be encrypted later.
    match (roots.contains(&".gitattributes"), gitattributes) {
        (false, _) => files.push(SetupFile {
            path: ".gitattributes".to_string(),
            contents: SETUP_GITATTRIBUTES.to_string(),
            change: FileChange::Create,
        }),
        (true, None) => return Err(AdoptError::GitattributesNotRead),
        (true, Some(text)) if has_merge_guard(text) => {}
        (true, Some(text)) => files.push(SetupFile {
            path: ".gitattributes".to_string(),
            contents: appended(text, SETUP_GITATTRIBUTES),
            change: FileChange::Append,
        }),
    }
    if encrypted.is_some() {
        let own = match (roots.contains(&".gitignore"), gitignore) {
            (false, _) => None,
            (true, None) => return Err(AdoptError::GitignoreNotRead),
            (true, Some(text)) => Some(text),
        };
        files.extend(v2::guard_added(own));
    }

    Ok(AdoptPlan {
        files,
        repository_id: repository_id.to_string(),
        created_at: created_at.to_string(),
        readme_stays_readable: encrypted.is_some() && present.contains(&listing::ROOT_README),
        to_encrypt,
    })
}

/// A content directory that spec §3.3 allows, with names §5 allows, holding at least one file.
fn check_content(path: &str, present: &[&str]) -> Result<String, AdoptError> {
    let invalid = |reason: String| AdoptError::InvalidContent {
        path: path.to_string(),
        reason,
    };
    let path = to_nfc(path.trim_end_matches('/'));
    if !listing::usable_content(&path) {
        return Err(invalid(
            "it must be a relative directory of the repository, with `/` between names, outside `.git` and `.fjord`"
                .to_string(),
        ));
    }
    if let Some((part, code)) = path
        .split('/')
        .find_map(|part| check_component(part).first().map(|code| (part, *code)))
    {
        return Err(invalid(format!("{part:?}: {code}")));
    }
    let inside = format!("{path}/");
    if !present.iter().any(|file| file.starts_with(&inside)) {
        return Err(AdoptError::EmptyContent(path));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "01jagc4k7pqw2xn8rvty5zb3md";
    const WHEN: &str = "2026-11-27T09:34:00Z";
    const RECIPIENT: &str = "age1ql3z7hjy54pw3hyww5ayyfg7zqgvc7w3j2elw8zmrj2kg5sfn9aqmcac8p";

    fn adoption(kind: AdoptKind, content: Option<&str>, encryption: Encryption) -> Adoption {
        Adoption {
            repository_name: "Mine".to_string(),
            generator: "test".to_string(),
            kind,
            content: content.map(String::from),
            encryption,
        }
    }

    fn sealed() -> Encryption {
        Encryption::To(RECIPIENT.to_string())
    }

    fn plan(
        adoption: &Adoption,
        existing: &[&str],
        gitattributes: Option<&str>,
        gitignore: Option<&str>,
    ) -> Result<AdoptPlan, AdoptError> {
        plan_adopt(adoption, ID, WHEN, existing, gitattributes, gitignore)
    }

    fn names(plan: &AdoptPlan) -> Vec<(&str, FileChange)> {
        plan.files
            .iter()
            .map(|f| (f.path.as_str(), f.change))
            .collect()
    }

    #[test]
    fn a_plaintext_directory_gains_a_manifest_and_a_merge_guard_and_nothing_else() {
        let existing = ["README.md", "notes/a.md", ".gitattributes", ".gitignore"];
        let made = plan(
            &adoption(AdoptKind::Drive, None, Encryption::Plaintext),
            &existing,
            Some("* text\n"),
            Some("target/\n"),
        )
        .expect("a plan");
        assert_eq!(
            names(&made),
            [
                ("fjord.json", FileChange::Create),
                (".gitattributes", FileChange::Append)
            ]
        );
        assert!(made.files[1].contents.starts_with("* text\n"));
        assert!(!made.needs_checkout() && !made.readme_stays_readable);
        let manifest = Manifest::parse(made.files[0].contents.as_bytes()).expect("json");
        assert_eq!(manifest.version(), Some(2));
        assert!(!manifest.has("kind") && !manifest.has("encryption") && !manifest.has("content"));
    }

    #[test]
    fn encrypting_adopts_every_file_at_every_depth_but_the_four_kept_in_the_clear() {
        let existing = [
            "README.md",
            ".gitignore",
            ".github/workflows/ci.yml",
            "notes/a.md",
            "notes/README.md",
            "package.json",
            ".git/HEAD",
            ".fjord/cache/x",
        ];
        let made = plan(
            &adoption(AdoptKind::Journal, Some("notes"), sealed()),
            &existing,
            None,
            Some("node_modules/\n"),
        )
        .expect("a plan");
        // Content relaxes nothing (spec §6.5): everything but the four is to be encrypted.
        assert_eq!(
            made.to_encrypt,
            [
                ".github/workflows/ci.yml",
                "notes/README.md",
                "notes/a.md",
                "package.json"
            ]
        );
        assert!(made.needs_checkout() && made.readme_stays_readable);
        assert_eq!(
            names(&made),
            [
                ("fjord.json", FileChange::Create),
                (".gitattributes", FileChange::Create),
                (".gitignore", FileChange::Append)
            ]
        );
        assert!(made.files[2].contents.starts_with("node_modules/\n"));
        assert!(made.files[2].contents.ends_with(v2::GUARD));
        let manifest = Manifest::parse(made.files[0].contents.as_bytes()).expect("json");
        assert_eq!(manifest.string("content"), Some("notes"));
        assert_eq!(
            manifest.raw()["encryption"]["fileNaming"],
            serde_json::json!("id")
        );
    }

    #[test]
    fn an_encrypted_empty_directory_needs_no_checkout() {
        let made =
            plan(&adoption(AdoptKind::Drive, None, sealed()), &[], None, None).expect("a plan");
        assert!(!made.needs_checkout());
        assert_eq!(made.files.last().unwrap().contents, v2::GUARD);
    }

    #[test]
    fn a_site_is_adopted_where_its_engine_reads_and_never_encrypted() {
        let existing = [
            "astro.config.mjs",
            "src/content/post.md",
            "src/layouts/a.astro",
        ];
        let site = super::super::detect_site(&existing).expect("a site");
        let made = plan(
            &adoption(
                AdoptKind::Site(site.engine),
                Some(site.content),
                Encryption::Plaintext,
            ),
            &existing,
            None,
            None,
        )
        .expect("a plan");
        let manifest = Manifest::parse(made.files[0].contents.as_bytes()).expect("json");
        assert_eq!(manifest.string("content"), Some("src/content"));
        assert_eq!(manifest.raw()["ssg"]["engine"], serde_json::json!("astro"));
        assert_eq!(
            plan(
                &adoption(AdoptKind::Site(site.engine), Some(site.content), sealed()),
                &existing,
                None,
                None
            ),
            Err(AdoptError::EncryptedSite)
        );
    }

    #[test]
    fn adopting_is_refused_where_it_would_go_wrong() {
        let plain = adoption(AdoptKind::Drive, None, Encryption::Plaintext);
        for existing in [&["fjord.json"][..], &["Fjord.json", "a.md"]] {
            assert_eq!(
                plan(&plain, existing, None, None),
                Err(AdoptError::AlreadyFjord),
                "{existing:?}"
            );
        }
        assert_eq!(
            plan(&plain, &["Notes/fjord.vault.json"], None, None),
            Err(AdoptError::HasVaults(vec![
                "Notes/fjord.vault.json".to_string()
            ]))
        );
        assert_eq!(
            plan(&plain, &["a.md.age"], None, None),
            Err(AdoptError::HasPayloads(vec!["a.md.age".to_string()]))
        );
        assert_eq!(
            plan(
                &adoption(AdoptKind::Drive, None, sealed()),
                &["deep/b.age", "a.md"],
                None,
                None
            ),
            Err(AdoptError::HasPayloads(vec!["deep/b.age".to_string()]))
        );
        assert_eq!(
            plan(
                &adoption(AdoptKind::Drive, None, Encryption::To("age1x".into())),
                &[],
                None,
                None
            ),
            Err(AdoptError::NotARecipient)
        );
        assert_eq!(
            plan(&plain, &[".gitattributes"], None, None),
            Err(AdoptError::GitattributesNotRead)
        );
        assert_eq!(
            plan(
                &adoption(AdoptKind::Drive, None, sealed()),
                &[".gitignore"],
                None,
                None
            ),
            Err(AdoptError::GitignoreNotRead)
        );
        // Plaintext content may hold nothing outside it that looks like a payload either way.
        plan(
            &adoption(AdoptKind::Drive, Some("notes"), Encryption::Plaintext),
            &["notes/a.md", "elsewhere/x.age"],
            None,
            None,
        )
        .expect("outside the content is not Fjord's");
    }

    #[test]
    fn the_content_is_a_directory_with_something_in_it() {
        let at = |content: &str, existing: &[&str]| {
            plan(
                &adoption(AdoptKind::Drive, Some(content), Encryption::Plaintext),
                existing,
                None,
                None,
            )
        };
        let manifest = at("notes/", &["notes/a.md"]).expect("a trailing slash is taken off");
        assert!(manifest.files[0].contents.contains(r#""content": "notes""#));
        for content in [
            "..", "/abs", "a\\b", ".git", ".fjord/x", "a//b", "con", "a:b", "",
        ] {
            assert!(
                matches!(
                    at(content, &["x/a.md"]),
                    Err(AdoptError::InvalidContent { .. })
                ),
                "{content}"
            );
        }
        for (content, existing) in [
            ("empty", &["a.md"][..]),
            ("a.md", &["a.md"]),
            ("Notes", &["notes/a.md"]),
        ] {
            assert_eq!(
                at(content, existing),
                Err(AdoptError::EmptyContent(content.to_string())),
                "{content}"
            );
        }
    }
}

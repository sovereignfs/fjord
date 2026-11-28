// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Planning a **version 2** repository (spec §2–§12): a new one, and changing an existing one's encryption. Pure, like the rest
//! of the scaffolding: the caller says what is there and does the writing ([`super::write`] writes a new repository's files).
//!
//! Version 1's planners, beside this module, are what the command-line tool and the web still write until the writers move
//! (ROADMAP P24, P26). A repository planned here declares [`VERSION`].

use super::{
    FileChange, Origin, Plan, PlannedFile, SetupFile, SiteEngine, ASTRO_FILES, ASTRO_GITIGNORE,
    GITIGNORE, JEKYLL_FILES, JEKYLL_GITIGNORE, SETUP_GITATTRIBUTES,
};
use crate::manifest::{field, EncryptionField, Kind, Manifest, SUFFIX_AGE, TOOL_AGE};
use crate::REPOSITORY_MANIFEST;
use serde_json::{json, Map, Value};

/// The format version these plans declare.
pub const VERSION: u32 = 2;

/// The plaintext guard of an encrypted repository: spec §6.5's `.gitignore`, with a comment saying why.
pub const GUARD: &str = include_str!("../../templates/v2/guard.gitignore");

pub(crate) const GITATTRIBUTES: &str = include_str!("../../templates/v2/gitattributes");
const README: &str = include_str!("../../templates/v2/README.md");
const JOURNAL_README: &str = include_str!("../../templates/v2/README-journal.md");
const SITE_README: &str = include_str!("../../templates/v2/README-ssg.md");
const ENCRYPTED: &str = include_str!("../../templates/v2/encrypted.md");
const ENCRYPTED_JOURNAL: &str = include_str!("../../templates/v2/encrypted-journal.md");
const PLAINTEXT: &str = include_str!("../../templates/v2/plaintext.md");
const WELCOME: &str = include_str!("../../templates/v2/welcome.md");
const SITE_WELCOME: &str = include_str!("../../templates/v2/ssg-welcome.md");

/// The engine files that name where the content is, in their version 2 wording; the others are version 1's, unchanged.
const ENGINE_FILES: &[(&str, &str)] = &[
    (
        "_config.yml",
        include_str!("../../templates/v2/jekyll-config.yml"),
    ),
    (
        "astro.config.mjs",
        include_str!("../../templates/v2/astro.config.mjs"),
    ),
    (
        "src/content.config.ts",
        include_str!("../../templates/v2/content.config.ts"),
    ),
];

/// The content directory of a new site, which the engine is configured to read.
pub const SITE_CONTENT: &str = "content";

/// How a repository's files are to be kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Encryption {
    Plaintext,
    /// Encrypted to this age X25519 recipient, the person's own public key (spec §6.2).
    To(String),
}

/// What a new repository is. A site has no choice of encryption: it is never encrypted (spec §3.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewKind {
    Drive(Encryption),
    Journal(Encryption),
    Site(SiteEngine),
}

/// A repository to make.
#[derive(Debug, Clone)]
pub struct NewRepository {
    /// The display label, `fjord.json`'s `name`.
    pub name: String,
    /// Tool and version, recorded in `generator`.
    pub generator: String,
    pub kind: NewKind,
}

/// Whether a client makes a repository of `kind` encrypted unless its owner chooses otherwise: a journal only. Spec §3.1.
pub fn encrypted_by_default(kind: &Kind) -> bool {
    *kind == Kind::Journal
}

/// Why a repository cannot be planned.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlanError {
    /// What was given as the recipient is not an age X25519 public key. Never repeated: it may be a secret key.
    #[error("the recipient is not an age X25519 public key (age1…)")]
    NotARecipient,
}

impl PlanError {
    /// A stable name for the refusal, for a client that reports it.
    pub fn code(&self) -> &'static str {
        match self {
            PlanError::NotARecipient => "not_a_recipient",
        }
    }
}

/// Whether `recipient` can be written into `fjord.json` as the repository's: shaped as an age X25519 key, exactly as written,
/// and, where `age` is built in, with a checksum that holds.
pub(crate) fn is_recipient(recipient: &str) -> bool {
    let shaped = crate::manifest::is_recipient_shaped(recipient);
    #[cfg(feature = "crypto")]
    let shaped = shaped
        && crate::manifest::classify_recipient(recipient)
            == Some(crate::manifest::RecipientKind::X25519);
    shaped
}

/// The `README.md` of a new drive or journal, saying whether it is encrypted.
pub(crate) fn readme(journal: bool, encrypted: bool) -> String {
    let (readme, section) = if journal {
        (JOURNAL_README, ENCRYPTED_JOURNAL)
    } else {
        (README, ENCRYPTED)
    };
    readme.replace(
        "{{encryption}}",
        if encrypted { section } else { PLAINTEXT },
    )
}

/// The `encryption` object of spec §3.2 for `recipient`. A journal names its files by id inside a tar container, so that no
/// name or time shows (§7.2, §11.2); anything else keeps its files' names.
pub(crate) fn encryption_object(recipient: &str, by_id: bool) -> Value {
    json!({
        field::TOOL: TOOL_AGE,
        field::RECIPIENT: recipient,
        field::SUFFIX: SUFFIX_AGE,
        field::CONTAINER: if by_id { "tar" } else { "none" },
        // Binary: ciphertext is unreadable either way, so armor costs size and buys nothing (§3.2).
        field::ARMOR: false,
        field::FILE_NAMING: if by_id { "id" } else { "plain" },
    })
}

/// The fields of a new `fjord.json`.
pub(crate) struct ManifestFields<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub created_at: &'a str,
    pub generator: &'a str,
    /// `None` for a drive, which writes no `kind` (spec §3.1).
    pub kind: Option<&'a str>,
    pub site: Option<SiteEngine>,
    /// `None` for plaintext, which writes no `encryption` (spec §3.2).
    pub encryption: Option<Value>,
    pub content: Option<&'a str>,
}

/// `fjord.json`, its fields in the spec's order (§3).
pub(crate) fn manifest(fields: ManifestFields<'_>) -> String {
    let mut manifest = Map::new();
    manifest.insert(field::FJORD.into(), json!(VERSION));
    manifest.insert(field::ID.into(), json!(fields.id));
    manifest.insert(field::NAME.into(), json!(fields.name));
    manifest.insert(field::CREATED_AT.into(), json!(fields.created_at));
    manifest.insert(field::GENERATOR.into(), json!(fields.generator));
    if let Some(kind) = fields.kind {
        manifest.insert(field::KIND.into(), json!(kind));
    }
    if let Some(engine) = fields.site {
        manifest.insert(field::SSG.into(), json!({ field::ENGINE: engine.as_str() }));
    }
    if let Some(encryption) = fields.encryption {
        manifest.insert(field::ENCRYPTION.into(), encryption);
    }
    if let Some(content) = fields.content {
        manifest.insert(field::CONTENT.into(), json!(content));
    }
    super::pretty(&Value::Object(manifest))
}

fn file(path: impl Into<String>, contents: impl Into<String>) -> PlannedFile {
    PlannedFile {
        path: path.into(),
        contents: contents.into(),
    }
}

/// Decide what a new repository contains, with the clock and the identifiers of this moment. See [`plan_new_with`].
#[cfg(feature = "native")]
pub fn plan_new(new: &NewRepository) -> Result<Plan, PlanError> {
    let origin = Origin {
        created_at: crate::scalar::now_rfc3339_utc(),
        repository_id: crate::scalar::new_ulid(),
        vault_id: crate::scalar::new_ulid(),
        welcome_id: crate::scalar::new_ulid(),
        private_vault_id: crate::scalar::new_ulid(),
    };
    plan_new_with(new, &origin)
}

/// Decide what a new repository contains. Pure: the same [`NewRepository`] and [`Origin`] give the same plan (an origin's vault
/// identifiers are not used, since version 2 has no vaults). The plan names no vaults.
///
/// An encrypted repository gets no starter document: this plan cannot encrypt one, and writing it in the clear would break
/// spec §6.5. A journal gets no starter entry, whose `date` only the client writing it knows.
pub fn plan_new_with(new: &NewRepository, origin: &Origin) -> Result<Plan, PlanError> {
    let (kind, site, encryption) = match &new.kind {
        NewKind::Drive(encryption) => (None, None, encryption.clone()),
        NewKind::Journal(encryption) => (Some(Kind::JOURNAL), None, encryption.clone()),
        NewKind::Site(engine) => (Some(Kind::SSG), Some(*engine), Encryption::Plaintext),
    };
    if let Encryption::To(recipient) = &encryption {
        if !is_recipient(recipient) {
            return Err(PlanError::NotARecipient);
        }
    }
    let journal = matches!(new.kind, NewKind::Journal(_));
    let object = match &encryption {
        Encryption::To(recipient) => Some(encryption_object(recipient, journal)),
        Encryption::Plaintext => None,
    };
    let encrypted = object.is_some();

    let mut files = vec![
        file(
            REPOSITORY_MANIFEST,
            manifest(ManifestFields {
                id: &origin.repository_id,
                name: &new.name,
                created_at: &origin.created_at,
                generator: &new.generator,
                kind,
                site,
                encryption: object,
                content: site.map(|_| SITE_CONTENT),
            }),
        ),
        file(".gitattributes", GITATTRIBUTES),
    ];
    match &new.kind {
        NewKind::Drive(_) | NewKind::Journal(_) => {
            files.push(file(
                ".gitignore",
                if encrypted { GUARD } else { GITIGNORE },
            ));
            files.push(file("README.md", readme(journal, encrypted)));
            if !encrypted && !journal {
                files.push(file(
                    "welcome.md",
                    WELCOME
                        .replace("{{id}}", &origin.welcome_id)
                        .replace("{{created}}", &origin.created_at),
                ));
            }
        }
        NewKind::Site(engine) => files.extend(site_files(new, origin, *engine)),
    }

    Ok(Plan {
        files,
        repository_id: origin.repository_id.clone(),
        vaults: Vec::new(),
        created_at: origin.created_at.clone(),
    })
}

/// What a new site has besides `fjord.json` and `.gitattributes`: the engine's files and a first post in the content.
fn site_files(new: &NewRepository, origin: &Origin, engine: SiteEngine) -> Vec<PlannedFile> {
    let (engine_files, engine_gitignore, label, build) = match engine {
        SiteEngine::Astro => (
            ASTRO_FILES,
            ASTRO_GITIGNORE,
            "Astro",
            "Build it with Node.js: `npm install`, then `npm run build`; the site is written to `dist/`.",
        ),
        SiteEngine::Jekyll => (
            JEKYLL_FILES,
            JEKYLL_GITIGNORE,
            "Jekyll",
            "Build it with Ruby: `bundle install`, then `bundle exec jekyll build`; the site is written to `_site/`.",
        ),
    };
    // Jekyll's rule, not a convention: a post's name is its date and title (Research 0001).
    let welcome = match engine {
        SiteEngine::Astro => format!("{SITE_CONTENT}/posts/welcome.md"),
        SiteEngine::Jekyll => format!(
            "{SITE_CONTENT}/_posts/{}-welcome.md",
            origin.created_at.get(..10).unwrap_or("")
        ),
    };
    // The name goes into YAML as a JSON string, which YAML reads as a double-quoted scalar, so no name can break the file.
    let quoted_name = Value::String(new.name.clone()).to_string();

    let mut files = vec![
        file(".gitignore", format!("{GITIGNORE}{engine_gitignore}")),
        file(
            "README.md",
            SITE_README
                .replace("{{engine}}", label)
                .replace("{{build}}", build),
        ),
        file(
            welcome,
            SITE_WELCOME
                .replace("{{id}}", &origin.welcome_id)
                .replace("{{created}}", &origin.created_at),
        ),
    ];
    for (path, contents) in engine_files {
        let contents = ENGINE_FILES
            .iter()
            .find(|(replaced, _)| replaced == path)
            .map_or(*contents, |(_, own)| own);
        files.push(file(*path, contents.replace("{{name}}", &quoted_name)));
    }
    files
}

// --- The guard -------------------------------------------------------------------------------------------------

/// The root `.gitignore` of a repository becoming encrypted: the guard on its own where there is none, or the guard after
/// what is there, so that its rules come last in that file and win. `None` when it already ends with the guard. Spec §6.5.
///
/// A `.gitignore` below the root is read after this one and can let a file back in: a client checks for files in the clear
/// before it commits (`verify`'s `E201`), as the spec requires.
pub fn guard_added(existing: Option<&str>) -> Option<SetupFile> {
    let (contents, change) = match existing {
        None => (GUARD.to_string(), FileChange::Create),
        Some(text) if text == GUARD || text.ends_with(&format!("\n{GUARD}")) => return None,
        Some("") => (GUARD.to_string(), FileChange::Append),
        Some(text) => {
            let mut contents = text.to_string();
            if !contents.ends_with('\n') {
                contents.push('\n');
            }
            contents.push('\n');
            contents.push_str(GUARD);
            (contents, FileChange::Append)
        }
    };
    Some(SetupFile {
        path: ".gitignore".to_string(),
        contents,
        change,
    })
}

/// What to do with the root `.gitignore` of a repository becoming plaintext.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GuardRemoval {
    /// It is the guard and nothing else: delete it.
    Delete,
    /// The guard was added after a person's own lines: write this, which is what was there before.
    Rewrite(String),
    /// It is not the guard as [`guard_added`] writes it (a person changed it): leave it, and say so.
    Keep,
}

/// Undo [`guard_added`], touching nothing it did not write.
pub fn guard_removed(gitignore: &str) -> GuardRemoval {
    if gitignore == GUARD {
        return GuardRemoval::Delete;
    }
    match gitignore
        .strip_suffix(GUARD)
        .and_then(|rest| rest.strip_suffix('\n'))
        .filter(|rest| rest.ends_with('\n'))
    {
        Some(before) => GuardRemoval::Rewrite(before.to_string()),
        None => GuardRemoval::Keep,
    }
}

/// Whether a `.gitignore` ignores every file, as the guard's `*` line does: left in a plaintext repository, it would keep new
/// files out of commits.
fn ignores_everything(gitignore: &str) -> bool {
    gitignore.lines().any(|line| line.trim() == "*")
}

// --- Changing a repository's encryption ---------------------------------------------------------------------------

/// Why a repository's encryption cannot be changed. Nothing is written when one is returned.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConvertError {
    /// `fjord.json` is not a JSON object.
    #[error("fjord.json is not a JSON object")]
    Unreadable,
    /// Version 1 converts vaults, not repositories, and a newer version is never written (spec §10.1).
    #[error("only a version {VERSION} repository is converted")]
    NotVersion2,
    /// Spec §3.1: a site is published, so it is never encrypted.
    #[error("a site is never encrypted (spec §3.1)")]
    Site,
    #[error("the repository is already encrypted")]
    AlreadyEncrypted,
    #[error("the repository is not encrypted")]
    NotEncrypted,
    /// `encryption` is neither an object nor `null`: whether the files are encrypted cannot be told.
    #[error("fjord.json's encryption cannot be read")]
    EncryptionUnreadable,
    #[error("the recipient is not an age X25519 public key (age1…)")]
    NotARecipient,
}

impl ConvertError {
    /// A stable name for the refusal, for a client that reports it.
    pub fn code(&self) -> &'static str {
        match self {
            ConvertError::Unreadable => "manifest_unusable",
            ConvertError::NotVersion2 => "not_version_2",
            ConvertError::Site => "site",
            ConvertError::AlreadyEncrypted => "already_encrypted",
            ConvertError::NotEncrypted => "not_encrypted",
            ConvertError::EncryptionUnreadable => "encryption_unreadable",
            ConvertError::NotARecipient => "not_a_recipient",
        }
    }
}

/// What making a plaintext repository an encrypted one changes (spec §6.7), in the order a client writes it: the guard and
/// the merge guard first, then the checkout's record (§6.6, adoption), then `fjord.json`; ending the checkout encrypts the
/// files. The files themselves are not touched here.
#[derive(Debug, Clone)]
pub struct EncryptPlan {
    /// The root `.gitignore` with the guard, or `None` when it has it.
    pub guard: Option<SetupFile>,
    /// `.gitattributes` with spec §9's merge guard, or `None` when it has it.
    pub merge_guard: Option<SetupFile>,
    /// `fjord.json` with `encryption` set, plain file naming (§6.7), and every other field, known or not, where it was.
    pub manifest: String,
}

fn version_2(manifest: &[u8]) -> Result<Manifest, ConvertError> {
    let parsed = Manifest::parse(manifest).map_err(|_| ConvertError::Unreadable)?;
    if parsed.version() != Some(i64::from(VERSION)) {
        return Err(ConvertError::NotVersion2);
    }
    Ok(parsed)
}

/// Plan making the repository whose `fjord.json` is `manifest` encrypted to `recipient`. `gitignore` and `gitattributes` are
/// the text of those files at the root, or `None` where there is none.
pub fn plan_encrypt(
    manifest: &[u8],
    recipient: &str,
    gitignore: Option<&str>,
    gitattributes: Option<&str>,
) -> Result<EncryptPlan, ConvertError> {
    let parsed = version_2(manifest)?;
    match parsed.encryption() {
        EncryptionField::Absent | EncryptionField::Null => {}
        EncryptionField::Object(_) => return Err(ConvertError::AlreadyEncrypted),
        EncryptionField::NotAnObject => return Err(ConvertError::EncryptionUnreadable),
    }
    if parsed.kind().declared() == Kind::Ssg {
        return Err(ConvertError::Site);
    }
    if !is_recipient(recipient) {
        return Err(ConvertError::NotARecipient);
    }

    let mut raw = parsed.raw().clone();
    raw.insert(
        field::ENCRYPTION.to_string(),
        encryption_object(recipient, false),
    );
    let merge_guard = match gitattributes {
        None => Some(SetupFile {
            path: ".gitattributes".to_string(),
            contents: SETUP_GITATTRIBUTES.to_string(),
            change: FileChange::Create,
        }),
        Some(text) => super::merge_guard_added(Some(text)).map(|contents| SetupFile {
            path: ".gitattributes".to_string(),
            contents,
            change: FileChange::Append,
        }),
    };
    Ok(EncryptPlan {
        guard: guard_added(gitignore),
        merge_guard,
        manifest: super::pretty(&Value::Object(raw)),
    })
}

/// `fjord.json` with the encrypted repository's recipient replaced by `recipient`, every other field where it was. The
/// payloads are the client's to encrypt again to it, with the manifest written after them (spec §11.4: this revokes
/// nothing already committed).
pub fn plan_replace_key(manifest: &[u8], recipient: &str) -> Result<String, ConvertError> {
    let parsed = version_2(manifest)?;
    match parsed.encryption() {
        EncryptionField::Object(_) => {}
        EncryptionField::Absent | EncryptionField::Null => return Err(ConvertError::NotEncrypted),
        EncryptionField::NotAnObject => return Err(ConvertError::EncryptionUnreadable),
    }
    if !is_recipient(recipient) {
        return Err(ConvertError::NotARecipient);
    }
    let mut raw = parsed.raw().clone();
    if let Some(Value::Object(encryption)) = raw.get_mut(field::ENCRYPTION) {
        encryption.insert(field::RECIPIENT.to_string(), json!(recipient));
    }
    Ok(super::pretty(&Value::Object(raw)))
}

/// What making an encrypted repository plaintext changes (spec §6.7), after a checkout has decrypted every file: `fjord.json`,
/// then the payloads (the client's to remove), then the guard, and the checkout's record last.
#[derive(Debug, Clone)]
pub struct DecryptPlan {
    /// `fjord.json` with `encryption` null, every other field where it was.
    pub manifest: String,
    /// What to do with the root `.gitignore`; [`GuardRemoval::Keep`] when there is none.
    pub gitignore: GuardRemoval,
    /// The `.gitignore` that is left still ignores every file, so the decrypted files would not be committed: say so.
    pub still_ignored: bool,
}

/// Plan making the repository whose `fjord.json` is `manifest` plaintext. `gitignore` is the text of its root `.gitignore`.
pub fn plan_decrypt(manifest: &[u8], gitignore: Option<&str>) -> Result<DecryptPlan, ConvertError> {
    let parsed = version_2(manifest)?;
    match parsed.encryption() {
        EncryptionField::Object(_) => {}
        EncryptionField::Absent | EncryptionField::Null => return Err(ConvertError::NotEncrypted),
        EncryptionField::NotAnObject => return Err(ConvertError::EncryptionUnreadable),
    }
    let mut raw = parsed.raw().clone();
    raw.insert(field::ENCRYPTION.to_string(), Value::Null);
    let removal = gitignore.map_or(GuardRemoval::Keep, guard_removed);
    let left = match &removal {
        GuardRemoval::Delete => None,
        GuardRemoval::Rewrite(text) => Some(text.as_str()),
        GuardRemoval::Keep => gitignore,
    };
    let still_ignored = left.is_some_and(ignores_everything);
    Ok(DecryptPlan {
        manifest: super::pretty(&Value::Object(raw)),
        gitignore: removal,
        still_ignored,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECIPIENT: &str = "age1ql3z7hjy54pw3hyww5ayyfg7zqgvc7w3j2elw8zmrj2kg5sfn9aqmcac8p";

    fn origin() -> Origin {
        // 2026-11-27T09:29:00Z, and a different byte for every part of every identifier.
        let random: Vec<u8> = (0..Origin::ENTROPY_BYTES as u8).collect();
        Origin::from_entropy(1_795_771_740_000, &random).expect("origin")
    }

    fn new(kind: NewKind) -> Result<Plan, PlanError> {
        plan_new_with(
            &NewRepository {
                name: "Mine".to_string(),
                generator: "test".to_string(),
                kind,
            },
            &origin(),
        )
    }

    /// No placeholder of ours is left in what is written. (Jekyll's own `{{ … }}` tags are its business.)
    fn assert_filled(file: &PlannedFile) {
        for placeholder in [
            "{{name}}",
            "{{id}}",
            "{{created}}",
            "{{engine}}",
            "{{build}}",
            "{{encryption}}",
        ] {
            assert!(
                !file.contents.contains(placeholder),
                "{}: {placeholder}",
                file.path
            );
        }
        assert!(
            !file.contents.to_lowercase().contains("vault"),
            "{} speaks of vaults",
            file.path
        );
    }

    fn contents<'a>(plan: &'a Plan, path: &str) -> &'a str {
        &plan
            .files
            .iter()
            .find(|file| file.path == path)
            .unwrap_or_else(|| panic!("no {path} in {:?}", plan.paths()))
            .contents
    }

    #[test]
    fn every_kind_of_new_repository_has_its_files_and_no_vault() {
        let cases = [
            (
                NewKind::Drive(Encryption::Plaintext),
                vec![
                    "fjord.json",
                    ".gitattributes",
                    ".gitignore",
                    "README.md",
                    "welcome.md",
                ],
            ),
            (
                NewKind::Drive(Encryption::To(RECIPIENT.to_string())),
                vec!["fjord.json", ".gitattributes", ".gitignore", "README.md"],
            ),
            (
                NewKind::Journal(Encryption::Plaintext),
                vec!["fjord.json", ".gitattributes", ".gitignore", "README.md"],
            ),
            (
                NewKind::Journal(Encryption::To(RECIPIENT.to_string())),
                vec!["fjord.json", ".gitattributes", ".gitignore", "README.md"],
            ),
        ];
        for (kind, paths) in cases {
            let plan = new(kind.clone()).expect("a plan");
            assert_eq!(plan.paths(), paths, "{kind:?}");
            assert!(plan.vaults.is_empty());
            let manifest = Manifest::parse(contents(&plan, "fjord.json").as_bytes()).expect("json");
            assert_eq!(manifest.version(), Some(2), "{kind:?}");
            assert!(!manifest.has("vaults"), "{kind:?}");
            plan.files.iter().for_each(assert_filled);
        }
    }

    #[test]
    fn a_journal_names_files_by_id_and_a_drive_keeps_their_names() {
        let object = |kind: NewKind| {
            let plan = new(kind).expect("a plan");
            let manifest = Manifest::parse(contents(&plan, "fjord.json").as_bytes()).expect("json");
            manifest.raw().get("encryption").cloned()
        };
        let to = Encryption::To(RECIPIENT.to_string());
        assert_eq!(
            object(NewKind::Journal(to.clone())),
            Some(
                json!({"tool":"age","recipient":RECIPIENT,"suffix":".age","container":"tar","armor":false,"fileNaming":"id"})
            )
        );
        assert_eq!(
            object(NewKind::Drive(to)),
            Some(
                json!({"tool":"age","recipient":RECIPIENT,"suffix":".age","container":"none","armor":false,"fileNaming":"plain"})
            )
        );
        assert_eq!(object(NewKind::Drive(Encryption::Plaintext)), None);
    }

    #[test]
    fn the_encrypted_guard_is_the_specs_block_and_the_plaintext_ignore_is_not_it() {
        let encrypted = new(NewKind::Drive(Encryption::To(RECIPIENT.to_string()))).expect("plan");
        assert_eq!(contents(&encrypted, ".gitignore"), GUARD);
        // Spec §6.5's block, line for line, after the comment.
        let rules: Vec<&str> = GUARD
            .lines()
            .filter(|line| !line.starts_with('#') && !line.is_empty())
            .collect();
        assert_eq!(
            rules,
            [
                "*",
                "!*/",
                "!*.age",
                "!/fjord.json",
                "!/.gitignore",
                "!/.gitattributes",
                "!/README.md"
            ]
        );
        let plain = new(NewKind::Drive(Encryption::Plaintext)).expect("plan");
        assert!(!ignores_everything(contents(&plain, ".gitignore")));
    }

    #[test]
    fn replacing_the_key_changes_the_recipient_and_nothing_else() {
        let other = "age1zvkyg2lqzraa2lnjvqej32nkuu0ues2s82hzrye869xeexvn73equnujwj";
        let manifest = format!(
            r#"{{"fjord":2,"x":1,"encryption":{{"tool":"age","recipient":"{RECIPIENT}","y":2,"armor":false}},"name":"n"}}"#
        );
        let replaced = plan_replace_key(manifest.as_bytes(), other).expect("a plan");
        let expected = manifest.replace(RECIPIENT, other);
        let compact = |text: &str| {
            serde_json::to_string(&serde_json::from_str::<Value>(text).expect("json"))
                .expect("json")
        };
        assert_eq!(compact(&replaced), compact(&expected));

        assert_eq!(
            plan_replace_key(br#"{"fjord":2,"encryption":null}"#, other),
            Err(ConvertError::NotEncrypted)
        );
        assert_eq!(
            plan_replace_key(manifest.as_bytes(), "AGE-SECRET-KEY-1"),
            Err(ConvertError::NotARecipient)
        );
    }

    #[test]
    fn a_new_site_is_plaintext_with_its_content_where_the_engine_reads_it() {
        for (engine, post) in [
            (SiteEngine::Astro, "content/posts/welcome.md"),
            (SiteEngine::Jekyll, "content/_posts/2026-11-27-welcome.md"),
        ] {
            let plan = new(NewKind::Site(engine)).expect("a plan");
            let manifest = Manifest::parse(contents(&plan, "fjord.json").as_bytes()).expect("json");
            assert_eq!(manifest.string("content"), Some("content"));
            assert!(!manifest.has("encryption"));
            assert!(contents(&plan, post).contains("id: "));
            plan.files.iter().for_each(assert_filled);
        }
    }

    #[test]
    fn nothing_but_a_public_key_is_written_as_a_recipient() {
        let secret = "AGE-SECRET-KEY-1QQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQ";
        for bad in [
            secret,
            "",
            "age1nonsense",
            &format!(" {RECIPIENT}"),
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJ",
        ] {
            let refused = new(NewKind::Drive(Encryption::To(bad.to_string())));
            assert_eq!(refused.expect_err(bad), PlanError::NotARecipient, "{bad}");
        }
    }

    #[test]
    fn only_a_journal_is_encrypted_unless_its_owner_says_otherwise() {
        assert!(encrypted_by_default(&Kind::Journal));
        for kind in [Kind::Drive, Kind::Ssg, Kind::Unknown("x".into())] {
            assert!(!encrypted_by_default(&kind), "{kind:?}");
        }
    }

    #[test]
    fn the_guard_goes_after_a_persons_own_lines_and_comes_off_again_exactly() {
        for own in [None, Some(""), Some("node_modules/\n"), Some("a\nb")] {
            let added = guard_added(own).expect("a change");
            assert!(added.contents.ends_with(GUARD));
            let removed = guard_removed(&added.contents);
            match own {
                None | Some("") => assert_eq!(removed, GuardRemoval::Delete, "{own:?}"),
                // A last line without a newline gains one; nothing else changes.
                Some(text) => assert_eq!(
                    removed,
                    GuardRemoval::Rewrite(format!("{}\n", text.trim_end_matches('\n'))),
                    "{own:?}"
                ),
            }
            // And a second time is nothing to do.
            assert_eq!(guard_added(Some(&added.contents)), None, "{own:?}");
        }
        assert_eq!(guard_removed(GUARD), GuardRemoval::Delete);
        // A guard a person changed is left alone.
        assert_eq!(
            guard_removed(&format!("{GUARD}!notes.md\n")),
            GuardRemoval::Keep
        );
        assert_eq!(guard_removed("node_modules/\n"), GuardRemoval::Keep);
        // Nor one written straight after a person's rules, which is not how this adds it.
        assert_eq!(
            guard_removed(&format!("node_modules/\n{GUARD}")),
            GuardRemoval::Keep
        );
    }

    fn plain_manifest(extra: &str) -> Vec<u8> {
        format!(r#"{{"fjord":2,"id":"01jagc4k7pqw2xn8rvty5zb3md","name":"R","createdAt":"2026-11-27T09:34:00Z","futureField":[1]{extra}}}"#)
            .into_bytes()
    }

    #[test]
    fn encrypting_sets_encryption_and_keeps_everything_else() {
        let plan = plan_encrypt(
            &plain_manifest(r#","kind":"journal""#),
            RECIPIENT,
            Some("x\n"),
            None,
        )
        .expect("a plan");
        let manifest: Value = serde_json::from_str(&plan.manifest).expect("json");
        assert_eq!(manifest["futureField"], json!([1]));
        assert_eq!(manifest["kind"], json!("journal"));
        // §6.7: plain names, so that files keep theirs.
        assert_eq!(manifest["encryption"]["fileNaming"], json!("plain"));
        assert_eq!(manifest["encryption"]["recipient"], json!(RECIPIENT));
        assert_eq!(plan.guard.expect("a guard").change, FileChange::Append);
        let merge = plan.merge_guard.expect("a merge guard");
        assert_eq!(merge.change, FileChange::Create);
        assert!(super::super::has_merge_guard(&merge.contents));
        // A repository that already has both gets neither again.
        let plan = plan_encrypt(
            &plain_manifest(r#","encryption":null"#),
            RECIPIENT,
            Some(GUARD),
            Some("*.age binary -diff -merge\n"),
        )
        .expect("a plan");
        assert!(plan.guard.is_none() && plan.merge_guard.is_none());
    }

    #[test]
    fn encrypting_is_refused_where_it_cannot_or_must_not_be() {
        let refused = |manifest: &[u8], recipient: &str| {
            plan_encrypt(manifest, recipient, None, None).expect_err("refused")
        };
        assert_eq!(refused(b"[]", RECIPIENT), ConvertError::Unreadable);
        assert_eq!(
            refused(&plain_manifest("").replace_first(b'2', b'1'), RECIPIENT),
            ConvertError::NotVersion2
        );
        assert_eq!(
            refused(&plain_manifest(r#","kind":"ssg""#), RECIPIENT),
            ConvertError::Site
        );
        assert_eq!(
            refused(&plain_manifest(r#","encryption":{}"#), RECIPIENT),
            ConvertError::AlreadyEncrypted
        );
        assert_eq!(
            refused(&plain_manifest(r#","encryption":true"#), RECIPIENT),
            ConvertError::EncryptionUnreadable
        );
        assert_eq!(
            refused(&plain_manifest(""), "age1nonsense"),
            ConvertError::NotARecipient
        );
    }

    #[test]
    fn decrypting_clears_encryption_and_takes_off_only_its_own_guard() {
        let encrypted = plain_manifest(
            r#","encryption":{"tool":"age","recipient":"age1x","suffix":".age","container":"none","armor":false,"fileNaming":"plain"}"#,
        );
        let plan = plan_decrypt(&encrypted, Some(GUARD)).expect("a plan");
        let manifest: Value = serde_json::from_str(&plan.manifest).expect("json");
        assert_eq!(manifest["encryption"], Value::Null);
        assert_eq!(manifest["futureField"], json!([1]));
        assert_eq!(plan.gitignore, GuardRemoval::Delete);
        assert!(!plan.still_ignored);
        // A changed guard is kept, and the client is told its `*` would keep the files out of commits.
        let changed = format!("{GUARD}!keep\n");
        let plan = plan_decrypt(&encrypted, Some(&changed)).expect("a plan");
        assert_eq!(plan.gitignore, GuardRemoval::Keep);
        assert!(plan.still_ignored);
        assert_eq!(
            plan_decrypt(&plain_manifest(""), None).expect_err("plain"),
            ConvertError::NotEncrypted
        );
    }

    /// `[u8]` with its first `from` made `to`, for a version in a manifest.
    trait ReplaceFirst {
        fn replace_first(&self, from: u8, to: u8) -> Vec<u8>;
    }
    impl ReplaceFirst for [u8] {
        fn replace_first(&self, from: u8, to: u8) -> Vec<u8> {
            let mut bytes = self.to_vec();
            if let Some(at) = bytes.iter().position(|b| *b == from) {
                bytes[at] = to;
            }
            bytes
        }
    }
}

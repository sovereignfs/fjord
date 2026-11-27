// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Finishing a merge in a version 2 repository. Spec §9.1.
//!
//! The rules are `sync`'s ([`crate::cmd::sync`]). A repository encrypted as a whole adds these, each of which undoes the
//! merge instead of committing something wrong:
//!
//! - one side having changed whether the repository is encrypted, or its format version, is not merged here;
//! - the files kept in the clear are merged as text or not at all, since a second copy beside one would be plaintext;
//! - a merged document is written to the **merged** `fjord.json`'s recipient. Where the key was replaced on one side
//!   (`fjord key replace`), what the other side wrote meanwhile is encrypted again to it, so that nothing is left under
//!   a key that is no longer the repository's;
//! - nothing is committed that `verify` finds in the clear.

use crate::cli::{ExitCode, GlobalArgs};
use crate::cmd::sync::{resolve, Codec, Merged, Outcome};
use crate::cmd::{load_identity_text, plural, Sealer};
use crate::git::Git;
use anyhow::{anyhow, Context, Result};
use fjord_core::crypto::{self, Identities};
use fjord_core::listing::{FileKind, REPOSITORY_MACHINERY, ROOT_README};
use fjord_core::manifest::{self, EncryptionField, Manifest};
use fjord_core::repository::Repository;
use fjord_core::store::Writer;
use std::collections::BTreeSet;
use std::path::Path;
use zeroize::Zeroizing;

/// What a side's `fjord.json` says that a merge depends on.
struct Side {
    encrypted: bool,
    recipient: Option<String>,
}

fn side_of(bytes: &[u8]) -> Option<Side> {
    let manifest = Manifest::parse(bytes).ok()?;
    if manifest.version() != Some(i64::from(fjord_core::NEWEST_READABLE_VERSION)) {
        return None;
    }
    match manifest.encryption() {
        EncryptionField::Absent | EncryptionField::Null => Some(Side {
            encrypted: false,
            recipient: None,
        }),
        EncryptionField::Object(encryption) => Some(Side {
            encrypted: true,
            recipient: manifest::object_string(encryption, manifest::field::RECIPIENT)
                .map(String::from),
        }),
        EncryptionField::NotAnObject => None,
    }
}

/// Resolve `conflicted`, bring every document under the merged key, and commit the merge git has begun.
pub fn finish(
    root: &Path,
    git: &Git,
    conflicted: &[String],
    global: &GlobalArgs,
) -> Result<Merged> {
    let side = |revision: &str| {
        git.show(revision, fjord_core::REPOSITORY_MANIFEST)
            .and_then(|bytes| side_of(&bytes))
    };
    let (Some(ours), Some(theirs)) = (side("HEAD"), side("MERGE_HEAD")) else {
        return Ok(refused(
            "one side's fjord.json is not a version 2 manifest this build can read",
        ));
    };
    if ours.encrypted != theirs.encrypted {
        return Ok(refused(
            "one side changed whether the repository is encrypted. Merge it with git by hand, or take one side's \
             repository and add the other's changes to it",
        ));
    }
    let encrypted = ours.encrypted;

    // The files kept in the clear first: what the documents are written with is the merged fjord.json's to say.
    let mut resolved: Vec<(String, Outcome)> = Vec::new();
    let mut documents: Vec<&String> = Vec::new();
    for path in conflicted {
        let clear = REPOSITORY_MACHINERY.contains(&path.as_str()) || path == ROOT_README;
        if !(encrypted && clear) {
            documents.push(path);
            continue;
        }
        match (git.stage(2, path), git.stage(3, path)) {
            (Some(ours), Some(theirs)) => {
                let base = git.stage(1, path).unwrap_or_default();
                let Some(merged) = merged_text(git, &base, &ours, &theirs)? else {
                    let kept = keep_aside(root, path, &theirs)?;
                    return Ok(refused(&format!(
                        "{path} changed on both sides and cannot be merged. Theirs is kept at {kept}. Make {path} what \
                         it should be, commit it, and merge with git"
                    )));
                };
                std::fs::write(root.join(path), merged)
                    .with_context(|| format!("could not write {path}"))?;
                git.add_path(path)?;
                resolved.push((path.clone(), Outcome::Merged));
            }
            _ => resolved.push((path.clone(), resolve(root, git, path, &Codec::Plain)?)),
        }
    }

    let Some(merged) = Repository::open(root).ok().flatten() else {
        return Ok(refused("the merged fjord.json cannot be used"));
    };
    if merged.is_encrypted() != encrypted {
        return Ok(refused(
            "the merged fjord.json does not agree with either side about encryption",
        ));
    }
    let recipient = match side_of(&std::fs::read(root.join(fjord_core::REPOSITORY_MANIFEST))?) {
        Some(side) => side.recipient,
        None => return Ok(refused("the merged fjord.json cannot be used")),
    };
    let replaced = encrypted && (ours.recipient != recipient || theirs.recipient != recipient);

    // An identity is asked for only where there is something to open.
    let text: Option<Zeroizing<String>> = match encrypted && (replaced || !documents.is_empty()) {
        true => load_identity_text(global).ok().map(|(_, text)| text),
        false => None,
    };
    let identities: Option<Identities> = text
        .as_deref()
        .and_then(|text| crypto::parse_identities(text).ok());
    let sealer: Option<Sealer> = identities
        .as_ref()
        .and_then(|identities| Writer::new(merged.manifest(), identities).ok())
        .map(|writer| Sealer::Age(Box::new(writer)));
    if replaced && sealer.is_none() {
        return Ok(refused(&format!(
            "the repository's key was replaced on one side, and none of your identities has the new one ({}). Bring the \
             new identity file here, then run `fjord sync` again",
            recipient.as_deref().unwrap_or("none")
        )));
    }

    let mut written: BTreeSet<String> = BTreeSet::new();
    for path in documents {
        let codec = match encrypted && merged.classify(path) == Some(FileKind::Payload) {
            true => Codec::Payload {
                layout: merged.layout().clone(),
                sealer: sealer.as_ref(),
                identities: identities.as_ref(),
            },
            false => Codec::Plain,
        };
        let outcome = resolve(root, git, path, &codec)
            .with_context(|| format!("could not resolve {path}"))?;
        written.insert(path.clone());
        if let Outcome::BothKept { alongside, .. } = &outcome {
            written.insert(alongside.clone());
        }
        resolved.push((path.clone(), outcome));
    }

    if replaced {
        // What a side that had another key wrote since the two parted may be under that key.
        let base = git.merge_base("HEAD", "MERGE_HEAD")?;
        for (side, revision) in [(&ours, "HEAD"), (&theirs, "MERGE_HEAD")] {
            if side.recipient != recipient {
                written.extend(git.changed_between(&base, revision)?);
            }
        }
        let (Some(text), Some(identities), Some(sealer), Some(recipient)) =
            (&text, &identities, &sealer, &recipient)
        else {
            return Ok(refused("the repository's new key cannot be used"));
        };
        let new_alone = crypto::identity_for(text, recipient)?;
        for path in &written {
            if merged.classify(path) != Some(FileKind::Payload) || !root.join(path).is_file() {
                continue;
            }
            let stored =
                std::fs::read(root.join(path)).with_context(|| format!("could not read {path}"))?;
            if crypto::decrypt(&stored, &new_alone).is_ok() {
                continue;
            }
            let layout = merged.layout();
            let loaded = layout.load(&stored, Some(identities)).map_err(|error| {
                anyhow!(
                    "{path} is under another key, and none of your identities opens it: {error}"
                )
            })?;
            let leaf = path.rsplit('/').next().unwrap_or(path);
            let name = match &loaded.name {
                Some(name) => name.as_str(),
                None => leaf.strip_suffix(layout.suffix()).unwrap_or(leaf),
            };
            let again = sealer.seal(name, &loaded.plaintext)?;
            std::fs::write(root.join(path), again)
                .with_context(|| format!("could not write {path}"))?;
            git.add_path(path)?;
            resolved.push((path.clone(), Outcome::Resealed));
        }
    }

    // §6.5: a client that commits on its own authority looks first.
    if let Some(code) = crate::cmd::guard::ensure_nothing_in_the_clear(root)? {
        return Ok(Merged::Refused(code));
    }
    let unresolved = resolved
        .iter()
        .filter(|(_, outcome)| matches!(outcome, Outcome::BothKept { .. }))
        .count();
    git.commit_merge(&match unresolved {
        0 => "Merge remote changes".to_string(),
        count => format!(
            "Merge remote changes, {} unresolved",
            plural(count, "conflict", "conflicts")
        ),
    })?;
    Ok(Merged::Committed(resolved))
}

fn refused(why: &str) -> Merged {
    eprintln!("error: {why}.");
    Merged::Refused(ExitCode::Problems)
}

/// The three texts merged, or `None` when they do not merge cleanly.
fn merged_text(git: &Git, base: &[u8], ours: &[u8], theirs: &[u8]) -> Result<Option<Vec<u8>>> {
    let workspace = tempfile::tempdir().context("could not create a merge workspace")?;
    let [ours_file, base_file, theirs_file] =
        ["ours", "base", "theirs"].map(|name| workspace.path().join(name));
    for (path, bytes) in [
        (&ours_file, ours),
        (&base_file, base),
        (&theirs_file, theirs),
    ] {
        std::fs::write(path, bytes).context("could not write a merge side")?;
    }
    if !git.merge_file(&ours_file, &base_file, &theirs_file)? {
        return Ok(None);
    }
    Ok(Some(
        std::fs::read(&ours_file).context("could not read the merged file")?,
    ))
}

/// Keep their version of a file kept in the clear where it is no part of the repository: ignored, and outlasting the
/// undone merge. Returns where.
fn keep_aside(root: &Path, path: &str, theirs: &[u8]) -> Result<String> {
    let directory = root.join(".fjord").join("local").join("conflicts");
    std::fs::create_dir_all(&directory)
        .with_context(|| format!("could not create {}", directory.display()))?;
    let name = path.replace('/', "-");
    std::fs::write(directory.join(&name), theirs)
        .with_context(|| format!("could not keep their {path}"))?;
    Ok(format!(".fjord/local/conflicts/{name}"))
}

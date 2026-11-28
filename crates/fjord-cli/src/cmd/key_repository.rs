// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `fjord key show` and `fjord key replace`: the one identity of a version 2 repository. Spec §6.2, §11.3, §11.4.
//!
//! `replace` is the one command that writes to an identity file that already holds a key. It keeps every key that was
//! there, since the history opens with nothing else, and it saves the new one **before** any file is encrypted to it:
//! an interruption can leave a key unused, never a file that nothing opens.

use crate::cli::{ExitCode, GlobalArgs};
use crate::cmd::{
    default_identity_path, enclosing_repository, find_root, load_identity_text, open_for_writing,
    open_repository, plural, usage, write_atomically, Style, Writable,
};
use crate::git::Git;
use anyhow::{Context, Result};
use fjord_core::crypto::{self, Identities};
use fjord_core::manifest::{self, EncryptionField, Manifest};
use fjord_core::repository::Repository;
use fjord_core::scaffold::v2;
use fjord_core::store::Writer;
use fjord_core::{scalar, REPOSITORY_MANIFEST};
use std::io::{BufRead, IsTerminal, Write};
use zeroize::Zeroizing;

/// The comment that marks a key added by `replace`, and for which key it was made: a run that was interrupted uses it
/// again instead of adding another.
const REPLACES: &str = "# replaces: ";

fn recipient_in(repository: &Repository) -> Option<String> {
    match repository.manifest().encryption() {
        EncryptionField::Object(encryption) => {
            manifest::object_string(encryption, manifest::field::RECIPIENT).map(String::from)
        }
        _ => None,
    }
}

pub fn show(global: &GlobalArgs) -> Result<ExitCode> {
    let root = find_root(global.repo.as_deref())?;
    let recipient = open_repository(&root)?.as_ref().and_then(recipient_in);
    let (label, text) = load_identity_text(global)?;
    crypto::parse_identities(&text).with_context(|| format!("{label} is not a usable identity"))?;
    let keys = crypto::x25519_public_keys(&text);
    let held = recipient.as_ref().is_some_and(|own| keys.contains(own));

    if global.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "identity": label,
                "keys": keys,
                "repository": recipient,
                "held": recipient.as_ref().map(|_| held),
            }))
            .unwrap_or_else(|_| "{}".to_string())
        );
        return Ok(ExitCode::Ok);
    }
    let style = Style::detect();
    if !global.quiet {
        println!("  {} {label}", style.dim("identity"));
    }
    for key in &keys {
        match recipient.as_ref() == Some(key) {
            true if !global.quiet => println!("  {key}  {}", style.good("this repository's key")),
            _ => println!("  {key}"),
        }
    }
    if let Some(recipient) = recipient.filter(|_| !held && !global.quiet) {
        println!();
        println!(
            "  {}",
            style.warning(&format!(
                "None of these is the repository's key, {recipient}: it cannot be read or written with this identity."
            ))
        );
    }
    Ok(ExitCode::Ok)
}

pub fn replace(yes: bool, global: &GlobalArgs) -> Result<ExitCode> {
    let root = find_root(global.repo.as_deref())?;
    let repository = match open_for_writing(&root)? {
        Ok(Writable::Repository(repository)) => repository,
        Ok(Writable::Vaults) => {
            return Ok(usage(
                "`key replace` is for a version 2 repository. A version 1 vault's keys are changed with `fjord key add`, \
                 `fjord key remove` and `fjord rekey`",
            ))
        }
        Err(code) => return Ok(code),
    };
    let root = repository.root();
    let Some(old) = recipient_in(&repository) else {
        return Ok(usage("the repository is not encrypted, so it has no key"));
    };
    if crate::cmd::checkout::find(root, "")?.is_some() {
        return Ok(usage(
            "the repository is checked out. `fjord encrypt .` checks it back in first",
        ));
    }
    let git = Git::new(root);
    if !git.is_repository() {
        return Ok(usage(
            "`key replace` commits what it changes, and this is not a git repository",
        ));
    }
    if git.is_dirty()? {
        return Ok(usage(
            "commit your changes first (`fjord sync`): every file is rewritten, and the history is what they can be \
             restored from",
        ));
    }

    let path = match &global.identity {
        Some(path) if path.as_os_str() == "-" => {
            return Ok(usage(
                "the new identity has to be saved, and an identity read from stdin cannot be written to. Give its file \
                 with --identity <path>",
            ))
        }
        Some(path) => path.clone(),
        None => default_identity_path()?,
    };
    // A link to the file is followed, so that the file is what is rewritten.
    let path = std::fs::canonicalize(&path)
        .with_context(|| format!("could not find the identity at {}", path.display()))?;
    if let Some(inside) = enclosing_repository(&path) {
        return Ok(usage(format!(
            "{} is inside the Fjord repository at {}. An identity is never stored in a repository (spec §11.3)",
            path.display(),
            inside.display()
        )));
    }
    let text = crate::cmd::read_identity(&path)?;
    let identities = crypto::parse_identities(&text)
        .with_context(|| format!("{} is not a usable identity", path.display()))?;
    if !identities.holds(&old) {
        return Ok(usage(format!(
            "{} does not hold the repository's key, {old}",
            path.display()
        )));
    }
    if let Some(code) = crate::cmd::guard::ensure_nothing_in_the_clear(root)? {
        return Ok(code);
    }

    // Every file has to open, and to be in the history, before any is rewritten.
    let payloads: Vec<String> = repository
        .contents()
        .context("could not read the repository")?
        .into_iter()
        .filter(|content| content.is_payload)
        .map(|content| content.relative)
        .collect();
    let tracked = git.tracked_paths()?;
    for payload in &payloads {
        if !tracked.contains(payload) {
            return Ok(usage(format!(
                "{payload} is not in git's history, so it could not be restored. Commit it first"
            )));
        }
        let stored = std::fs::read(root.join(payload))
            .with_context(|| format!("could not read {payload}"))?;
        if repository
            .layout()
            .load(&stored, Some(&identities))
            .is_err()
        {
            return Ok(usage(format!(
                "{payload} does not open with your identity, so it could not be encrypted again. Nothing was changed"
            )));
        }
    }

    if !confirm(&old, payloads.len(), yes, global)? {
        println!("  nothing was changed");
        return Ok(ExitCode::Ok);
    }

    // The new key is saved first, above the old ones, which stay.
    let (new, text) = match interrupted(&text, &old) {
        Some(new) => (new, text),
        None => {
            let identity = crypto::generate_identity();
            let block = crypto::identity_file_contents(&identity, &scalar::now_rfc3339_utc());
            let text = Zeroizing::new(format!("{REPLACES}{old}\n{}\n{}", *block, *text));
            write_atomically(&path, text.as_bytes())
                .with_context(|| format!("could not write {}", path.display()))?;
            (identity.recipient, text)
        }
    };

    if let Err(error) = rewrite(&repository, &payloads, &text, &new) {
        git.restore_all().with_context(|| {
            format!("{error:#}, and the repository could not be restored: run `git checkout -- .`")
        })?;
        return Err(error.context(format!(
            "the repository was restored: it still has its old key. The new one is kept in {}, and running this again \
             uses it",
            path.display()
        )));
    }
    git.add_all_but_local_state()
        .and_then(|()| git.commit("Replace the repository's key"))
        .context("the key was replaced, but could not be committed. Review it with `git status`, then commit it")?;

    if !global.quiet {
        let style = Style::detect();
        println!(
            "  {} the repository's key  {}",
            style.good("replaced"),
            style.dim(&format!(
                "{} · committed",
                plural(payloads.len(), "file", "files")
            ))
        );
        println!("  {} {new}", style.dim("public key"));
        println!("  {} {}", style.dim("identity"), path.display());
        println!();
        println!("  Every other copy of your identity needs the new key. `fjord sync` pushes the change.");
        println!(
            "  {}",
            style.warning(
                "This revokes nothing: whatever was committed before still opens with the old key."
            )
        );
    }
    Ok(ExitCode::Ok)
}

/// The key a run that did not finish added for `old`: the file's first, marked as replacing it.
fn interrupted(text: &str, old: &str) -> Option<String> {
    let mark = format!("{REPLACES}{old}");
    if text.lines().next()?.trim() != mark {
        return None;
    }
    crypto::x25519_public_keys(text).into_iter().next()
}

/// Encrypt every payload to `new`, check each opens with it alone, and only then name it in `fjord.json`.
fn rewrite(repository: &Repository, payloads: &[String], text: &str, new: &str) -> Result<()> {
    let root = repository.root();
    let manifest_path = root.join(REPOSITORY_MANIFEST);
    let manifest = std::fs::read(&manifest_path).context("could not read fjord.json")?;
    let replaced = v2::plan_replace_key(&manifest, new).context("fjord.json cannot be changed")?;
    let parsed =
        Manifest::parse(replaced.as_bytes()).context("the new fjord.json cannot be read")?;
    let all: Identities = crypto::parse_identities(text).context("the identity cannot be used")?;
    let alone = crypto::identity_for(text, new).context("the new key cannot be used")?;
    let writer = Writer::new(&parsed, &alone).context("the repository cannot be written to")?;
    let layout = repository.layout();
    for payload in payloads {
        let at = root.join(payload);
        let stored = std::fs::read(&at).with_context(|| format!("could not read {payload}"))?;
        let loaded = layout
            .load(&stored, Some(&all))
            .with_context(|| format!("could not decrypt {payload}"))?;
        let leaf = payload.rsplit('/').next().unwrap_or(payload);
        let name = match &loaded.name {
            Some(name) => name.as_str(),
            None => leaf.strip_suffix(layout.suffix()).unwrap_or(leaf),
        };
        let sealed = writer
            .seal(name, &loaded.plaintext)
            .with_context(|| format!("could not encrypt {payload}"))?;
        let read_back = writer.layout().load(&sealed, Some(&alone));
        if !matches!(&read_back, Ok(read) if read.plaintext == loaded.plaintext) {
            anyhow::bail!("{payload} could not be read back after encrypting it");
        }
        write_atomically(&at, &sealed).with_context(|| format!("could not write {payload}"))?;
    }
    write_atomically(&manifest_path, replaced.as_bytes()).context("could not write fjord.json")
}

/// Ask first, saying what replacing a key does not do (spec §11.4 is a MUST).
fn confirm(old: &str, files: usize, yes: bool, global: &GlobalArgs) -> Result<bool> {
    let lines = [
        format!(
            "Replace the repository's key, {old}, and encrypt {} to the new one?",
            plural(files, "file", "files")
        ),
        "This revokes nothing: every version already committed stays readable with the old key, permanently.".to_string(),
        "Against a key somebody else has, only a new repository helps.".to_string(),
    ];
    if yes {
        // Told also when nobody is asked: replacing a key is where revocation would be inferred (spec §11.4).
        for line in &lines[1..] {
            eprintln!("  {line}");
        }
        return Ok(true);
    }
    if global.no_input || !std::io::stdin().is_terminal() {
        anyhow::bail!("this needs confirmation, and there is no one to ask. Pass --yes");
    }
    let mut stderr = std::io::stderr();
    for line in &lines {
        writeln!(stderr, "{line}")?;
    }
    write!(stderr, "Continue? [y/N]: ")?;
    stderr.flush()?;
    let mut line = String::new();
    if std::io::stdin().lock().read_line(&mut line)? == 0 {
        return Ok(false);
    }
    Ok(matches!(line.trim().to_lowercase().as_str(), "y" | "yes"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_first_key_marked_for_this_one_is_an_interrupted_run() {
        let new = crypto::generate_identity();
        let secret = new.secret.as_str();
        let marked = format!("{REPLACES}age1old\n{secret}\n");
        assert_eq!(interrupted(&marked, "age1old"), Some(new.recipient.clone()));
        assert_eq!(interrupted(&marked, "age1other"), None);
        assert_eq!(interrupted(&format!("{secret}\n"), "age1old"), None);
        assert_eq!(
            interrupted(&format!("# note\n{REPLACES}age1old\n{secret}\n"), "age1old"),
            None
        );
    }
}

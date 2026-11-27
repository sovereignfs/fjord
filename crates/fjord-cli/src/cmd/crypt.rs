// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `fjord encrypt` and `fjord decrypt`. Spec §6.
//!
//! The two commands are deliberately asymmetric, and invariant 1 is why.
//!
//! `encrypt` writes the payload beside the plaintext and then removes the
//! plaintext — it is the repair for a file that should never have been in
//! the clear inside an encrypted vault.
//!
//! `decrypt` writes to **stdout** by default, and refuses `--out` into an
//! encrypted vault. There is no invocation of either command that leaves
//! plaintext inside one.

use crate::cli::{DecryptArgs, EncryptArgs, ExitCode, GlobalArgs};
use crate::cmd::area::Area;
use crate::cmd::checkout::Purpose;
use crate::cmd::{
    ensure_writable, find_root, load_identities, open_for_writing, open_repository,
    read_only_reason, repo_relative, resolve_destination, usage, Sealer, Style, Writable,
};
use anyhow::{Context, Result};
use fjord_core::listing::FileKind;
use fjord_core::manifest::{EncryptionField, Manifest};
use fjord_core::repository::Repository;
use fjord_core::vault::{self, Vault};
use fjord_core::{crypto, scalar, store};
use std::io::Write;
use std::path::Path;

pub fn encrypt(args: &EncryptArgs, global: &GlobalArgs) -> Result<ExitCode> {
    let root = find_root(global.repo.as_deref())?;
    let relative = match repo_relative(&root, &args.path)? {
        Ok(relative) => relative,
        Err(message) => return Ok(usage(message)),
    };

    match open_for_writing(&root)? {
        Ok(Writable::Vaults) => {}
        Ok(Writable::Repository(repository)) => {
            return encrypt_in_repository(&repository, &relative, args, global)
        }
        Err(code) => return Ok(code),
    }

    // A vault's own directory means a checkout (spec §6.6), not one file.
    if let Some(vault) = crate::cmd::checkout::vault_named(&root, &relative)? {
        if args.permanent {
            if args.keep || args.dry_run || args.discard {
                return Ok(usage(
                    "--keep, --dry-run and --discard are for a checkout. --permanent makes the vault an \
                     encrypted one, for good",
                ));
            }
            return crate::cmd::convert::encrypt(
                &vault.directory,
                &crate::cmd::convert::Options {
                    recipients: &args.recipient,
                    yes: args.yes,
                    commit: args.commit,
                },
                global,
            );
        }
        if !args.recipient.is_empty() || args.commit {
            return Ok(usage(
                "--recipient and --commit go with --permanent, which makes a plaintext vault an \
                 encrypted one. Without it, `fjord encrypt <vault>` checks a decrypted vault back in",
            ));
        }
        return crate::cmd::checkout::encrypt(&root, &Area::vault(vault), args, None, global);
    }
    if args.permanent || !args.recipient.is_empty() || args.commit {
        return Ok(usage(
            "--permanent, --recipient and --commit apply to a vault: name its directory",
        ));
    }
    if args.dry_run || args.yes || args.discard {
        return Ok(usage(
            "--dry-run, --yes and --discard apply to a vault, checked in with \
             `fjord encrypt <vault>`",
        ));
    }

    let vault = match encrypted_vault(&root, &relative)? {
        Ok(vault) => vault,
        Err(code) => return Ok(code),
    };

    let suffix = vault.suffix();
    if relative.ends_with(&suffix) {
        return Ok(usage(format!("{relative} is already an encrypted payload")));
    }

    let destination = root.join(format!("{relative}{suffix}"));
    if destination.exists() {
        return Ok(usage(format!(
            "{relative}{suffix} already exists. Encrypting over it would make the \
             existing payload unrecoverable"
        )));
    }

    let recipients = crypto::parse_recipients(
        &vault
            .read_recipients()
            .context("could not read the recipients file")?,
    )
    .with_context(|| {
        format!(
            "the {} vault's recipients file is not usable",
            vault.directory
        )
    })?;

    if recipients.is_empty() {
        // §6.2: refuse rather than store plaintext.
        return Ok(usage(format!(
            "the {} vault has no recipients, so nothing can be encrypted to it. \
             Add one with `fjord key add`",
            vault.directory
        )));
    }

    let source = root.join(&relative);
    let plaintext = zeroize::Zeroizing::new(
        std::fs::read(&source).with_context(|| format!("could not read {relative}"))?,
    );
    let leaf = relative.rsplit('/').next().unwrap_or(&relative).to_string();
    let ciphertext = store::store(&vault, &leaf, &plaintext, Some(&recipients))
        .with_context(|| format!("could not encrypt {relative}"))?;
    std::fs::write(&destination, &ciphertext)
        .with_context(|| format!("could not write {relative}{suffix}"))?;

    // Read it back before removing the only plaintext copy. The header
    // parse costs nothing; the full round trip needs an identity, so it
    // happens when one is available and is reported when it is not.
    let written = std::fs::read(&destination)
        .with_context(|| format!("could not re-read {relative}{suffix}"))?;
    if !crypto::is_well_formed(&written) {
        let _ = std::fs::remove_file(&destination);
        anyhow::bail!(
            "the payload written for {relative} is not a well-formed age file; \
             the plaintext has been left untouched"
        );
    }

    let verified = match load_identities(global) {
        Ok(identities) => match store::load(&vault, &written, Some(&identities)) {
            Ok(recovered) => {
                let recovered = recovered.plaintext;
                // A direct comparison, not a hash: the buffers are both in
                // hand, so there is nothing a digest would add but a way to
                // be wrong.
                if recovered[..] != plaintext[..] {
                    let _ = std::fs::remove_file(&destination);
                    anyhow::bail!(
                        "the payload written for {relative} did not decrypt to the \
                         original bytes; the plaintext has been left untouched"
                    );
                }
                true
            }
            // Not an error: the identity simply is not among this vault's
            // recipients, which is normal on a shared vault.
            Err(_) => false,
        },
        Err(_) => false,
    };

    if !args.keep {
        std::fs::remove_file(&source)
            .with_context(|| format!("could not remove the plaintext {relative}"))?;
    }

    if !global.quiet {
        let style = Style::detect();
        println!(
            "  {} {relative}{suffix}  {}",
            style.good("encrypted"),
            style.dim(&format!(
                "to {} {}",
                recipients.len(),
                if recipients.len() == 1 {
                    "recipient"
                } else {
                    "recipients"
                }
            ))
        );
        if args.keep {
            println!();
            println!(
                "  {}",
                style.warning(&format!(
                    "{relative} is still in the clear inside an encrypted vault (E201)."
                ))
            );
        } else {
            println!("  {} {relative}", style.dim("removed"));
        }
        if !verified {
            println!();
            println!(
                "  {}",
                style.dim(
                    "Checked the payload's header only: no identity of yours is among \
                     this vault's recipients, so the round trip could not be confirmed."
                )
            );
        }
    }

    Ok(ExitCode::Ok)
}

pub fn decrypt(args: &DecryptArgs, global: &GlobalArgs) -> Result<ExitCode> {
    let root = find_root(global.repo.as_deref())?;
    let relative = match repo_relative(&root, &args.path)? {
        Ok(relative) => relative,
        Err(message) => return Ok(usage(message)),
    };

    if let Some(repository) = open_repository(&root)? {
        return decrypt_in_repository(&repository, &relative, args, global);
    }

    // A vault's own directory means a checkout (spec §6.6), not one file.
    if let Some(vault) = crate::cmd::checkout::vault_named(&root, &relative)? {
        if args.out.is_some() {
            return Ok(usage(
                "--out applies to a single file. A vault is decrypted in place, beside its \
                 payloads (spec §6.6)",
            ));
        }
        if args.permanent {
            return crate::cmd::convert::decrypt(
                &vault.directory,
                &crate::cmd::convert::Options {
                    recipients: &[],
                    yes: args.yes,
                    commit: args.commit,
                },
                global,
            );
        }
        if args.yes || args.commit {
            return Ok(usage(
                "--yes and --commit go with --permanent, which makes an encrypted vault a plaintext \
                 one. Without it, `fjord decrypt <vault>` only decrypts the vault for editing",
            ));
        }
        if let Some(code) = ensure_writable(&root)? {
            return Ok(code);
        }
        let area = Area::vault(vault);
        return crate::cmd::checkout::decrypt(&root, &area, Purpose::Editing, None, global);
    }
    if args.permanent || args.yes || args.commit {
        return Ok(usage(
            "--permanent, --yes and --commit apply to a vault: name its directory",
        ));
    }

    let vault = match encrypted_vault(&root, &relative)? {
        Ok(vault) => vault,
        Err(code) => return Ok(code),
    };

    let suffix = vault.suffix();
    if !relative.ends_with(&suffix) {
        return Ok(usage(format!(
            "{relative} is not an encrypted payload (it does not end in {suffix})"
        )));
    }

    // Invariant 1: there is no `--out` that writes plaintext into an
    // encrypted vault.
    if let Some(out) = &args.out {
        if let Some(problem) = plaintext_may_not_go_to(out)? {
            return Ok(usage(problem));
        }
    }

    let identities = load_identities(global)?;
    let ciphertext = std::fs::read(root.join(&relative))
        .with_context(|| format!("could not read {relative}"))?;
    let plaintext = store::load(&vault, &ciphertext, Some(&identities))
        .with_context(|| format!("could not decrypt {relative}"))?
        .plaintext;

    deliver(&plaintext, args.out.as_deref(), global)
}

/// Write decrypted bytes where they were asked for.
fn deliver(plaintext: &[u8], out: Option<&Path>, global: &GlobalArgs) -> Result<ExitCode> {
    match out {
        Some(out) => {
            std::fs::write(out, plaintext)
                .with_context(|| format!("could not write {}", out.display()))?;
            if !global.quiet {
                let style = Style::detect();
                println!("  {} {}", style.good("decrypted"), out.display());
            }
        }
        None => {
            // Binary-safe, and never a trailing newline of our own: the
            // bytes are the file's.
            let stdout = std::io::stdout();
            let mut stdout = stdout.lock();
            stdout
                .write_all(plaintext)
                .context("could not write the plaintext to stdout")?;
            stdout.flush().context("could not flush stdout")?;
        }
    }
    Ok(ExitCode::Ok)
}

// --- One file of a version 2 repository --------------------------------------

fn encrypt_in_repository(
    repository: &Repository,
    relative: &str,
    args: &EncryptArgs,
    global: &GlobalArgs,
) -> Result<ExitCode> {
    let root = repository.root();
    if relative.is_empty() {
        if args.permanent {
            if args.keep || args.dry_run || args.discard {
                return Ok(usage(
                    "--keep, --dry-run and --discard are for a checkout. --permanent makes the repository an encrypted \
                     one, for good",
                ));
            }
            return crate::cmd::convert::encrypt_repository(
                repository,
                &crate::cmd::convert::Options {
                    recipients: &args.recipient,
                    yes: args.yes,
                    commit: args.commit,
                },
                global,
            );
        }
        if !args.recipient.is_empty() || args.commit {
            return Ok(usage(
                "--recipient and --commit go with --permanent, which makes a plaintext repository an encrypted one. \
                 Without it, `fjord encrypt .` checks a decrypted repository back in",
            ));
        }
        let area = Area::Repository(Box::new(repository.clone()));
        return crate::cmd::checkout::encrypt(root, &area, args, None, global);
    }
    if args.permanent
        || !args.recipient.is_empty()
        || args.commit
        || args.dry_run
        || args.yes
        || args.discard
    {
        return Ok(usage(
            "--permanent, --recipient, --commit, --dry-run, --yes and --discard apply to the repository: `fjord encrypt .`",
        ));
    }
    if !repository.is_encrypted() {
        return Ok(usage("the repository is not encrypted"));
    }
    if root.join(relative).is_dir() {
        return Ok(usage(format!("{relative} is a directory. Name a file")));
    }
    match repository.classify(relative) {
        None => {
            return Ok(usage(format!(
                "{relative} is not encrypted: it is one of the files the repository keeps in the clear (spec §6.5), or no \
                 part of it"
            )))
        }
        Some(FileKind::Payload) => {
            return Ok(usage(format!("{relative} is already an encrypted payload")))
        }
        Some(_) => {}
    }
    let source = root.join(relative);
    if std::fs::symlink_metadata(&source)
        .with_context(|| format!("could not read {relative}"))?
        .is_symlink()
    {
        return Ok(usage(format!(
            "{relative} is a symbolic link, which is not encrypted"
        )));
    }
    if crate::cmd::checkout::find(root, "")?.is_some() {
        return Ok(usage(
            "the repository is checked out. `fjord encrypt .` checks it in, this file with the rest",
        ));
    }

    let identities = load_identities(global)?;
    let sealer = match Sealer::of(repository, Some(&identities)) {
        Ok(sealer) => sealer,
        Err(code) => return Ok(code),
    };
    let plaintext = zeroize::Zeroizing::new(
        std::fs::read(&source).with_context(|| format!("could not read {relative}"))?,
    );
    let layout = repository.layout();
    let (directory, leaf) = match relative.rsplit_once('/') {
        Some((directory, leaf)) => (format!("{directory}/"), leaf),
        None => (String::new(), relative),
    };
    // Where files are named by their ids (§7.2), a Doc's own, and a new one for any other file.
    let id =
        crate::cmd::checkout::document_id(relative, &plaintext).unwrap_or_else(scalar::new_ulid);
    let payload = format!("{directory}{}", layout.on_disk_name(leaf, Some(&id))?);
    let destination = root.join(&payload);
    if destination.exists() {
        return Ok(usage(format!(
            "{payload} already exists. Encrypting over it would make the existing payload unrecoverable"
        )));
    }
    let stored = sealer.seal(leaf, &plaintext)?;
    std::fs::write(&destination, &stored).with_context(|| format!("could not write {payload}"))?;

    // Read it back before removing the only plaintext copy. An encrypted repository is written only with an identity
    // that holds its recipient, so the round trip can always be made.
    let recovered = std::fs::read(&destination)
        .with_context(|| format!("could not re-read {payload}"))
        .and_then(|written| Ok(layout.load(&written, Some(&identities))?));
    if !matches!(&recovered, Ok(loaded) if loaded.plaintext[..] == plaintext[..]) {
        let _ = std::fs::remove_file(&destination);
        anyhow::bail!(
            "the payload written for {relative} did not decrypt to the original bytes; the plaintext has been left untouched"
        );
    }
    if !args.keep {
        std::fs::remove_file(&source)
            .with_context(|| format!("could not remove the plaintext {relative}"))?;
    }

    if !global.quiet {
        let style = Style::detect();
        println!("  {} {payload}", style.good("encrypted"));
        if args.keep {
            println!();
            println!(
                "  {}",
                style.warning(&format!(
                    "{relative} is still in the clear inside an encrypted repository (E201)."
                ))
            );
        } else {
            println!("  {} {relative}", style.dim("removed"));
        }
    }
    Ok(ExitCode::Ok)
}

fn decrypt_in_repository(
    repository: &Repository,
    relative: &str,
    args: &DecryptArgs,
    global: &GlobalArgs,
) -> Result<ExitCode> {
    if relative.is_empty() {
        if args.out.is_some() {
            return Ok(usage(
                "--out applies to a single file. A repository is decrypted in place, beside its payloads (spec §6.6)",
            ));
        }
        if args.permanent {
            return crate::cmd::convert::decrypt_repository(
                repository,
                &crate::cmd::convert::Options {
                    recipients: &[],
                    yes: args.yes,
                    commit: args.commit,
                },
                global,
            );
        }
        if args.yes || args.commit {
            return Ok(usage(
                "--yes and --commit go with --permanent, which makes an encrypted repository a plaintext one. Without it, \
                 `fjord decrypt .` only decrypts it for editing",
            ));
        }
        let area = Area::Repository(Box::new(repository.clone()));
        let root = repository.root();
        return crate::cmd::checkout::decrypt(root, &area, Purpose::Editing, None, global);
    }
    if args.permanent || args.yes || args.commit {
        return Ok(usage(
            "--permanent, --yes and --commit apply to the repository: `fjord decrypt . --permanent`",
        ));
    }
    if repository.root().join(relative).is_dir() {
        return Ok(usage(format!(
            "{relative} is a directory. A version 2 repository is decrypted as a whole, `fjord decrypt .`, or a file at a time"
        )));
    }
    if !relative.ends_with(repository.layout().suffix()) || repository.classify(relative).is_none()
    {
        return Ok(usage(format!(
            "{relative} is not an encrypted payload (it does not end in {})",
            repository.layout().suffix()
        )));
    }
    if let Some(out) = &args.out {
        if let Some(problem) = plaintext_may_not_go_to(out)? {
            return Ok(usage(problem));
        }
    }

    let identities = load_identities(global)?;
    let ciphertext = std::fs::read(repository.root().join(relative))
        .with_context(|| format!("could not read {relative}"))?;
    let plaintext = match repository.is_encrypted() {
        true => {
            repository
                .layout()
                .load(&ciphertext, Some(&identities))
                .with_context(|| format!("could not decrypt {relative}"))?
                .plaintext
        }
        // A payload left in a plaintext repository (E301): age alone says what it holds.
        false => crypto::decrypt(&ciphertext, &identities)
            .with_context(|| format!("could not decrypt {relative}"))?,
    };
    deliver(&plaintext, args.out.as_deref(), global)
}

/// The encrypted vault containing `relative`, or the usage error saying why
/// there is none.
fn encrypted_vault(root: &Path, relative: &str) -> Result<std::result::Result<Vault, ExitCode>> {
    let found =
        vault::containing(root, relative).context("could not read the repository's vaults")?;
    let vault = match found {
        Some(vault) => vault,
        None => return Ok(Err(usage(format!("{relative} is not inside a vault")))),
    };
    if !vault.is_encrypted() {
        return Ok(Err(usage(format!(
            "the {} vault is not encrypted",
            vault.directory
        ))));
    }
    Ok(Ok(vault))
}

/// Why writing plaintext to `out` would be wrong, if it would be. It may not land in an encrypted repository, this one
/// or another, in an encrypted version 1 vault (invariant 1), or in a repository this build does not write (§10.1).
fn plaintext_may_not_go_to(out: &Path) -> Result<Option<String>> {
    // Resolved through symlinked ancestors: comparing an unresolved path against a canonical root would let a
    // destination inside a repository look as though it were outside it.
    let destination = resolve_destination(out);
    for root in destination.ancestors().skip(1) {
        let Ok(bytes) = std::fs::read(root.join(fjord_core::REPOSITORY_MANIFEST)) else {
            continue;
        };
        let Ok(manifest) = Manifest::parse(&bytes) else {
            continue;
        };
        let newest = i64::from(fjord_core::NEWEST_READABLE_VERSION);
        match manifest.version() {
            Some(version) if version > newest => {
                return Ok(Some(format!(
                    "{} is inside a repository that is not written: {}",
                    out.display(),
                    read_only_reason(Some(version))
                )))
            }
            Some(version) if version == newest => {
                if !matches!(
                    manifest.encryption(),
                    EncryptionField::Absent | EncryptionField::Null
                ) {
                    return Ok(Some(format!(
                        "{} is inside the encrypted repository at {}. Decrypted content must never be written into one \
                         (spec §6.5) — write it outside the repository, or let it go to stdout",
                        out.display(),
                        root.display()
                    )));
                }
            }
            _ => {
                let Ok(inside) = destination.strip_prefix(root) else {
                    continue;
                };
                let relative = inside.to_string_lossy().replace('\\', "/");
                let vault = vault::containing(root, &relative)
                    .context("could not read the repository's vaults")?;
                if let Some(vault) = vault.filter(Vault::is_encrypted) {
                    return Ok(Some(format!(
                        "{} is inside the encrypted {} vault. Decrypted content must never be \
                         written into one (spec §6.5) — write it outside the repository, or let it \
                         go to stdout",
                        out.display(),
                        vault.directory
                    )));
                }
            }
        }
    }
    Ok(None)
}

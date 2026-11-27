// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The command surface.
//!
//! This file fixes the CLI's shape: every command, flag and default is
//! declared here and nowhere else. Implementations live in `cmd/`.
//!
//! Two rules bind every command:
//!
//! - **Interactive on a TTY, scriptable otherwise.** Check
//!   [`std::io::IsTerminal`]. With `--no-input`, a prompt is a usage error
//!   (exit 2), never a hang. Something running in CI must fail fast.
//! - **No secret in `argv`.** Identities arrive as a path or on stdin.
//!   `argv` is readable by every process on the machine and lands in shell
//!   history.

use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

#[derive(Debug, Parser)]
#[command(
    name = "fjord",
    version,
    about = "Keep your documents in a Git repository you control.",
    long_about = None,
    disable_help_subcommand = true
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,

    #[command(flatten)]
    pub global: GlobalArgs,
}

#[derive(Debug, Args)]
pub struct GlobalArgs {
    /// Repository root. Defaults to the nearest ancestor containing fjord.json.
    #[arg(long, short = 'C', global = true, value_name = "PATH")]
    pub repo: Option<PathBuf>,

    /// Path to the age identity file. Never pass a key itself as an argument.
    #[arg(long, global = true, env = "FJORD_IDENTITY", value_name = "PATH")]
    pub identity: Option<PathBuf>,

    /// Never prompt. A required prompt becomes a usage error.
    #[arg(long, global = true)]
    pub no_input: bool,

    /// Machine-readable output, where the command supports it.
    #[arg(long, global = true)]
    pub json: bool,

    /// Suppress informational output. Errors still print.
    #[arg(long, short, global = true)]
    pub quiet: bool,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Create a conforming repository.
    Init(InitArgs),

    /// Check the repository against the specification. Mutates nothing.
    Verify(VerifyArgs),

    /// Decrypt a document, open $EDITOR, re-encrypt on change.
    Open(OpenArgs),

    /// Encrypt a file, check a decrypted repository or vault back in, or (--permanent) encrypt a plaintext one for good.
    Encrypt(EncryptArgs),

    /// Decrypt a file to stdout, check an encrypted repository or vault out to edit, or (--permanent) make it plaintext.
    Decrypt(DecryptArgs),

    /// Create a Fjord Doc with valid frontmatter.
    New(NewArgs),

    /// List Docs and vault files.
    Ls(LsArgs),

    /// Search document contents.
    Grep(GrepArgs),

    /// Repository health and sync state.
    Status,

    /// Pull, resolve conflicts, push.
    Sync(SyncArgs),

    /// Manage age identities and recipients.
    #[command(subcommand)]
    Key(KeyCommand),

    /// Re-encrypt a vault to its current recipient list.
    Rekey(RekeyArgs),

    /// Decrypt a vault into a plain directory.
    Export(ExportArgs),

    /// Bring a directory of files into a vault as Docs.
    Import(ImportArgs),

    /// Manage vaults.
    #[command(subcommand)]
    Vault(VaultCommand),
}

#[derive(Debug, Args)]
pub struct InitArgs {
    /// Directory to create. Defaults to the current directory.
    pub path: Option<PathBuf>,

    /// Repository display name. Defaults to the directory name.
    #[arg(long)]
    pub name: Option<String>,

    /// Encrypt the repository, to the key of your identity (`--identity`, or the default one, made now
    /// if there is none). A journal is encrypted without it; a drive is plaintext without it. Not for a
    /// site, which is never encrypted.
    #[arg(long, conflicts_with = "no_encrypt")]
    pub encrypt: bool,

    /// Keep the repository plaintext: for a journal, which is encrypted unless this is given.
    #[arg(long)]
    pub no_encrypt: bool,

    /// What the repository is for (spec §3.1): a drive of files and folders, a journal of dated
    /// entries, or the content of a static site. Defaults to a drive.
    #[arg(long, value_name = "KIND", value_parser = ["drive", "journal", "ssg"])]
    pub kind: Option<String>,

    /// The site's engine, for `--kind ssg`. Asked for on a terminal; required with `--no-input`.
    #[arg(long, value_name = "ENGINE", value_parser = ["astro", "jekyll"])]
    pub engine: Option<String>,

    /// Make a Fjord repository of a directory that already has files (RFC 0002).
    ///
    /// Writes over nothing: `fjord.json`, and lines appended to `.gitattributes` (and `.gitignore`, where
    /// the repository is encrypted), are all it adds. It commits only those files.
    #[arg(long)]
    pub adopt: bool,

    /// With `--adopt`: the folder that holds the content (`src/content`), at any depth. A site's is found
    /// from its engine's files if this is left out; otherwise the whole directory is the content.
    #[arg(long, value_name = "DIR")]
    pub content: Option<String>,

    /// Version 1 made vaults; a version 2 repository has none.
    #[arg(long, hide = true, value_name = "DIR")]
    pub vault: Vec<String>,

    /// With `--adopt`: encrypt a directory that already has files. The files are in the clear until
    /// `fjord encrypt .` checks them in (spec §6.6), nothing can be committed meanwhile, and git's
    /// history keeps every version already committed.
    #[arg(long, conflicts_with = "no_encrypt")]
    pub encrypt_existing: bool,

    /// Skip `git init` and the first commit.
    #[arg(long)]
    pub no_git: bool,
}

#[derive(Debug, Args)]
pub struct VerifyArgs {
    /// Check one vault only.
    #[arg(long, value_name = "NAME")]
    pub vault: Option<String>,

    /// Repair fjord.json where it disagrees with the disk: list a vault that
    /// is there, drop one that is not. Never touches document content, never
    /// moves a file, never resolves a case collision or a duplicate id.
    #[arg(long)]
    pub fix: bool,

    /// Treat warnings as errors.
    #[arg(long)]
    pub strict: bool,
}

#[derive(Debug, Args)]
pub struct OpenArgs {
    /// Document to edit, relative to the repository root.
    pub path: PathBuf,

    /// Editor command. Overrides $VISUAL and $EDITOR.
    #[arg(long, value_name = "CMD")]
    pub editor: Option<String>,

    /// Commit after a successful edit.
    #[arg(long)]
    pub commit: bool,
}

#[derive(Debug, Args)]
pub struct EncryptArgs {
    /// File to encrypt, inside an encrypted repository or vault; or what to
    /// check back in after `fjord decrypt`: `.` for a version 2 repository, a
    /// vault's directory in version 1.
    pub path: PathBuf,

    /// Keep the plaintext after encrypting.
    ///
    /// Leaves the file in the clear inside an encrypted vault, which
    /// `fjord verify` reports as E201. Only useful while checking what
    /// happened. Not available for a vault.
    #[arg(long)]
    pub keep: bool,

    /// Vault only: say what would be re-encrypted, added and removed, and
    /// change nothing.
    #[arg(long)]
    pub dry_run: bool,

    /// Vault only: do not ask before removing the payloads of documents that
    /// were deleted while the vault was decrypted.
    #[arg(long, short = 'y')]
    pub yes: bool,

    /// Vault only: throw the decrypted copies away without saving them, and
    /// end the checkout.
    #[arg(long)]
    pub discard: bool,

    /// Vault only: make a *plaintext* vault an encrypted one, for good (RFC 0003).
    ///
    /// Encrypts every file, proves each opens to what it was made from, and only then removes the plain ones. Anything already
    /// committed stays in the history in the clear. Without this, `fjord encrypt <vault>` checks a decrypted vault back in.
    #[arg(long)]
    pub permanent: bool,

    /// With --permanent: an age public key to encrypt to. Repeat for several. Without one, your identity's own.
    ///
    /// A *public* key (`age1…`), never an identity.
    #[arg(long, value_name = "KEY")]
    pub recipient: Vec<String>,

    /// With --permanent: commit the vault, and only the vault, when it is done.
    #[arg(long)]
    pub commit: bool,
}

#[derive(Debug, Args)]
pub struct DecryptArgs {
    /// Encrypted file to read; or what to decrypt in place (a checkout, spec
    /// §6.6): `.` for a version 2 repository, a vault's directory in version
    /// 1. A checkout is ended by `fjord encrypt` with the same path.
    pub path: PathBuf,

    /// Write the plaintext here instead of to stdout.
    ///
    /// Refused if it would land inside an encrypted repository or vault:
    /// decrypted content must never be written into one.
    #[arg(long, short, value_name = "PATH")]
    pub out: Option<PathBuf>,

    /// Vault only: make an *encrypted* vault a plaintext one, for good (RFC 0003).
    ///
    /// Not a checkout: the vault stops being encrypted, its encrypted files are removed, and its files are readable by anyone who
    /// can read the repository, and stay so in the history once committed. Without this, `fjord decrypt <vault>` only decrypts
    /// it for editing, and `fjord encrypt <vault>` puts it back.
    #[arg(long)]
    pub permanent: bool,

    /// With --permanent: do not ask first.
    #[arg(long, short = 'y')]
    pub yes: bool,

    /// With --permanent: commit the vault, and only the vault, when it is done.
    #[arg(long)]
    pub commit: bool,
}

#[derive(Debug, Args)]
pub struct NewArgs {
    /// Path for the new document, relative to the repository root. In a journal or a site it may be left out:
    /// the new entry or post is then dated now and filed as the kind files it (spec §3.1, §8.1).
    pub path: Option<PathBuf>,

    /// The entry's `date`, RFC 3339 with an offset, for a journal entry made with no path. Defaults
    /// to now, at this machine's offset.
    #[arg(long, value_name = "DATE")]
    pub date: Option<String>,

    /// For a post made in a site with no path: make it a draft (Astro: `draft: true`; Jekyll: in `_drafts`), not for the site yet.
    #[arg(long)]
    pub draft: bool,

    /// Title. Defaults to the file stem.
    #[arg(long)]
    pub title: Option<String>,

    /// Create the file without opening an editor.
    #[arg(long)]
    pub no_edit: bool,
}

#[derive(Debug, Args)]
pub struct LsArgs {
    /// Directory to list. Defaults to the repository root.
    pub path: Option<PathBuf>,

    /// Show id, size and modification time.
    #[arg(long, short)]
    pub long: bool,

    /// Recurse into subdirectories.
    #[arg(long, short = 'R')]
    pub recursive: bool,
}

#[derive(Debug, Args)]
pub struct GrepArgs {
    /// Pattern to search for.
    pub pattern: String,

    /// Restrict the search to this path.
    pub path: Option<PathBuf>,

    /// Case-insensitive.
    #[arg(long, short)]
    pub ignore_case: bool,
}

#[derive(Debug, Args)]
pub struct SyncArgs {
    /// Pull and merge without pushing.
    #[arg(long)]
    pub no_push: bool,

    /// Commit message for local changes.
    #[arg(long, short, value_name = "TEXT")]
    pub message: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum KeyCommand {
    /// Generate an identity. Written outside the repository, shown once.
    New {
        /// Where to write it. Defaults to $FJORD_CONFIG_DIR/identity.txt.
        #[arg(long, value_name = "PATH")]
        out: Option<PathBuf>,
    },

    /// Show your public key, and whether it is the repository's. Never the secret.
    Show,

    /// Replace a version 2 repository's key: a new identity, every file encrypted to it, in one commit.
    ///
    /// This revokes nothing. Every version already committed stays readable with the old key, permanently. The new
    /// identity is added to your identity file, above the old one, which the history still needs.
    Replace {
        /// Do not ask first.
        #[arg(long, short = 'y')]
        yes: bool,
    },

    /// Add a recipient to a vault.
    ///
    /// This does not grant access to files written earlier: age encrypts to
    /// the recipients present at write time. Run `fjord rekey` afterwards if
    /// the new key must read existing documents.
    Add {
        /// age recipient, e.g. age1… or an ssh-ed25519 public key.
        recipient: String,

        #[arg(long, value_name = "NAME")]
        vault: String,
    },

    /// List a vault's recipients.
    List {
        #[arg(long, value_name = "NAME")]
        vault: Option<String>,
    },

    /// Remove a recipient from a vault.
    ///
    /// This revokes nothing. Every version already committed stays readable
    /// by that key, permanently. The command says so before acting.
    Remove {
        recipient: String,

        #[arg(long, value_name = "NAME")]
        vault: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum VaultCommand {
    /// Create a vault.
    Add {
        name: String,

        /// Encrypt it with age.
        #[arg(long)]
        encrypted: bool,

        /// Name files by ULID instead of by title. Requires --encrypted.
        #[arg(long)]
        id_naming: bool,

        /// An age public key to register as a recipient, so the vault is
        /// writable immediately. Repeat for several. Requires --encrypted.
        ///
        /// A *public* key (`age1…`), never an identity: a secret key given
        /// here would be in your shell history.
        #[arg(long, value_name = "KEY")]
        recipient: Vec<String>,

        /// Commit the new vault, and only the new vault.
        ///
        /// Commits the vault's files and its entry in fjord.json, and leaves
        /// anything else you have staged or changed exactly as it was.
        #[arg(long)]
        commit: bool,
    },

    /// List vaults.
    List,
}

#[derive(Debug, Args)]
pub struct RekeyArgs {
    /// Vault to re-encrypt.
    pub vault: String,

    /// Skip the confirmation prompt. Rewrites the whole vault in one commit.
    #[arg(long)]
    pub yes: bool,
}

#[derive(Debug, Args)]
pub struct ExportArgs {
    pub vault: String,
    pub dir: PathBuf,
}

#[derive(Debug, Args)]
pub struct ImportArgs {
    pub dir: PathBuf,
    pub vault: String,
}

/// Process exit codes. See README § Exit codes.
#[derive(Debug, Clone, Copy)]
#[repr(i32)]
pub enum ExitCode {
    /// Success, or the repository conforms.
    Ok = 0,
    /// Problems found — a non-conforming repository, or an unresolved merge.
    Problems = 1,
    /// Usage error, including a prompt required under `--no-input`.
    Usage = 2,
    /// IO or git failure.
    Io = 3,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    /// Catches conflicting flags and malformed help text at test time rather
    /// than at a user's first invocation.
    #[test]
    fn cli_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn identity_is_never_a_positional_secret() {
        // A key must arrive by path or stdin, never in argv. If this ever
        // parses, someone has added a flag that takes key material directly.
        let parsed = Cli::try_parse_from(["fjord", "verify", "--identity", "/tmp/id.txt"]);
        assert!(parsed.is_ok());
        assert!(Cli::try_parse_from(["fjord", "verify", "--key", "AGE-SECRET-KEY-1"]).is_err());
    }
}

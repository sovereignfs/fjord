// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `fjord sync` — pull, resolve, push. Spec §9.1.
//!
//! This cannot be `git pull`, and the reason is worth stating precisely:
//! Git cannot merge ciphertext, and §9.1 says clients MUST NOT ask it to. A
//! textual three-way merge of two age payloads produces a file that is
//! neither side and decrypts to nothing.
//!
//! So `.gitattributes` sets `*.age -merge` (§9), which makes Git stop at a
//! conflicting payload instead of mangling it, and this command resolves it
//! the way §9.1 requires: **decrypt both sides and their merge base, merge
//! the plaintext, re-encrypt the result.** Plaintext vaults take the same
//! path, as §9.1 recommends, so there is one implementation to get right
//! rather than two.
//!
//! # When a merge cannot complete
//!
//! Invariant 5 and §9.1: **neither side is ever discarded.** One is kept in
//! place and the other written alongside it as a new Doc with a fresh `id`
//! — the spec's own remedy, and the fresh id is not cosmetic, since two
//! files sharing one id would resolve a conflict by creating an `E401`.
//!
//! A conflict means the command exits 1 and does **not** push: spreading a
//! half-resolved state to everyone else is not an improvement.

use crate::cli::{ExitCode, GlobalArgs, SyncArgs};
use crate::cmd::{find_root, open_for_writing, plural, Sealer, Style, Writable};
use crate::git::{Git, MergeOutcome};
use anyhow::{Context, Result};
use fjord_core::crypto::Identities;
use fjord_core::repository::Repository;
use fjord_core::store::{Layout, Loaded};
use fjord_core::vault::{self, Vault};
use fjord_core::{crypto, doc, merge, scaffold, scalar, store};
use std::io::Write;
use std::path::Path;
use zeroize::Zeroizing;

pub fn run(args: &SyncArgs, global: &GlobalArgs) -> Result<ExitCode> {
    let root = find_root(global.repo.as_deref())?;
    let repository = match open_for_writing(&root)? {
        Ok(Writable::Repository(repository)) => Some(repository),
        Ok(Writable::Vaults) => None,
        Err(code) => return Ok(code),
    };

    let git = Git::new(&root);
    if !git.is_repository() {
        anyhow::bail!(
            "{} is not a git repository, so there is nothing to sync with. \
             `fjord init` creates one",
            root.display()
        );
    }

    // A merge left unfinished, by a sync that was interrupted or by hand. A commit made now would record whatever is on
    // disk for a conflicted file, which is one side of it, and drop the other. Invariant 5.
    if git.merge_in_progress() || !git.unmerged_paths()?.is_empty() {
        return Ok(crate::cmd::usage(
            "a merge is unfinished here, so a commit now could keep one side of a conflict and drop the other. Finish it \
             (`git status` shows what is left), or undo it with `git merge --abort`, then run `fjord sync` again. Nothing \
             was changed",
        ));
    }

    // §9: without this, git merges two armoured payloads as text and writes one that opens to nothing.
    if repository.as_deref().is_some_and(Repository::is_encrypted) {
        let attributes = std::fs::read_to_string(root.join(".gitattributes")).ok();
        if scaffold::merge_guard_added(attributes.as_deref()).is_some() {
            return Ok(crate::cmd::usage(format!(
                ".gitattributes does not keep git from merging encrypted files. Add the line `{}` to it, then run \
                 `fjord sync` again. Nothing was changed",
                scaffold::MERGE_GUARD
            )));
        }
    }

    // Before anything is staged: `sync` commits the whole working tree, and
    // a vault with plaintext in it, or without the guard that keeps plaintext
    // out of a commit, is not something to commit blind. Spec §6.5.
    if let Some(code) = crate::cmd::guard::ensure_nothing_in_the_clear(&root)? {
        return Ok(code);
    }

    let style = Style::detect();
    let mut committed_locally = false;

    // Local work first: a merge into a dirty tree is refused by git, and
    // committing is what the user meant by "sync" anyway.
    if git
        .is_dirty()
        .context("could not read the repository's status")?
    {
        git.add_all()?;
        let message = match &args.message {
            Some(message) => message.clone(),
            None => "Sync local changes".to_string(),
        };
        git.commit(&message)?;
        committed_locally = true;
        if !global.quiet {
            println!("  {} {message}", style.dim("committed"));
        }
    }

    // What to sync against. A configured upstream is the normal case; a
    // repository where `git remote add` has been run but nothing pushed
    // yet has none, and reporting "no remote" there would be true,
    // unhelpful, and indistinguishable from having no remote at all.
    let tracking = match resolve_tracking(&git) {
        Ok(tracking) => tracking,
        Err(message) => return Ok(crate::cmd::usage(message)),
    };
    let upstream = tracking.reference.clone();
    let before = git.head()?;
    let mut conflicts = Vec::new();
    let mut resolved = Vec::new();

    if let Some(upstream) = &upstream {
        git.fetch().context("could not fetch from the remote")?;

        if !git.ref_exists(upstream) {
            // The remote exists but carries nothing on this branch yet,
            // which is the state of a repository created before its remote.
            return finish_without_pulling(&git, &tracking, args, global, &style);
        }

        let paths = match git.merge_no_commit(upstream)? {
            MergeOutcome::Conflicted(paths) => paths,
            MergeOutcome::Clean | MergeOutcome::UpToDate => Vec::new(),
        };
        // A fast-forward, or nothing to pull, leaves no merge to finish.
        if git.merge_in_progress() {
            let finished = match &repository {
                Some(_) => crate::cmd::sync_repository::finish(&root, &git, &paths, global),
                None => finish_vaults(&root, &git, &paths, global),
            };
            // Never left half done: the next sync would commit what this one left.
            let abort = |why: &str| {
                git.merge_abort()
                    .with_context(|| format!("{why}, and the merge could not be undone"))
            };
            match finished {
                Ok(Merged::Committed(outcomes)) => {
                    for (path, outcome) in outcomes {
                        match &outcome {
                            Outcome::BothKept { .. } => conflicts.push((path, outcome)),
                            _ => resolved.push((path, outcome)),
                        }
                    }
                }
                Ok(Merged::Refused(code)) => {
                    abort("the merge was refused")?;
                    eprintln!(
                        "  The merge was undone: your files are as you committed them, theirs are on the remote, and \
                         nothing was pushed."
                    );
                    return Ok(code);
                }
                Err(error) => {
                    abort(&format!("{error:#}"))?;
                    return Err(error.context(
                        "the merge could not be finished. It was undone: your files are as you committed them, theirs \
                         are on the remote, and nothing was pushed",
                    ));
                }
            }
        }
    }

    let pulled = git.count(&format!("{before}..HEAD"));

    if !global.quiet {
        report(&style, &upstream, pulled, &resolved, &conflicts);
    }

    // A conflict is not pushed: everyone else inherits the unresolved state
    // otherwise, and they cannot resolve it for you.
    if !conflicts.is_empty() {
        if !global.quiet {
            println!();
            println!(
                "  {} nothing was pushed. Resolve the documents above, then run \
                 `fjord sync` again.",
                style.warning("held back:")
            );
        }
        return Ok(ExitCode::Problems);
    }

    if args.no_push {
        return Ok(ExitCode::Ok);
    }

    push(&git, &tracking, committed_locally, global, &style)?;
    Ok(ExitCode::Ok)
}

/// How a merge ended.
pub(crate) enum Merged {
    Committed(Vec<(String, Outcome)>),
    /// It must not be committed; the reason has been said.
    Refused(ExitCode),
}

/// Resolve what git would not merge in a version 1 repository, vault by vault, and commit the merge.
fn finish_vaults(root: &Path, git: &Git, paths: &[String], global: &GlobalArgs) -> Result<Merged> {
    let identities = match paths.is_empty() {
        true => None,
        false => crate::cmd::load_identities(global).ok(),
    };
    let mut outcomes = Vec::new();
    for path in paths {
        let vault = vault::containing(root, path).context("could not read the vault")?;
        let codec = match &vault {
            Some(vault) => Codec::Vault {
                vault,
                identities: identities.as_ref(),
            },
            None => Codec::Plain,
        };
        let outcome = resolve(root, git, path, &codec)
            .with_context(|| format!("could not resolve {path}"))?;
        outcomes.push((path.clone(), outcome));
    }
    let unresolved = outcomes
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
    Ok(Merged::Committed(outcomes))
}

/// Where this repository syncs to.
#[derive(Debug, Clone)]
struct Tracking {
    /// The ref to merge from, if there is one.
    reference: Option<String>,
    /// The remote and branch to push to when no upstream is configured yet.
    first_push: Option<(String, String)>,
}

/// Work out what to sync against.
///
/// A configured upstream wins. Failing that, a single remote and the
/// current branch imply one: `fjord sync` straight after
/// `git remote add origin …` should do what the user plainly meant, and
/// set the upstream on the way so the next one is unambiguous.
fn resolve_tracking(git: &Git) -> std::result::Result<Tracking, String> {
    if let Some(reference) = git.upstream() {
        return Ok(Tracking {
            reference: Some(reference),
            first_push: None,
        });
    }

    let remotes = git.remotes();
    let branch = git.current_branch().ok().flatten();

    match (remotes.len(), branch) {
        (0, _) | (_, None) => Ok(Tracking {
            reference: None,
            first_push: None,
        }),
        (1, Some(branch)) => {
            let remote = remotes[0].clone();
            Ok(Tracking {
                reference: Some(format!("{remote}/{branch}")),
                first_push: Some((remote, branch)),
            })
        }
        (_, Some(branch)) => Err(format!(
            "this repository has {} remotes ({}) and no upstream branch, so there is no \
             one place to sync with. Choose one with `git push -u <remote> {branch}`",
            remotes.len(),
            remotes.join(", ")
        )),
    }
}

/// Push, and report what happened.
fn push(
    git: &Git,
    tracking: &Tracking,
    committed_locally: bool,
    global: &GlobalArgs,
    style: &Style,
) -> Result<()> {
    match (&tracking.reference, &tracking.first_push) {
        (None, _) => {
            if !global.quiet {
                println!(
                    "  {}",
                    style.dim("no remote configured, so nothing was pushed")
                );
            }
        }
        // A first push, which also establishes the upstream.
        (Some(_), Some((remote, branch))) => {
            git.push_set_upstream(remote, branch)?;
            if !global.quiet {
                println!(
                    "  {} to {remote}/{branch} {}",
                    style.good("↑ pushed"),
                    style.dim("(now tracked)")
                );
            }
        }
        (Some(upstream), None) => {
            let ahead = git.count(&format!("{upstream}..HEAD"));
            if ahead == 0 {
                if !global.quiet && !committed_locally {
                    println!("  {}", style.dim("nothing to push"));
                }
            } else {
                git.push()?;
                if !global.quiet {
                    println!(
                        "  {} {}",
                        style.good("↑ pushed"),
                        plural(ahead, "commit", "commits")
                    );
                }
            }
        }
    }
    Ok(())
}

/// The remote carries nothing on this branch yet: nothing to merge, only
/// something to push.
fn finish_without_pulling(
    git: &Git,
    tracking: &Tracking,
    args: &SyncArgs,
    global: &GlobalArgs,
    style: &Style,
) -> Result<ExitCode> {
    if !global.quiet {
        println!(
            "  {}",
            style.dim("the remote has nothing on this branch yet")
        );
    }
    if args.no_push {
        return Ok(ExitCode::Ok);
    }
    push(git, tracking, true, global, style)?;
    Ok(ExitCode::Ok)
}

/// What became of one path of a merge.
#[derive(Debug)]
pub(crate) enum Outcome {
    /// Merged by decrypting both sides and their base.
    Merged,
    /// Unmergeable. Both versions survive on disk. Invariant 5, §9.1.
    BothKept { alongside: String, reason: String },
    /// One side deleted the file and the other changed it. Content cannot
    /// be discarded, so the surviving version stays.
    KeptSurvivor { which: &'static str },
    /// Both sides deleted it, so there is nothing to preserve.
    AcceptedDeletion,
    /// Encrypted again to the repository's new key.
    Resealed,
}

pub(crate) fn resolve(root: &Path, git: &Git, path: &str, codec: &Codec<'_>) -> Result<Outcome> {
    let base = git.stage(1, path);
    let ours = git.stage(2, path);
    let theirs = git.stage(3, path);

    match (ours, theirs) {
        // Deleted on both sides: no version to preserve.
        (None, None) => {
            git.remove_path(path)?;
            Ok(Outcome::AcceptedDeletion)
        }
        // Delete/modify. A deletion cannot be "kept" as a file, so keeping
        // the surviving content is the only reading of invariant 5 that
        // preserves anything at all.
        (Some(ours), None) => {
            std::fs::write(root.join(path), &ours)
                .with_context(|| format!("could not write {path}"))?;
            git.add_path(path)?;
            Ok(Outcome::KeptSurvivor { which: "ours" })
        }
        (None, Some(theirs)) => {
            std::fs::write(root.join(path), &theirs)
                .with_context(|| format!("could not write {path}"))?;
            git.add_path(path)?;
            Ok(Outcome::KeptSurvivor { which: "theirs" })
        }
        (Some(ours), Some(theirs)) => merge_both(root, git, path, base, &ours, &theirs, codec),
    }
}

/// How a conflicted file is opened and written back.
pub(crate) enum Codec<'a> {
    /// As it is: a plaintext file, or one the format keeps in the clear.
    Plain,
    /// As a version 1 vault lays documents down (Appendix A.3).
    Vault {
        vault: &'a Vault,
        identities: Option<&'a Identities>,
    },
    /// A payload of an encrypted version 2 repository, written to its recipient (§6.2). No sealer: none of the
    /// identities holds it, and nothing is written.
    Payload {
        layout: Layout,
        sealer: Option<&'a Sealer>,
        identities: Option<&'a Identities>,
    },
}

impl Codec<'_> {
    /// The document inside `stored`, and its name where a container carries one; `None` when it cannot be opened.
    fn open(&self, stored: &[u8]) -> Option<Loaded> {
        match self {
            Codec::Plain => Some(Loaded {
                name: None,
                plaintext: Zeroizing::new(stored.to_vec()),
            }),
            Codec::Vault { vault, identities } => store::load(vault, stored, *identities).ok(),
            Codec::Payload {
                layout, identities, ..
            } => layout.load(stored, *identities).ok(),
        }
    }

    /// Whether a merged document could be written back at all.
    fn writes(&self) -> bool {
        !matches!(self, Codec::Payload { sealer: None, .. })
    }

    /// The bytes that go on disk for a document named `name`.
    fn seal(&self, name: &str, plaintext: &[u8]) -> Result<Vec<u8>> {
        match self {
            Codec::Vault { vault, .. } if vault.is_encrypted() => {
                let recipients = crypto::parse_recipients(
                    &vault
                        .read_recipients()
                        .context("could not read the recipients file")?,
                )?;
                store::store(vault, name, plaintext, Some(&recipients))
                    .context("could not re-encrypt the document")
            }
            Codec::Payload { sealer, .. } => sealer
                .context("none of your identities has the repository's key")?
                .seal(name, plaintext),
            _ => Ok(plaintext.to_vec()),
        }
    }

    /// Whether files here are named by their documents' ids (§7.2).
    fn by_id(&self) -> bool {
        match self {
            Codec::Plain => false,
            Codec::Vault { vault, .. } => store::names_by_id(vault),
            Codec::Payload { layout, .. } => layout.names_by_id(),
        }
    }

    fn suffix(&self) -> String {
        match self {
            Codec::Plain => String::new(),
            Codec::Vault { vault, .. } if vault.is_encrypted() => vault.suffix(),
            Codec::Vault { .. } => String::new(),
            Codec::Payload { layout, .. } => layout.suffix().to_string(),
        }
    }
}

/// Text that can be merged line by line. `git merge-file` refuses a file with a NUL byte, valid UTF-8 or not.
fn is_text(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_ok() && !bytes.contains(&0)
}

/// The name a merged document keeps in its container: the one side that renamed it decides. `None` when both did, apart.
#[allow(clippy::option_option)]
fn merged_name<'a>(
    base: Option<&'a str>,
    ours: Option<&'a str>,
    theirs: Option<&'a str>,
) -> Option<Option<&'a str>> {
    if ours == theirs || theirs == base {
        Some(ours)
    } else if ours == base {
        Some(theirs)
    } else {
        None
    }
}

fn merge_both(
    root: &Path,
    git: &Git,
    path: &str,
    base: Option<Vec<u8>>,
    ours: &[u8],
    theirs: &[u8],
    codec: &Codec<'_>,
) -> Result<Outcome> {
    let keep = |reason: &str| keep_both(root, git, path, ours, theirs, codec, reason);
    if !codec.writes() {
        return keep("none of your identities has the repository's key, so a merged version could not be written");
    }

    // Open all three sides. §9.1 is explicit that the base is part of
    // this: without it a three-way merge degrades to a two-way one, which
    // reports a conflict for every line either side touched.
    let ours_open = codec.open(ours);
    let theirs_open = codec.open(theirs);
    let base_open = match &base {
        Some(base) => codec.open(base),
        // A file added on both sides has no base. An empty one is correct:
        // every line is then an addition from both sides.
        None => Some(Loaded {
            name: None,
            plaintext: Zeroizing::new(Vec::new()),
        }),
    };
    let (Some(ours_open), Some(theirs_open), Some(base_open)) = (ours_open, theirs_open, base_open)
    else {
        return keep(
            "no identity of yours decrypts this document, or what is inside it cannot be read",
        );
    };

    // `git merge-file` merges text. A PDF or a spreadsheet has no lines to
    // merge, and pretending otherwise would corrupt it.
    let sides = [&ours_open, &theirs_open, &base_open];
    if !sides.iter().all(|side| is_text(&side.plaintext)) {
        return keep("not a text document, so there are no lines to merge");
    }
    let Some(name) = merged_name(
        base_open.name.as_deref(),
        ours_open.name.as_deref(),
        theirs_open.name.as_deref(),
    ) else {
        return keep("both sides renamed it, each differently");
    };

    // Plaintext lives outside the repository, as everywhere else.
    let workspace = tempfile::tempdir().context("could not create a merge workspace")?;
    let ours_file = workspace.path().join("ours");
    let base_file = workspace.path().join("base");
    let theirs_file = workspace.path().join("theirs");
    write_private(&ours_file, &ours_open.plaintext)?;
    write_private(&base_file, &base_open.plaintext)?;
    write_private(&theirs_file, &theirs_open.plaintext)?;

    let clean = git.merge_file(&ours_file, &base_file, &theirs_file)?;
    if !clean {
        return keep("both sides changed the same lines");
    }

    // `merge-file` wrote the result into the `ours` file.
    let merged =
        Zeroizing::new(std::fs::read(&ours_file).context("could not read the merged document")?);
    // Without a container the name is the file's own, and nothing reads this.
    let name = name.unwrap_or_else(|| leaf(path));
    let bytes = codec.seal(name, &merged)?;

    std::fs::write(root.join(path), &bytes).with_context(|| format!("could not write {path}"))?;
    git.add_path(path)?;
    Ok(Outcome::Merged)
}

fn leaf(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Keep ours in place and write theirs alongside it. Spec §9.1,
/// invariant 5.
fn keep_both(
    root: &Path,
    git: &Git,
    path: &str,
    ours: &[u8],
    theirs: &[u8],
    codec: &Codec<'_>,
    reason: &str,
) -> Result<Outcome> {
    // Ours goes back exactly as it was: the merge attempt must leave no
    // trace on the version that was already here.
    std::fs::write(root.join(path), ours).with_context(|| format!("could not restore {path}"))?;
    git.add_path(path)?;

    let id = scalar::new_ulid();
    let alongside = alongside_path(root, path, codec, &id);

    // Theirs becomes a new Doc with a fresh id, so that preserving it does
    // not create a duplicate id (E401). When it cannot be opened or written,
    // the bytes are kept verbatim instead — still both versions, which is
    // what invariant 5 requires.
    let bytes = rewritten_theirs(theirs, codec, &id).unwrap_or_else(|| theirs.to_vec());

    let destination = root.join(&alongside);
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("could not create {}", parent.display()))?;
    }
    std::fs::write(&destination, &bytes).with_context(|| format!("could not write {alongside}"))?;
    git.add_path(&alongside)?;

    Ok(Outcome::BothKept {
        alongside,
        reason: reason.to_string(),
    })
}

/// Theirs, as the copy that is kept: with a fresh `id` if it is a Doc we can read and, where a container carries the name,
/// under a name that says what it is. `None` when its bytes are to be kept as they are.
fn rewritten_theirs(theirs: &[u8], codec: &Codec<'_>, id: &str) -> Option<Vec<u8>> {
    let opened = codec.open(theirs)?;
    let fresh = std::str::from_utf8(&opened.plaintext)
        .ok()
        .and_then(|text| doc::with_fresh_id(text, id));
    let content: &[u8] = match &fresh {
        Some(text) => text.as_bytes(),
        // Nothing in it to change, and no container to rename it in.
        None if !codec.by_id() => return None,
        None => &opened.plaintext,
    };
    let name = opened.name.as_deref().unwrap_or("document");
    let name = merge::conflict_copy_path::<&str>(name, "", id, &[]);
    codec.seal(&name, content).ok()
}

/// Where the other side is written. Beside the original, under a name that says what it is: the name is `fjord-core`'s
/// (`merge::conflict_copy_path`), so every client names it alike, and this only says what is already in the folder, so that
/// nothing is overwritten. Where files are named by their ids it is the copy's own id (§7.2).
fn alongside_path(root: &Path, path: &str, codec: &Codec<'_>, id: &str) -> String {
    let suffix = codec.suffix();
    let (directory, folder) = match path.rfind('/') {
        Some(at) => (&path[..=at], root.join(&path[..at])),
        None => ("", root.to_path_buf()),
    };
    if codec.by_id() {
        return format!("{directory}{id}{suffix}");
    }

    let existing: Vec<String> = std::fs::read_dir(folder)
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok())
                .filter_map(|entry| entry.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();

    merge::conflict_copy_path(path, &suffix, id, &existing)
}

fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .with_context(|| format!("could not create {}", path.display()))?;
    file.write_all(bytes)
        .with_context(|| format!("could not write {}", path.display()))?;
    Ok(())
}

fn report(
    style: &Style,
    upstream: &Option<String>,
    pulled: usize,
    resolved: &[(String, Outcome)],
    conflicts: &[(String, Outcome)],
) {
    if upstream.is_none() {
        println!(
            "  {}",
            style.dim("no remote configured, so nothing was pulled")
        );
    } else if pulled == 0 {
        println!("  {}", style.dim("already up to date"));
    } else {
        println!(
            "  {} {}",
            style.good("↓ pulled"),
            plural(pulled, "commit", "commits")
        );
    }

    for (path, outcome) in resolved {
        match outcome {
            Outcome::Merged => println!(
                "  {} {path} {}",
                style.warning("⚠"),
                style.dim("changed on both sides — merged")
            ),
            Outcome::KeptSurvivor { which } => println!(
                "  {} {path} {}",
                style.warning("⚠"),
                style.dim(&format!(
                    "deleted on one side, changed on the other — kept {which}"
                ))
            ),
            Outcome::AcceptedDeletion => println!(
                "  {} {path} {}",
                style.dim("−"),
                style.dim("deleted on both sides")
            ),
            Outcome::Resealed => println!(
                "  {} {path} {}",
                style.warning("⚠"),
                style.dim("encrypted again to the repository's new key")
            ),
            Outcome::BothKept { .. } => {}
        }
    }

    for (path, outcome) in conflicts {
        if let Outcome::BothKept { alongside, reason } = outcome {
            println!();
            println!("  {} {path}", style.error("✗ conflict"));
            println!("    {}", style.dim(reason));
            println!("    your version is unchanged at {path}");
            println!("    theirs is kept alongside it at {alongside}");
        }
    }
}

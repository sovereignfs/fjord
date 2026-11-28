// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `fjord grep` — search document contents. Spec §6.
//!
//! In an encrypted vault this decrypts every file in scope to search it,
//! which is slower than `grep` on plaintext and unavoidable: that is what
//! encryption costs. Decrypted content is held in [`Zeroizing`] buffers and
//! never written anywhere.
//!
//! The pattern is a **literal substring**, not a regular expression. A
//! regex engine is not among the dependencies this project has chosen, and
//! promising regex syntax while implementing substring matching would be
//! worse than saying plainly which one it is.

use crate::cli::{ExitCode, GlobalArgs, GrepArgs};
use crate::cmd::{find_root, open_repository, read_document, usage, DocumentRead, Style};
use anyhow::{Context, Result};
use fjord_core::store::Layout;
use fjord_core::vault::{self, Content};
use std::path::{Path, PathBuf};

/// One matching line.
#[derive(Debug)]
struct Match {
    path: String,
    line: usize,
    text: String,
}

/// What is searched: each vault of a version 1 repository, or a version 2 repository as a whole.
struct Source {
    /// How it is named when none of it can be searched.
    name: String,
    /// What goes before a file's path to make it the repository's.
    prefix: String,
    /// The directory the files' paths are relative to.
    base: PathBuf,
    layout: Layout,
    contents: Vec<Content>,
    whole_repository: bool,
}

fn sources(root: &Path) -> Result<Vec<Source>> {
    if let Some(repository) = open_repository(root)? {
        return Ok(vec![Source {
            name: "the repository".to_string(),
            prefix: String::new(),
            base: root.to_path_buf(),
            layout: repository.layout().clone(),
            contents: repository
                .contents()
                .context("could not read the repository")?,
            whole_repository: true,
        }]);
    }
    vault::discover(root)
        .context("could not read the repository's vaults")?
        .into_iter()
        .map(|vault| {
            Ok(Source {
                name: vault.directory.clone(),
                prefix: format!("{}/", vault.directory),
                base: vault.path.clone(),
                layout: Layout::of_vault(&vault),
                contents: vault
                    .contents()
                    .with_context(|| format!("could not read the {} vault", vault.directory))?,
                whole_repository: false,
            })
        })
        .collect()
}

pub fn run(args: &GrepArgs, global: &GlobalArgs) -> Result<ExitCode> {
    let root = find_root(global.repo.as_deref())?;

    let scope = match args.path.as_deref() {
        Some(path) => match crate::cmd::repo_relative(&root, path)? {
            Ok(relative) => relative,
            Err(message) => return Ok(usage(message)),
        },
        None => String::new(),
    };

    // Encrypted vaults need an identity; plaintext ones do not. A missing
    // identity is therefore not fatal — it narrows the search, and the
    // command says by how much.
    let identities = crate::cmd::load_identities(global).ok();

    let needle = if args.ignore_case {
        args.pattern.to_lowercase()
    } else {
        args.pattern.clone()
    };

    let mut matches = Vec::new();
    let mut skipped = Vec::new();
    let mut searched = 0usize;

    for source in sources(&root)? {
        if source.layout.is_encrypted() && identities.is_none() {
            skipped.push(source.name);
            continue;
        }

        for content in source.contents {
            let stored_path = format!("{}{}", source.prefix, content.logical);
            if !scope.is_empty()
                && stored_path != scope
                && !stored_path.starts_with(&format!("{scope}/"))
            {
                continue;
            }

            // In an encrypted repository a file that is not a payload is one in the clear: it is no document, and is
            // `verify`'s to report. (In a version 1 vault it is tried, and listed as one that could not be read.)
            if source.whole_repository && source.layout.is_encrypted() && !content.is_payload {
                skipped.push(format!("{stored_path} (in the clear: E201)"));
                continue;
            }

            let on_disk = source.base.join(&content.relative);
            let (name, bytes) = match read_document(&source.layout, &on_disk, identities.as_ref()) {
                DocumentRead::Text { name, bytes } => (name, bytes),
                DocumentRead::NeedsIdentity => {
                    skipped.push(stored_path);
                    continue;
                }
                // A different problem entirely — a permission, a vanished
                // file — and worth saying which.
                DocumentRead::Failed(reason) => {
                    skipped.push(format!("{stored_path} ({reason})"));
                    continue;
                }
            };

            // In an `id` vault the stored path is a ULID, which tells a
            // reader nothing. The container knows the document's real
            // name, so that is what a search result shows.
            let path = match &name {
                Some(name) => match stored_path.rsplit_once('/') {
                    Some((directory, _)) => format!("{directory}/{name}"),
                    None => name.clone(),
                },
                None => stored_path,
            };

            // Binary files have no lines to show. Skipping them silently is
            // what `grep` does without `-a`, and a repository legitimately holds
            // PDFs and spreadsheets.
            let text = match std::str::from_utf8(&bytes) {
                Ok(text) => text,
                Err(_) => continue,
            };
            searched += 1;

            for (index, line) in text.lines().enumerate() {
                let haystack = if args.ignore_case {
                    line.to_lowercase()
                } else {
                    line.to_string()
                };
                if haystack.contains(&needle) {
                    matches.push(Match {
                        path: path.clone(),
                        line: index + 1,
                        text: line.to_string(),
                    });
                }
            }
        }
    }

    matches.sort_by(|a, b| (&a.path, a.line).cmp(&(&b.path, b.line)));
    skipped.sort();
    skipped.dedup();

    if global.json {
        let document = serde_json::json!({
            "pattern": args.pattern,
            "searched": searched,
            "skipped": skipped,
            "matches": matches
                .iter()
                .map(|found| serde_json::json!({
                    "path": found.path,
                    "line": found.line,
                    "text": found.text,
                }))
                .collect::<Vec<serde_json::Value>>(),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&document).unwrap_or_else(|_| "{}".to_string())
        );
        return Ok(ExitCode::Ok);
    }

    let style = Style::detect();
    for found in &matches {
        println!(
            "{}:{}:{}",
            style.good(&found.path),
            found.line,
            found.text.trim_end()
        );
    }

    if !skipped.is_empty() && !global.quiet {
        eprintln!(
            "note: {} not searched, for want of an identity that decrypts them: {}",
            crate::cmd::plural(skipped.len(), "vault or document", "vaults or documents"),
            skipped.join(", ")
        );
    }

    // Deliberately *not* grep(1)'s convention of exiting 1 on no matches.
    // This toolchain's exit 1 means "problems found in the repository", and
    // an honest search that found nothing is not a problem. The JSON output
    // carries the count for scripts that need it.
    Ok(ExitCode::Ok)
}

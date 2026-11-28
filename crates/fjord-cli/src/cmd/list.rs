// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `fjord ls` — what is in the repository. Spec §8.
//!
//! A plain listing reads **no** document contents, so it needs no identity
//! and decrypts nothing: in a `fileNaming: "plain"` vault the names are
//! already visible to anyone who can read the repository (§11.2), and
//! listing them is not a privileged act.
//!
//! `--long` and `--json` do read frontmatter, which in an encrypted vault
//! means decrypting every Markdown file in scope. Without an identity they
//! list what they can and say what they could not read, rather than
//! failing: the names are the greater part of the answer.

use crate::cli::{ExitCode, GlobalArgs, LsArgs};
use crate::cmd::{find_root, open_repository, read_document, usage, DocumentRead, Style};
use anyhow::{Context, Result};
use fjord_core::crypto::Identities;
use fjord_core::store::Layout;
use fjord_core::vault::{self, Content};
use fjord_core::{doc, manifest};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// One line of output.
#[derive(Debug)]
struct Row {
    /// Repository-relative, as a user would type it.
    path: String,
    kind: Kind,
    id: Option<String>,
    title: Option<String>,
    size: u64,
    modified: Option<std::time::SystemTime>,
    encrypted: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Kind {
    Vault,
    Directory,
    /// A Markdown file carrying a valid `id`. Spec §8.
    Document,
    /// Everything else: stored, synced and encrypted identically.
    File,
}

impl Kind {
    fn as_str(&self) -> &'static str {
        match self {
            Kind::Vault => "vault",
            Kind::Directory => "directory",
            Kind::Document => "doc",
            Kind::File => "file",
        }
    }
}

pub fn run(args: &LsArgs, global: &GlobalArgs) -> Result<ExitCode> {
    let root = find_root(global.repo.as_deref())?;
    let scope = match scope(&root, args.path.as_deref()) {
        Ok(scope) => scope,
        Err(message) => return Ok(usage(message)),
    };

    // Only read contents when something will be shown from them.
    let detailed = args.long || global.json;
    let identities = if detailed {
        crate::cmd::load_identities(global).ok()
    } else {
        None
    };

    let mut rows = Vec::new();
    let mut unreadable = 0usize;
    let listing = Listing {
        scope: &scope,
        recursive: args.recursive,
        detailed,
        identities: identities.as_ref(),
    };

    if let Some(repository) = open_repository(&root)? {
        // A version 2 repository is listed as the one thing it is.
        let source = Source {
            prefix: String::new(),
            base: root.clone(),
            layout: repository.layout().clone(),
            contents: repository
                .contents()
                .context("could not read the repository")?,
        };
        listing.collect(&source, &mut rows, &mut unreadable);
    } else {
        for vault in vault::discover(&root).context("could not read the repository's vaults")? {
            // At the repository root without `-R`, a vault is one line.
            if scope.is_empty() && !args.recursive {
                rows.push(Row {
                    path: vault.directory.clone(),
                    kind: Kind::Vault,
                    id: None,
                    title: vault.label().map(String::from),
                    size: 0,
                    modified: None,
                    encrypted: vault.is_encrypted(),
                });
                continue;
            }

            if !scope.is_empty() && !within(&scope, &vault.directory) {
                continue;
            }

            let source = Source {
                prefix: format!("{}/", vault.directory),
                base: vault.path.clone(),
                layout: Layout::of_vault(&vault),
                contents: vault
                    .contents()
                    .with_context(|| format!("could not read the {} vault", vault.directory))?,
            };
            listing.collect(&source, &mut rows, &mut unreadable);
        }
    }

    rows.sort_by(|a, b| a.path.cmp(&b.path));

    if global.json {
        println!("{}", render_json(&rows));
        return Ok(ExitCode::Ok);
    }
    render(&rows, args.long, unreadable, global.quiet);
    Ok(ExitCode::Ok)
}

/// The repository-relative directory to list, `""` for the root.
fn scope(root: &Path, requested: Option<&Path>) -> std::result::Result<String, String> {
    let requested = match requested {
        Some(path) => path,
        None => return Ok(String::new()),
    };
    let canonical_root = std::fs::canonicalize(root)
        .map_err(|err| format!("could not resolve {}: {err}", root.display()))?;

    for candidate in [requested.to_path_buf(), canonical_root.join(requested)] {
        if let Ok(absolute) = std::fs::canonicalize(&candidate) {
            return match absolute.strip_prefix(&canonical_root) {
                Ok(relative) => Ok(relative.to_string_lossy().replace('\\', "/")),
                Err(_) => Err(format!("{} is outside the repository", requested.display())),
            };
        }
    }
    Err(format!("{} does not exist", requested.display()))
}

/// Whether `path` is at or below `scope`.
fn within(scope: &str, path: &str) -> bool {
    scope.is_empty()
        || path == scope
        || path.starts_with(&format!("{scope}/"))
        || scope.starts_with(&format!("{path}/"))
}

/// The files one listing looks at: a vault's, or a version 2 repository's.
struct Source {
    /// What goes before a file's path to make it the repository's.
    prefix: String,
    /// The directory the files' paths are relative to.
    base: PathBuf,
    layout: Layout,
    contents: Vec<Content>,
}

/// What was asked for.
struct Listing<'a> {
    scope: &'a str,
    recursive: bool,
    detailed: bool,
    identities: Option<&'a Identities>,
}

impl Listing<'_> {
    fn collect(&self, source: &Source, rows: &mut Vec<Row>, unreadable: &mut usize) {
        let scope = self.scope;
        // Directories are not entries in their own right, so they are derived
        // from the paths of what they hold.
        let mut directories: BTreeMap<String, (u64, usize)> = BTreeMap::new();

        for content in &source.contents {
            let repository_path = format!("{}{}", source.prefix, content.logical);
            if !within(scope, &repository_path) {
                continue;
            }

            // A file named as the scope is listed as itself.
            if !self.recursive && repository_path != scope {
                if let Some((directory, _)) = remainder(scope, &repository_path).split_once('/') {
                    // Collapse everything below into one directory row.
                    let path = if scope.is_empty() {
                        directory.to_string()
                    } else {
                        format!("{scope}/{directory}")
                    };
                    let entry = directories.entry(path).or_insert((0, 0));
                    entry.0 += content.size;
                    entry.1 += 1;
                    continue;
                }
            }

            // A container hides the document's type as well as its name, so in
            // `id` mode there is no extension to judge by: the only way to know
            // whether this is a Doc is to look inside.
            let worth_reading =
                self.detailed && (content.is_markdown() || source.layout.uses_container());

            let (id, title) = if worth_reading {
                match inspect(source, content, self.identities) {
                    Inspected::Read { name, frontmatter } => {
                        let id = frontmatter
                            .as_ref()
                            .and_then(|frontmatter| frontmatter.doc_id().map(String::from));
                        let title = frontmatter
                            .as_ref()
                            .and_then(|frontmatter| frontmatter.title().map(String::from));
                        // The real name is worth more than the title when the
                        // path on disk is a bare identifier.
                        let title = match (name, title) {
                            (Some(name), Some(title)) if title != name => {
                                Some(format!("{name}  {title}"))
                            }
                            (Some(name), _) => Some(name),
                            (None, title) => title,
                        };
                        (id, title)
                    }
                    Inspected::Unreadable => {
                        *unreadable += 1;
                        (None, None)
                    }
                }
            } else {
                (None, None)
            };

            rows.push(Row {
                path: repository_path,
                kind: if id.is_some() {
                    Kind::Document
                } else {
                    Kind::File
                },
                id,
                title,
                size: content.size,
                modified: content.modified,
                encrypted: content.is_payload,
            });
        }

        for (path, (size, count)) in directories {
            rows.push(Row {
                path,
                kind: Kind::Directory,
                id: None,
                title: Some(crate::cmd::plural(count, "entry", "entries")),
                size,
                modified: None,
                encrypted: source.layout.is_encrypted(),
            });
        }
    }
}

/// The part of `path` below `scope`.
fn remainder(scope: &str, path: &str) -> String {
    if scope.is_empty() {
        return path.to_string();
    }
    path.strip_prefix(&format!("{scope}/"))
        .unwrap_or(path)
        .to_string()
}

/// What looking inside a file found.
///
/// "No frontmatter" and "could not be opened" are different answers, and
/// collapsing them into one told users their key was wrong when the file
/// simply had nothing to read.
#[derive(Debug)]
enum Inspected {
    Read {
        /// The document's real name, when a container carried one (§6.4).
        name: Option<String>,
        /// `None` for a file with no frontmatter, which §8.2 makes a vault
        /// file rather than a broken Doc.
        frontmatter: Option<doc::Frontmatter>,
    },
    /// Could not be decrypted, or could not be read at all.
    Unreadable,
}

fn inspect(source: &Source, content: &Content, identities: Option<&Identities>) -> Inspected {
    let on_disk = source.base.join(&content.relative);
    let (name, bytes) = match read_document(&source.layout, &on_disk, identities) {
        DocumentRead::Text { name, bytes } => (name, bytes),
        DocumentRead::NeedsIdentity | DocumentRead::Failed(_) => return Inspected::Unreadable,
    };

    let text = match String::from_utf8(bytes.to_vec()) {
        Ok(text) => text,
        // Not text, so it has no frontmatter — a PDF, not a failure.
        Err(_) => {
            return Inspected::Read {
                name,
                frontmatter: None,
            }
        }
    };

    let frontmatter = match doc::parse(&text) {
        doc::Parse::Present { frontmatter, .. } => Some(frontmatter),
        _ => None,
    };
    Inspected::Read { name, frontmatter }
}

fn render(rows: &[Row], long: bool, unreadable: usize, quiet: bool) {
    let style = Style::detect();

    if rows.is_empty() && !quiet {
        println!("  nothing here");
        return;
    }

    let width = rows
        .iter()
        .map(|row| row.path.chars().count())
        .max()
        .unwrap_or(0)
        .min(60);

    for row in rows {
        let marker = match &row.kind {
            Kind::Vault => "vault",
            Kind::Directory => "dir",
            Kind::Document => "doc",
            Kind::File => "",
        };

        if !long {
            println!(
                "  {:<width$}  {}",
                row.path,
                style.dim(marker),
                width = width
            );
            continue;
        }

        // In an `id` vault the path's leaf is the identifier, so showing
        // it again in its own column tells the reader nothing twice.
        let leaf = row.path.rsplit('/').next().unwrap_or(&row.path);
        let id = row.id.as_deref().filter(|id| *id != leaf);

        let detail = [id.map(str::to_string), row.title.clone()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("  ");
        println!(
            "  {:<width$}  {:>9}  {:<10}  {}",
            row.path,
            human_size(row.size),
            modified(row.modified),
            style.dim(&detail),
            width = width
        );
    }

    if unreadable > 0 && !quiet {
        println!();
        println!(
            "  {}",
            style.dim(&format!(
                "{} could not be read: no identity of yours decrypts them",
                crate::cmd::plural(unreadable, "document", "documents")
            ))
        );
    }
}

fn human_size(bytes: u64) -> String {
    if bytes == 0 {
        return String::new();
    }
    const UNITS: &[&str] = &["B", "kB", "MB", "GB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}

/// Just the date: a listing wants to be scannable, and the time of day is
/// noise in a column.
fn modified(at: Option<std::time::SystemTime>) -> String {
    at.and_then(fjord_core::scalar::rfc3339_utc)
        .map(|timestamp| timestamp.chars().take(10).collect())
        .unwrap_or_default()
}

fn render_json(rows: &[Row]) -> String {
    let entries: Vec<serde_json::Value> = rows
        .iter()
        .map(|row| {
            serde_json::json!({
                "path": row.path,
                "kind": row.kind.as_str(),
                "id": row.id,
                "title": row.title,
                "size": row.size,
                "encrypted": row.encrypted,
            })
        })
        .collect();
    serde_json::to_string_pretty(&entries).unwrap_or_else(|_| "[]".to_string())
}

/// Keep `manifest` referenced: `Vault::label` reads the field it names.
#[allow(dead_code)]
const _FIELD: &str = manifest::field::NAME;

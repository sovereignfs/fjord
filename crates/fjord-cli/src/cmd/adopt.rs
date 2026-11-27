// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `fjord init --adopt` — make a Fjord repository (format version 2) of a directory that already has files. RFC 0002.
//!
//! The plan is `fjord_core::adopt::v2::plan_adopt`'s; this module finds out what is in the directory, decides what the
//! flags mean, writes the plan, and commits it.
//!
//! The rules it keeps:
//!
//! - **It writes over nothing.** A new file is created exclusively; `.gitattributes` and `.gitignore` are the only two
//!   that are ever changed, and only by adding lines at their end.
//! - **It commits only what it wrote.** In a repository that is already there it stages and commits those paths and
//!   nothing else, so a person's uncommitted work stays uncommitted. Where there is no repository it makes one, and
//!   commits only Fjord's files too: the person's own are theirs to add.
//! - **Plaintext never gets into an encrypted repository unrecorded.** Encrypting a directory that already holds files
//!   (`--encrypt-existing`) begins a checkout (spec §6.6) *before* `fjord.json` exists, says first that git's history
//!   keeps what was committed, and makes no commit: nothing can be committed until `fjord encrypt .` ends it.

use crate::cli::{ExitCode, GlobalArgs, InitArgs};
use crate::cmd::init::Key;
use crate::cmd::{checkout, convert, plural, usage, Style};
use crate::git::{Git, DEFAULT_BRANCH};
use anyhow::{Context, Result};
use fjord_core::adopt::{self, v2};
use fjord_core::listing::{REPOSITORY_MACHINERY, ROOT_README};
use fjord_core::scaffold::{self, FileChange, SiteEngine};
use fjord_core::scalar;
use serde_json::json;
use std::path::{Path, PathBuf};

pub fn run(args: &InitArgs, global: &GlobalArgs) -> Result<ExitCode> {
    let target = args.path.clone().unwrap_or_else(|| PathBuf::from("."));
    if !target.is_dir() {
        return Ok(usage(format!(
            "{} is not a directory. `--adopt` makes a repository of a directory that already has files; without it \
             `fjord init` makes a new one",
            target.display()
        )));
    }
    let root = std::fs::canonicalize(&target)
        .with_context(|| format!("could not resolve {}", target.display()))?;

    let existing = list_files(&root)?;
    let gitattributes = read_text(&root, ".gitattributes", &existing)?;
    let gitignore = read_text(&root, ".gitignore", &existing)?;

    let kind_name = args.kind.as_deref().unwrap_or("drive");
    if kind_name == "ssg" && (args.encrypt || args.encrypt_existing || args.no_encrypt) {
        return Ok(usage(
            "a site is never encrypted: it is published (spec §3.1), so --encrypt, --encrypt-existing and --no-encrypt \
             do not apply",
        ));
    }
    if kind_name != "ssg" && args.engine.is_some() {
        return Ok(usage("--engine is for --kind ssg"));
    }
    let detected = adopt::detect_site(&existing);
    let kind = match kind_name {
        "journal" => v2::AdoptKind::Journal,
        "ssg" => {
            let engine = match args.engine.as_deref() {
                Some(name) => SiteEngine::parse(name),
                None => detected.as_ref().map(|site| site.engine),
            };
            match engine {
                Some(engine) => v2::AdoptKind::Site(engine),
                None => {
                    return Ok(usage(
                        "--kind ssg needs --engine astro or --engine jekyll: no engine's files (astro.config.*, \
                         _config.yml) were found here to tell which",
                    ))
                }
            }
        }
        _ => v2::AdoptKind::Drive,
    };
    let content =
        match (&args.content, kind) {
            (Some(content), _) => Some(content.trim_end_matches('/').to_string()),
            (None, v2::AdoptKind::Site(engine)) => {
                match detected.filter(|site| site.engine == engine) {
                Some(site) => Some(site.content.to_string()),
                None => {
                    return Ok(usage(
                    "name the folder the site's content is in with --content, such as `--content src/content`",
                ))
                }
            }
            }
            (None, _) => None,
        };

    // Whether anything would have to be encrypted: every file but the four spec §6.5 keeps in the clear.
    let holds_files = existing
        .iter()
        .any(|path| !REPOSITORY_MACHINERY.contains(&path.as_str()) && path != ROOT_README);
    let encrypt = match kind {
        v2::AdoptKind::Site(_) => false,
        _ if args.encrypt_existing => true,
        _ if args.no_encrypt => false,
        _ if args.encrypt && holds_files => {
            return Ok(usage(
                "there are files here already. `--encrypt-existing` encrypts them (they stay in the clear until `fjord \
                 encrypt .` checks them in, and git's history keeps what was committed)",
            ))
        }
        // A journal is private by nature, so a new one is encrypted. One that is a directory of notes already is a
        // choice about those notes, and it is not made silently either way.
        v2::AdoptKind::Journal if holds_files => {
            return Ok(usage(
                "there are files here already, so whether the journal is encrypted is yours to say. `--no-encrypt` \
                 leaves them readable as they are; `--encrypt-existing` encrypts them (they stay in the clear until \
                 `fjord encrypt .` checks them in, and git's history keeps what was committed)",
            ))
        }
        v2::AdoptKind::Journal => true,
        v2::AdoptKind::Drive => args.encrypt,
    };
    let key = match encrypt {
        true => match Key::for_new_repository(global, &root)? {
            Ok(key) => Some(key),
            Err(code) => return Ok(code),
        },
        false => None,
    };

    let name = args.name.clone().unwrap_or_else(|| {
        root.file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| "Fjord".to_string())
    });
    let adoption = v2::Adoption {
        repository_name: name,
        generator: concat!("fjord ", env!("CARGO_PKG_VERSION")).to_string(),
        kind,
        content: content.clone(),
        encryption: match &key {
            Some(key) => scaffold::v2::Encryption::To(key.recipient.clone()),
            None => scaffold::v2::Encryption::Plaintext,
        },
    };
    let plan = match v2::plan_adopt(
        &adoption,
        &scalar::new_ulid(),
        &scalar::now_rfc3339_utc(),
        &existing,
        gitattributes.as_deref(),
        gitignore.as_deref(),
    ) {
        Ok(plan) => plan,
        Err(v2::AdoptError::AlreadyFjord) => {
            return Ok(usage(
                "this directory already has a fjord.json, so it is a Fjord repository already",
            ))
        }
        Err(error) => return Ok(usage(error)),
    };

    // Checked before writing, so a missing git never leaves a repository half-made.
    if !args.no_git && !Git::is_available() {
        anyhow::bail!(
            "`git` is not on PATH. Install it, or pass --no-git to make the repository without it"
        );
    }

    // Encrypting what is already there goes through a checkout, which `fjord encrypt .` ends by encrypting every file.
    let checkout_needed = plan.needs_checkout();
    if checkout_needed {
        let git = Git::new(&root);
        if Git::is_available() {
            if let Some(problem) = convert::ignored_would_be_encrypted(&git.ignored_paths()?) {
                return Ok(usage(problem));
            }
            if git.is_repository() && git.has_staged()? {
                return Ok(usage(
                    "changes are staged, and the next commit would record them in the clear. Commit or unstage them \
                     first",
                ));
            }
        }
        let files = match convert::files_to_encrypt(&root)? {
            Ok(files) => files,
            Err(problem) => return Ok(usage(problem)),
        };
        // Said before anything is written, and whatever else is printed (spec §6.5, §6.6).
        eprintln!(
            "  {} will be encrypted by `fjord encrypt .`. Every version git already holds stays readable in its history, \
             and only a new repository, or rewriting history, removes it (spec §11.4).",
            plural(files.len(), "file", "files")
        );
        if plan.readme_stays_readable {
            eprintln!(
                "  README.md stays in the clear, readable by anyone who can read the repository."
            );
        }
        let rules = convert::ignore_rules(&files);
        if !rules.is_empty() {
            eprintln!(
                "  These are encrypted too, and stop having any effect: {}.",
                rules.join(", ")
            );
        }
    }

    // The key first: a repository must never be written for a key that was not kept.
    if let Some(key) = &key {
        key.save()?;
    }
    // The checkout's record before `fjord.json` says encrypted (spec §6.6 (4)).
    if checkout_needed {
        checkout::begin_adopted(&root, "")
            .context("could not begin the checkout, so nothing was written")?;
    }

    let mut written: Vec<&str> = Vec::new();
    for file in &plan.files {
        let at = root.join(&file.path);
        let result = (|| -> std::io::Result<()> {
            if let Some(parent) = at.parent() {
                std::fs::create_dir_all(parent)?;
            }
            match file.change {
                FileChange::Create => {
                    use std::io::Write;
                    // `create_new` is the guarantee: it fails rather than truncating.
                    std::fs::File::create_new(&at)?.write_all(file.contents.as_bytes())
                }
                // The plan's text begins with what was there; this is that text with lines added.
                FileChange::Append => std::fs::write(&at, file.contents.as_bytes()),
            }
        })();
        if let Err(error) = result {
            return Err(error).with_context(|| {
                format!(
                    "could not write {} (written before it: {}). Nothing that was there was changed but \
                     `.gitattributes` and `.gitignore`, which only gain lines",
                    file.path,
                    if written.is_empty() {
                        "nothing".to_string()
                    } else {
                        written.join(", ")
                    },
                )
            });
        }
        written.push(&file.path);
    }

    // Git. A checkout forbids committing, so with one there is no commit.
    let mut committed = false;
    if !args.no_git {
        let git = Git::new(&root);
        if !git.is_repository() {
            git.init(DEFAULT_BRANCH)?;
        }
        if !checkout_needed {
            let paths: Vec<&str> = plan.files.iter().map(|file| file.path.as_str()).collect();
            git.add_paths(&paths).with_context(|| {
                "the repository was made, but git did not take its files. Fix the problem below, then stage and commit \
                 them"
            })?;
            git.commit_paths("Adopt as a Fjord repository", &paths)?;
            committed = true;
        }
    }

    if global.json {
        println!(
            "{}",
            json!({
                "path": root.display().to_string(),
                "kind": kind_name,
                "adopted": true,
                "encrypted": key.is_some(),
                "content": content,
                "recipient": key.as_ref().map(|key| key.recipient.clone()),
                "identity": key.as_ref().map(|key| key.identity.clone()),
                "files": plan.files.iter().map(|file| json!({
                    "path": file.path,
                    "change": match file.change { FileChange::Create => "created", FileChange::Append => "appended" },
                })).collect::<Vec<_>>(),
                "toEncrypt": plan.to_encrypt,
                "checkout": checkout_needed,
                "committed": committed,
            })
        );
    } else if !global.quiet {
        report(&root, &plan, key.as_ref(), committed, Style::detect());
    }
    Ok(ExitCode::Ok)
}

fn report(root: &Path, plan: &v2::AdoptPlan, key: Option<&Key>, committed: bool, style: Style) {
    println!(
        "  {} in {}  {}",
        style.good("adopted as a Fjord repository"),
        root.display(),
        style.dim(match key {
            Some(_) => "encrypted",
            None => "plaintext",
        })
    );
    println!();
    for file in &plan.files {
        let what = match file.change {
            FileChange::Create => "created ",
            FileChange::Append => "added to",
        };
        println!("    {} {}", style.dim(what), file.path);
    }
    println!();
    println!(
        "  {}",
        style.dim("Nothing that was there was changed, but lines added at the end of a file marked \"added to\".")
    );
    if let Some(key) = key {
        println!();
        key.report(style);
    }
    if plan.needs_checkout() {
        println!();
        println!(
            "  The files are in the clear until you check them in:\n\n      fjord encrypt .\n\n  {}",
            style.dim("Nothing can be committed until then, so nothing was.")
        );
    } else if committed {
        println!("  {}", style.dim("Committed: only the files above."));
    }
}

/// Every file under `root`, relative with forward slashes, not going into `.git` or the root `.fjord`,
/// or through a symbolic link to a directory.
fn list_files(root: &Path) -> Result<Vec<String>> {
    fn walk(base: &Path, relative: &str, out: &mut Vec<String>) -> Result<()> {
        let directory = if relative.is_empty() {
            base.to_path_buf()
        } else {
            base.join(relative)
        };
        for entry in std::fs::read_dir(&directory)
            .with_context(|| format!("could not read {}", directory.display()))?
        {
            let entry = entry.with_context(|| format!("could not read {}", directory.display()))?;
            let name = entry.file_name().to_string_lossy().to_string();
            if name == ".git" || (relative.is_empty() && name == ".fjord") {
                continue;
            }
            let child = if relative.is_empty() {
                name
            } else {
                format!("{relative}/{name}")
            };
            let metadata = std::fs::symlink_metadata(entry.path())
                .with_context(|| format!("could not read {child}"))?;
            if metadata.is_dir() && !metadata.file_type().is_symlink() {
                walk(base, &child, out)?;
            } else {
                out.push(child);
            }
        }
        Ok(())
    }
    let mut files = Vec::new();
    walk(root, "", &mut files)?;
    files.sort();
    Ok(files)
}

/// The text of a root file, if the directory has it.
fn read_text(root: &Path, name: &str, existing: &[String]) -> Result<Option<String>> {
    if !existing.iter().any(|path| path == name) {
        return Ok(None);
    }
    let bytes = std::fs::read(root.join(name)).with_context(|| format!("could not read {name}"))?;
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| anyhow::anyhow!("{name} is not UTF-8 text, so lines cannot be added to it"))
}

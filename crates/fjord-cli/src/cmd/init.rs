// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! `fjord init` — create a conforming repository, of format version 2.
//!
//! The order matters: everything that can fail without touching the disk is checked first (the directory, the flags,
//! git, the key), then a new identity is saved if one is needed, then the repository's files are written, then git. A
//! missing `git` is reported before any file exists, rather than leaving a half-made repository behind, and no
//! repository is ever written for a key that is not safely kept.
//!
//! # Prompting
//!
//! [`ask`] and [`ask_yes_no`] are plain functions over a reader and a writer, and the terminal check lives in [`run`].
//! That keeps the interactive path testable without a pseudo-terminal: the tests drive them with in-memory buffers, and
//! the end-to-end tests cover `--no-input`.

use crate::cli::{ExitCode, GlobalArgs, InitArgs};
use crate::cmd::{
    default_identity_path, enclosing_repository, read_identity, resolve_destination, usage,
    write_secret, Style,
};
use crate::git::{Git, DEFAULT_BRANCH};
use anyhow::{Context, Result};
use fjord_core::scaffold::{self, v2, Plan, SiteEngine};
use fjord_core::{crypto, scalar};
use std::io::{self, BufRead, IsTerminal, Read, Write};
use std::path::{Component, Path, PathBuf};
use zeroize::Zeroizing;

/// What `--vault` is told: version 1 made vaults, and a version 2 repository has none.
pub(crate) const NO_VAULTS: &str = "--vault is gone: a repository has no vaults, and is encrypted as a whole or not at \
     all (--encrypt, --no-encrypt). With --adopt, --content <dir> names the folder the content is in";

pub fn run(args: &InitArgs, global: &GlobalArgs) -> Result<ExitCode> {
    if !args.vault.is_empty() {
        return Ok(usage(NO_VAULTS));
    }
    if args.adopt {
        return crate::cmd::adopt::run(args, global);
    }
    if args.content.is_some() || args.encrypt_existing {
        return Ok(usage(
            "--content and --encrypt-existing are for --adopt, which makes a repository of a directory that already \
             has files",
        ));
    }

    let target = match &args.path {
        Some(path) => path.clone(),
        None => PathBuf::from("."),
    };
    if let Some(problem) = unscaffoldable(&target)? {
        return Ok(usage(problem));
    }
    let kind = args.kind.as_deref().unwrap_or("drive");
    if let Some(problem) = misplaced_flags(kind, args) {
        return Ok(usage(problem));
    }

    // Defaults, then the interactive overrides. A journal is encrypted unless asked otherwise (spec §3.1).
    let mut name = match &args.name {
        Some(name) => name.clone(),
        None => default_name(&target),
    };
    let chosen = match (args.encrypt, args.no_encrypt) {
        (true, _) => Some(true),
        (_, true) => Some(false),
        _ => None,
    };
    let mut encrypt = chosen.unwrap_or(kind == "journal");
    let mut engine = args.engine.as_deref().and_then(SiteEngine::parse);

    // An identity on stdin is not a person at a terminal.
    let from_stdin = global.identity.as_deref() == Some(Path::new("-"));
    if !global.no_input && !from_stdin && io::stdin().is_terminal() {
        let mut stdin = io::stdin().lock();
        let mut stderr = io::stderr();
        name = ask(&mut stdin, &mut stderr, &name)?;
        if kind != "ssg" && chosen.is_none() {
            let question = match kind {
                "journal" => "Encrypt the journal?",
                _ => "Encrypt the repository?",
            };
            encrypt = ask_yes_no(&mut stdin, &mut stderr, question, encrypt)?;
        }
        if kind == "ssg" && engine.is_none() {
            engine = ask_engine(&mut stdin, &mut stderr)?;
        }
    }

    let engine = match (kind, engine) {
        ("ssg", None) => {
            return Ok(usage(
                "--kind ssg needs --engine astro or --engine jekyll: the site's engine decides what is scaffolded",
            ))
        }
        (_, engine) => engine,
    };

    // Checked before writing, so a missing git never leaves a repository half-made.
    if !args.no_git && !Git::is_available() {
        anyhow::bail!(
            "`git` is not on PATH. Install it, or pass --no-git to create the repository without initialising one"
        );
    }
    let key = match encrypt {
        true => match Key::for_new_repository(global, &target)? {
            Ok(key) => Some(key),
            Err(code) => return Ok(code),
        },
        false => None,
    };
    let encryption = match &key {
        Some(key) => v2::Encryption::To(key.recipient.clone()),
        None => v2::Encryption::Plaintext,
    };
    let new = v2::NewRepository {
        name,
        // The binary's name and the version it was built as, from the same `CARGO_PKG_VERSION` that `fjord --version`
        // prints.
        generator: concat!("fjord ", env!("CARGO_PKG_VERSION")).to_string(),
        kind: match (kind, engine) {
            ("journal", _) => v2::NewKind::Journal(encryption),
            ("ssg", Some(engine)) => v2::NewKind::Site(engine),
            _ => v2::NewKind::Drive(encryption),
        },
    };
    let plan = v2::plan_new(&new).context("could not plan the repository")?;

    // The key first: a repository must never be written for a key that was not kept.
    if let Some(key) = &key {
        key.save()?;
    }
    scaffold::write(&target, &plan)
        .with_context(|| format!("could not create a repository in {}", target.display()))?;

    if !args.no_git {
        // The scaffolding has already succeeded at this point, so say so: the user needs to know the repository exists
        // and only the commit is missing, or they will try to create it again and be told the directory is not empty.
        commit(&target).with_context(|| {
            format!(
                "the repository in {} was created, but git was not initialised. Fix the problem below, then finish \
                 with `git add -A && git commit -m \"Initial Fjord repository\"`",
                target.display()
            )
        })?;
    }

    let made = Made {
        target: &target,
        name: &new.name,
        kind,
        key: key.as_ref(),
        plan: &plan,
        git: !args.no_git,
    };
    if global.json {
        println!("{}", render_json(&made));
    } else if !global.quiet {
        report(&made, Style::detect())?;
    }
    Ok(ExitCode::Ok)
}

/// The key an encrypted repository is made for: your identity's, or one made now.
pub(crate) struct Key {
    pub recipient: String,
    /// Where the identity is: a path, or `stdin`.
    pub identity: String,
    /// An identity file still to be written, for one made now.
    made: Option<(PathBuf, Zeroizing<String>)>,
}

impl Key {
    /// The key to encrypt a repository at `target` to: the first of the identity given (`--identity`), else of the
    /// default one, else a new one for the default place. Nothing is written until [`Key::save`].
    pub fn for_new_repository(
        global: &GlobalArgs,
        target: &Path,
    ) -> Result<std::result::Result<Key, ExitCode>> {
        let (path, text) = match global.identity.as_deref() {
            Some(path) if path == Path::new("-") => {
                let mut text = Zeroizing::new(String::new());
                io::stdin()
                    .read_to_string(&mut text)
                    .context("could not read an identity from stdin")?;
                (None, text)
            }
            Some(path) => {
                if !path.is_file() {
                    return Ok(Err(usage(format!(
                        "there is no identity at {0}. Make one with `fjord key new --out {0}`, or leave --identity out",
                        path.display()
                    ))));
                }
                if let Some(problem) = inside(path, target) {
                    return Ok(Err(usage(problem)));
                }
                (Some(path.to_path_buf()), read_identity(path)?)
            }
            None => {
                let path = default_identity_path()?;
                if let Some(problem) = inside(&path, target) {
                    return Ok(Err(usage(problem)));
                }
                if !path.exists() {
                    let identity = crypto::generate_identity();
                    let contents =
                        crypto::identity_file_contents(&identity, &scalar::now_rfc3339_utc());
                    return Ok(Ok(Key {
                        recipient: identity.recipient,
                        identity: path.display().to_string(),
                        made: Some((path, contents)),
                    }));
                }
                let text = read_identity(&path)?;
                (Some(path), text)
            }
        };
        let label = path.map_or_else(|| "stdin".to_string(), |path| path.display().to_string());
        match crypto::recipient_of(&text) {
            Ok(recipient) => Ok(Ok(Key {
                recipient,
                identity: label,
                made: None,
            })),
            Err(error) => Ok(Err(usage(format!(
                "{label} holds no age key a repository can be encrypted to: {error}"
            )))),
        }
    }

    /// Whether the identity is one made now.
    pub fn created(&self) -> bool {
        self.made.is_some()
    }

    /// Write the identity, if it was made now. Never over one that is there.
    pub fn save(&self) -> Result<()> {
        if let Some((path, contents)) = &self.made {
            write_secret(path, contents.as_bytes())
                .with_context(|| format!("could not write {}", path.display()))?;
        }
        Ok(())
    }

    /// Tell the person where their key is and what losing it means.
    pub fn report(&self, style: Style) {
        println!("  {} {}", style.dim("public key"), self.recipient);
        match self.created() {
            true => println!(
                "  {} {}  {}",
                style.dim("identity"),
                self.identity,
                style.dim("made now")
            ),
            false => println!("  {} {}", style.dim("identity"), self.identity),
        }
        println!();
        println!(
            "  {}",
            style.warning("Back up the identity file. There is no recovery service: without it nothing here can be read.")
        );
        println!("  README.md is not encrypted: anyone who can read the repository can read it.");
    }
}

/// Why an identity at `path` may not be used for a repository at `target` (spec §11.3).
fn inside(path: &Path, target: &Path) -> Option<String> {
    let path_resolved = resolve_destination(path);
    let within = path_resolved.starts_with(resolve_destination(target));
    (within || enclosing_repository(&path_resolved).is_some()).then(|| {
        format!(
            "{} would be inside a Fjord repository. An identity is never stored in the repository it decrypts (spec \
             §11.3)",
            path.display()
        )
    })
}

fn commit(target: &Path) -> Result<()> {
    let repository = Git::new(target);
    // `git init` inside an existing working tree would create a nested repository, which is almost never what someone
    // meant.
    if !repository.is_repository() {
        repository.init(DEFAULT_BRANCH)?;
    }
    repository.add_all()?;
    repository.commit("Initial Fjord repository")?;
    Ok(())
}

/// A flag that does not belong to the kind being made, if one was given. Ignoring it would make a repository other than
/// the one asked for.
fn misplaced_flags(kind: &str, args: &InitArgs) -> Option<String> {
    if args.engine.is_some() && kind != "ssg" {
        return Some("--engine is for --kind ssg".to_string());
    }
    if (args.encrypt || args.no_encrypt) && kind == "ssg" {
        return Some(
            "a site is never encrypted: it is published (spec §3.1), so --encrypt and --no-encrypt do not apply"
                .to_string(),
        );
    }
    None
}

/// Why `target` cannot be scaffolded, if it cannot.
///
/// An existing `.git` is tolerated, so that `git init && fjord init` works; anything else means someone's files are
/// already there.
fn unscaffoldable(target: &Path) -> Result<Option<String>> {
    if !target.exists() {
        return Ok(None);
    }
    if !target.is_dir() {
        return Ok(Some(format!("{} is not a directory", target.display())));
    }

    let entries = std::fs::read_dir(target)
        .with_context(|| format!("could not read {}", target.display()))?;
    for entry in entries {
        let entry = entry.with_context(|| format!("could not read {}", target.display()))?;
        let name = entry.file_name();
        if name != ".git" {
            return Ok(Some(format!(
                "{} is not empty (it contains {}). `fjord init` never writes over existing files; `--adopt` makes a \
                 repository of a directory that has them",
                target.display(),
                name.to_string_lossy()
            )));
        }
    }
    Ok(None)
}

/// The repository name a directory implies.
fn default_name(target: &Path) -> String {
    let resolved = match std::fs::canonicalize(target) {
        Ok(canonical) => canonical,
        Err(_) => std::path::absolute(target).unwrap_or_else(|_| target.to_path_buf()),
    };
    resolved
        .components()
        .filter_map(|component| match component {
            Component::Normal(name) => Some(name.to_string_lossy().to_string()),
            _ => None,
        })
        .next_back()
        .unwrap_or_else(|| "Fjord".to_string())
}

// --- Prompting -----------------------------------------------------------

/// Ask for the repository name.
///
/// Prompts go to the writer the caller supplies — stderr in practice, so that `--json` on stdout stays machine-readable
/// even when a prompt happens.
pub fn ask(
    reader: &mut impl BufRead,
    writer: &mut impl Write,
    name_default: &str,
) -> io::Result<String> {
    write!(writer, "Repository name [{name_default}]: ")?;
    writer.flush()?;
    Ok(match read_line(reader)? {
        Some(line) if !line.trim().is_empty() => line.trim().to_string(),
        _ => name_default.to_string(),
    })
}

/// Ask for a site's engine. `None` after three answers that are not one, or at the end of input: there is no default
/// engine, so the caller refuses rather than guess.
pub fn ask_engine(
    reader: &mut impl BufRead,
    writer: &mut impl Write,
) -> io::Result<Option<SiteEngine>> {
    for _ in 0..3 {
        write!(writer, "Site engine (astro, jekyll): ")?;
        writer.flush()?;
        let line = match read_line(reader)? {
            Some(line) => line,
            None => return Ok(None),
        };
        match SiteEngine::parse(line.trim().to_lowercase().as_str()) {
            Some(engine) => return Ok(Some(engine)),
            None => writeln!(writer, "Please answer astro or jekyll.")?,
        }
    }
    Ok(None)
}

fn ask_yes_no(
    reader: &mut impl BufRead,
    writer: &mut impl Write,
    question: &str,
    default: bool,
) -> io::Result<bool> {
    let hint = if default { "[Y/n]" } else { "[y/N]" };
    // Three attempts, then the default. A prompt must never become a loop that cannot be escaped.
    for _ in 0..3 {
        write!(writer, "{question} {hint}: ")?;
        writer.flush()?;
        let line = match read_line(reader)? {
            Some(line) => line,
            // End of input: take the default rather than hang or fail.
            None => return Ok(default),
        };
        match line.trim().to_lowercase().as_str() {
            "" => return Ok(default),
            "y" | "yes" => return Ok(true),
            "n" | "no" => return Ok(false),
            _ => writeln!(writer, "Please answer y or n.")?,
        }
    }
    Ok(default)
}

fn read_line(reader: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut line = String::new();
    if reader.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    Ok(Some(line))
}

// --- Output --------------------------------------------------------------

struct Made<'a> {
    target: &'a Path,
    name: &'a str,
    kind: &'a str,
    key: Option<&'a Key>,
    plan: &'a Plan,
    git: bool,
}

fn report(made: &Made<'_>, style: Style) -> Result<()> {
    let what = match made.kind {
        "ssg" => "site",
        kind => kind,
    };
    println!(
        "  {} {} in {}  {}",
        style.good(&format!("created {what}")),
        made.name,
        made.target.display(),
        style.dim(match made.key {
            Some(_) => "encrypted",
            None => "plaintext",
        })
    );
    println!();
    match made.key {
        Some(key) => key.report(style),
        None if made.kind == "journal" => {
            println!("  A plaintext journal is readable by anyone who can read the repository.")
        }
        None => {}
    }
    if made.kind == "journal" {
        println!(
            "  {}",
            style.dim("`fjord new` with no path writes today's entry.")
        );
    }
    println!("  {}", style.dim("README.md explains the layout."));
    Ok(())
}

fn render_json(made: &Made<'_>) -> String {
    let document = serde_json::json!({
        "tool": concat!("fjord ", env!("CARGO_PKG_VERSION")),
        "path": made.target.display().to_string(),
        "name": made.name,
        "kind": made.kind,
        "encrypted": made.key.is_some(),
        "recipient": made.key.map(|key| key.recipient.clone()),
        "identity": made.key.map(|key| key.identity.clone()),
        "identityCreated": made.key.is_some_and(Key::created),
        "repositoryId": made.plan.repository_id,
        "createdAt": made.plan.created_at,
        "files": made.plan.paths(),
        "git": {
            "initialised": made.git,
            "branch": if made.git { Some(DEFAULT_BRANCH) } else { None },
        },
    });

    serde_json::to_string_pretty(&document).unwrap_or_else(|_| "{}".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Drive a prompt the way a terminal would, without needing one.
    fn name_of(input: &str, default: &str) -> String {
        let mut reader = Cursor::new(input.as_bytes().to_vec());
        ask(&mut reader, &mut Vec::new(), default).expect("ask")
    }

    fn yes(input: &str, default: bool) -> (bool, String) {
        let mut reader = Cursor::new(input.as_bytes().to_vec());
        let mut written = Vec::new();
        let answer = ask_yes_no(&mut reader, &mut written, "Encrypt?", default).expect("ask");
        (answer, String::from_utf8_lossy(&written).to_string())
    }

    #[test]
    fn empty_answers_take_the_defaults() {
        assert_eq!(name_of("\n", "my-documents"), "my-documents");
        let (answer, prompt) = yes("\n", true);
        assert!(answer);
        assert!(prompt.contains("[Y/n]"));
        let (answer, prompt) = yes("\n", false);
        assert!(!answer);
        assert!(prompt.contains("[y/N]"));
    }

    #[test]
    fn a_name_can_be_given_and_is_trimmed() {
        assert_eq!(name_of("Research notes\n", "x"), "Research notes");
        assert_eq!(name_of("  Notes  \n", "x"), "Notes");
        assert_eq!(name_of("   \n", "x"), "x");
    }

    #[test]
    fn encryption_can_be_chosen_either_way() {
        for input in ["n\n", "N\n", "no\n", "NO\n"] {
            assert!(!yes(input, true).0, "{input:?}");
        }
        for input in ["y\n", "yes\n", "Y\n"] {
            assert!(yes(input, false).0, "{input:?}");
        }
    }

    #[test]
    fn a_nonsense_answer_is_re_asked_and_three_take_the_default() {
        let (answer, prompts) = yes("maybe\nn\n", true);
        assert!(!answer);
        assert!(prompts.contains("Please answer y or n."));
        // A prompt must not become an inescapable loop.
        assert!(yes("what\neh\nhmm\n", true).0);
    }

    #[test]
    fn end_of_input_takes_the_default() {
        assert_eq!(name_of("", "my-documents"), "my-documents");
        assert!(yes("", true).0);
    }

    #[test]
    fn a_directory_name_becomes_the_repository_name() {
        assert_eq!(default_name(Path::new("/tmp/my-documents")), "my-documents");
        assert_eq!(default_name(Path::new("my-documents/")), "my-documents");
    }

    #[test]
    fn an_existing_git_directory_does_not_block_scaffolding() {
        let temp = tempfile::tempdir().expect("temp");
        std::fs::create_dir(temp.path().join(".git")).expect("mkdir");
        assert!(matches!(unscaffoldable(temp.path()), Ok(None)));
    }

    #[test]
    fn a_non_empty_directory_is_refused() {
        let temp = tempfile::tempdir().expect("temp");
        std::fs::write(temp.path().join("notes.md"), "hello").expect("write");
        match unscaffoldable(temp.path()) {
            Ok(Some(problem)) => assert!(problem.contains("not empty"), "{problem}"),
            other => panic!("expected a refusal, got {other:?}"),
        }
    }
}

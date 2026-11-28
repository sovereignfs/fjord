# fjord

The reference toolchain for the [Fjord](https://github.com/sovereignfs/fjord/blob/main/docs/specs/Fjord.spec.md) repository
format — a way to keep your documents in a Git repository you control, with
optional end-to-end encryption using [age](https://age-encryption.org/v1).

`fjord verify` decides whether a repository conforms to the specification.
Everything else in this tool is convenience; that command is the point.

## Install

Every build comes from a
[GitHub release](https://github.com/sovereignfs/fjord/releases). The
installers below are themselves release assets, so there is no other host
involved and nothing to trust beyond GitHub and this repository. This
repository also releases other things, so the CLI's releases are tagged
`fjord-cli-vX.Y.Z`, and only a CLI release is ever marked *Latest*: that is
what keeps the `latest` links below pointing at the CLI.

```bash
# macOS / Linux, with Homebrew
brew install sovereignfs/tap/fjord

# macOS / Linux, without it
curl --proto '=https' --tlsv1.2 -LsSf \
  https://github.com/sovereignfs/fjord/releases/latest/download/fjord-cli-installer.sh | sh

# Windows
powershell -c "irm https://github.com/sovereignfs/fjord/releases/latest/download/fjord-cli-installer.ps1 | iex"

# From source, from crates.io (the command is `fjord`; the package is `fjord-cli`)
cargo install fjord-cli

# From source, from the repository's latest commit
cargo install --git https://github.com/sovereignfs/fjord fjord-cli
```

Or take the archive for your platform straight from the
[releases page](https://github.com/sovereignfs/fjord/releases/latest)
and put `fjord` on your `PATH`. Every archive is published with a
`.sha256` checksum beside it, and `sha256.sum` covers the whole release.
Every archive also carries the licence and the README.

Builds are produced for macOS (Apple silicon and Intel), Linux (x86-64 and
arm64) and Windows (x86-64).

The Homebrew formula lives in the tap
[`sovereignfs/homebrew-tap`](https://github.com/sovereignfs/homebrew-tap) and is
written by the release workflow, so it is always the latest release. It installs
the same prebuilt archive as the shell installer, with its checksum, and builds
nothing from source. Homebrew holds one version of a formula; for an older one,
use the release archives above.

Linux builds are statically linked against musl, so one binary works on any
distribution — checked on every push, by inspecting the binary and then
running it.

Building from source needs Rust 1.89 or newer. That is not a style
preference: `time`, `ignore`, `age`'s own dependencies and the YAML library require it.

`cargo install fjord-cli` builds the release published on [crates.io](https://crates.io/crates/fjord-cli) (from 0.4.0). Mind the name: a
different crate called `fjord` exists, and `cargo install fjord` would install that one.

**You do not need `age` installed.** Fjord links the age implementation
directly. Install the `age` CLI only if you want to decrypt files by hand —
which you can, and which is the whole point of the format.

## Quick start

```bash
fjord init my-documents --encrypt   # makes your identity if you have none, outside the repository
cd my-documents
fjord new Inbox/first               # an encrypted document, opened in your editor
git remote add origin git@github.com:you/Fjord.git
fjord sync                          # commits, pushes, and sets up tracking
```

Leave `--encrypt` out for a plaintext drive.

## Commands at a glance

Each command has its own section below. Every command takes the options listed under [Options every command takes](#options-every-command-takes).

| Command | What it does |
| --- | --- |
| `fjord init` | Creates a repository, runs `git init` and makes the first commit. Of a kind: a drive (the default), a journal, or a site (`--kind`). |
| `fjord verify` | Checks the repository against the specification and reports coded diagnostics. Changes nothing, unless `--fix` repairs `fjord.json`. |
| `fjord status` | Repository health and sync state. |
| `fjord new` | Creates a document with valid frontmatter. In a journal or a site, with no path, it writes today's entry or a new post where the kind files it. |
| `fjord open` | Decrypts a document, opens your editor, and re-encrypts only if it changed. |
| `fjord ls` | Lists documents and other files. |
| `fjord grep` | Searches document contents, encrypted ones included. |
| `fjord encrypt` | Encrypts a file in place inside an encrypted repository or vault, checks a decrypted one back in (`fjord encrypt .` for a version 2 repository), or (`--permanent`) encrypts a plaintext one for good. |
| `fjord decrypt` | Decrypts a file to stdout, decrypts a whole repository (`fjord decrypt .`) or vault in place to edit it, or (`--permanent`) makes it plaintext. |
| `fjord key` | Makes and shows an identity; replaces a version 2 repository's key; adds, lists and removes a version 1 vault's recipients. |
| `fjord rekey` | Re-encrypts a whole vault to its current recipients. |
| `fjord vault` | Creates and lists vaults, plaintext or encrypted. |
| `fjord export` | Decrypts a vault into a plain directory. |
| `fjord import` | Brings a directory of files into a vault as documents. |
| `fjord sync` | Pulls, resolves conflicts by decrypting and merging, and pushes. Both sides survive an unresolvable merge. |

**What it does not do.** The CLI makes and checks repositories of each kind, but it does not change a repository's kind (edit `fjord.json`, then `fjord verify`), list a journal by date or tag, build or preview a site, show a build's status, or publish. The first three are in Fjord Web. Publishing is the git host's: Fjord never deploys. It also cannot import an existing Astro or Jekyll site as one, because a site's content has to be in a root vault.

**Keeping this page true.** `tests/readme_commands.rs` fails when a command, a subcommand or a flag that `fjord --help` reports is not written about here, so adding one to the CLI means documenting it in the same change.

### Options every command takes

| Option | Effect |
| --- | --- |
| `-C, --repo <path>` | Repository root. Defaults to the nearest ancestor containing `fjord.json`. |
| `--identity <path>` | The age identity file (also `FJORD_IDENTITY`). A key is never passed as an argument. |
| `--no-input` | Never prompt. A prompt becomes a usage error (exit `2`), never a hang. |
| `--json` | Machine-readable output, for the commands that report. |
| `-q, --quiet` | Suppress informational output. Errors still print. |

## Commands

### Version 2 repositories

A repository whose `fjord.json` says `"fjord": 2` has no vaults: it is encrypted as a whole, to one key, or not at all (spec
§2, §6). `verify`, `ls`, `grep`, `status`, `new`, `open`, `encrypt`, `decrypt`, `sync` and `key new`, `show` and `replace`
work in it. `rekey`, `vault`, `key add`, `list` and `remove`, `export`, `import` and `verify --fix` are for version 1 and
refuse it. `fjord init` makes version 2.

Writing to an encrypted one needs your identity (`--identity`, or `~/.config/fjord/identity.txt`), holding the repository's
recipient: what is written can then be read back, and is written to no other key. A commit Fjord makes there refuses while
any file is in the clear, a `.gitignore` below the root among them.

### `fjord init [path]`

Creates a conforming repository of format version 2: one `fjord.json`, no vaults, encrypted as a whole to one key or not
at all. It initialises git on `main` and makes the first commit, and writes a `README.md` that says what the repository
is, so that it is understood by anyone who clones it without Fjord.

**It never writes over existing files.** The target must not exist, be empty, or contain nothing but a `.git` directory —
so `git init && fjord init` works, and `fjord init` over your notes does not. To make a repository of a directory that
already has files, use [`--adopt`](#adopting-a-directory-that-already-has-files).

A drive is plaintext unless `--encrypt` is given, and starts with a `welcome.md`. A journal is encrypted unless
`--no-encrypt` is given. A site is never encrypted.

| Flag | Effect |
| --- | --- |
| `--name <text>` | Repository display name. Defaults to the directory name. |
| `--encrypt` | Encrypt the repository to your key. Refused for a site. |
| `--no-encrypt` | Keep it plaintext: for a journal, which is encrypted otherwise. Refused for a site. |
| `--kind <kind>` | `drive` (the default), `journal` or `ssg`. See [Repository kinds](#repository-kinds). |
| `--engine <engine>` | `astro` or `jekyll`, for `--kind ssg`. |
| `--adopt` | Make a repository of a directory that already has files. See [Adopting](#adopting-a-directory-that-already-has-files). |
| `--content <dir>` | With `--adopt`: the folder that holds the content, at any depth (`src/content`). |
| `--encrypt-existing` | With `--adopt`: encrypt a directory that already has files in it, through a checkout. |
| `--no-git` | Skip `git init` and the first commit. |
| `--no-input` | Never prompt; take every default. |
| `--json` | Machine-readable summary of what was created. |

**The key.** An encrypted repository is made for the first key of the identity given with `--identity <path>` (or
`--identity -`, on stdin), else of the default identity, `~/.config/fjord/identity.txt`; if there is none, one is made
there, readable only by you. The identity is saved before anything of the repository is written, is never put inside a
Fjord repository (spec §11.3), and an existing one is never replaced. **Back it up: there is no recovery service**, and
without it nothing in the repository can be read. A plaintext repository needs no identity, and ignores one.

`fjord.json` records `"generator": "fjord <version>"` — the version of the binary that ran, the same string
`fjord --version` prints. It is useful for working out which version made a repository. Two things to know about it: it
is written once, by `init`, and never updated, so it names the creator and not the last tool to touch the repository; and,
like the rest of `fjord.json`, it is visible to anyone who can read the repository, including the git host, so it tells
them which version you run (spec §11.2).

On a terminal it asks for the repository name and whether to encrypt, writing the prompts to stderr so `--json` on stdout
stays parseable. Anywhere else — a pipe, a CI job, or with `--no-input` — it takes the defaults without asking.

#### Repository kinds

A repository's kind (spec §3.1, `"kind"` in `fjord.json`) says what it is for, and so how a client such as Fjord Web
presents it. It changes no file's meaning: every repository can still be read as a drive, and `fjord verify` does not fail
a kind it does not know.

- **`drive`** is files and folders. No `kind` is written.
- **`journal`** is dated entries at the root, **encrypted unless `--no-encrypt` is given**: a journal is personal (spec
  §3.1). Encrypted, its files are named by id inside a tar container, and entries are filed in a folder for each day,
  whose names are not encrypted, so the days with entries can be seen (spec §11.2). `fjord new` with no path writes
  today's entry, dated now in this machine's time zone (spec §8.1 keeps the local offset), at `YYYY-MM-DD/hh-mm.md`.
- **`ssg`** is a static site: its posts in `content/`, which `fjord.json` names as the content, and the engine's own
  project around it: `package.json`, `astro.config.mjs` and `src/` for Astro, or `_config.yml`, `Gemfile` and `_layouts/`
  for Jekyll, set up to read their posts from `content/`. A site is never encrypted, because a site is published.
  `--engine` is required; on a terminal `init` asks for it.

A flag for another kind (`--engine` without `--kind ssg`, `--encrypt` with `--kind ssg`) is refused rather than ignored.
Exits `2`. `--vault`, which made version 1 vaults, is refused and says what replaced it.

#### Adopting a directory that already has files

`fjord init --adopt [path]` turns a directory you already have into a Fjord repository (RFC 0002). It **writes over
nothing**: it adds `fjord.json` and lines at the end of `.gitattributes` (spec §9's merge guard) and, where the repository
is encrypted, `.gitignore` (§6.5's guard). It never moves, renames or rewrites a file, and it writes no starter note or
`README.md`.

- **The content** is the whole directory, or the folder `--content` names, at any depth (`--content src/content`).
- **A site** (`--kind ssg`) is found from its engine's files: `astro.config.*` means Astro, whose content is
  `src/content`; `_config.yml` means Jekyll, whose posts are `_posts`. Anything else needs `--engine` and `--content`.
  The engine's own files and the posts are not touched, and a site is never encrypted.
- **Git.** In a git repository it does not run `git init`, and its commit holds **only the files it wrote**: your
  uncommitted work stays uncommitted. Otherwise it makes the repository and commits those files only. `--no-git` skips
  both.
- **A journal** adopted into a directory with no files is encrypted, as a new one is. One that already holds notes is yours
  to decide: `--no-encrypt` leaves them readable as they are, and `--encrypt-existing` encrypts them. With neither, `init`
  exits `2` and writes nothing.
- **`--encrypt-existing`** makes the repository encrypted over the files already in it. They are plaintext until they are
  checked in, so it begins a **checkout** (spec §6.6) before it writes anything, and makes **no commit**: nothing can be
  committed until `fjord encrypt .` encrypts every file, checks each reads back, and removes the plaintext. **git's history
  keeps every version already committed**, readable by anyone who can read the repository (spec §11.4); only a new
  repository, or rewriting history, removes them. `README.md` stays readable, and nested `.gitignore` and
  `.gitattributes` files are encrypted with the rest. It says all of this first. It is refused while changes are staged,
  while git ignores files there, and where there is a symbolic link, an `.age` file or another git repository inside.

A directory that already has a `fjord.json`, a content folder that is not there, and a flag for another kind are refused,
writing nothing. Exits `2`.

If git itself fails — most often because `user.name` and `user.email` are unset — the repository is still created, and the
error says so along with how to finish the commit by hand. Exits `3`.

### `fjord verify`

Checks the repository against the specification and reports coded
diagnostics. Mutates nothing.

```
$ fjord verify
  ✓ fjord.json          format version 1
  ✓ Public              plaintext · 12 docs · 3 files
  ✗ Private             2 problems

    Private/Inbox/notes.md
      E201  plaintext file in an encrypted vault
    Private/Projects/01jag7q2m5x3v8kdqz9r4t6yhb.age
      E305  container is "none" but fileNaming is "id"

  2 errors, 0 warnings
```

`✓` conforms, `⚠` warnings only — which still exits `0` — and `✗` at least
one error.

| Flag | Effect |
| --- | --- |
| `--json` | Machine-readable output. For CI. |
| `--fix` | Repair `fjord.json` where it disagrees with the disk — see [What `--fix` does](#what---fix-does). |
| `--vault <name>` | Check one vault, by directory or by label. Version 1 repositories only. |
| `--strict` | Treat warnings as errors. |

Exits `0` when conforming, `1` when any error is found. Warnings alone do not
change the exit code unless `--strict` is given.

A repository of a kind other than `drive` names it on the first line
(`format version 1 · journal`), and `--json` reports it as `repositoryKind`, `"drive"` when
none is declared. In version 1, a journal or site without exactly one vault is `E111`, and a site that is
encrypted is `E112`.

#### Version 2 repositories

`verify` checks a repository of **format version 2**, one `fjord.json` and no vaults (spec §2–§12), and says what it holds on its
one line:

```
$ fjord verify
  ✓ fjord.json          format version 2 · journal · encrypted · 2 files

  0 errors, 0 warnings
```

`--json` then adds `repository` (whether it is encrypted, its file naming and content, and how many Docs and files) and an empty
`vaults`.

The `--json` shape is published API, specified by
[`schema/verify.schema.json`](https://github.com/sovereignfs/fjord/blob/main/schema/verify.schema.json) and checked against
it on every test run.

### `fjord encrypt <path>`

Given a **vault**, this checks a [checkout](#working-on-a-whole-vault) back
in. Given a file, it encrypts one file in place inside an encrypted vault: `notes.md` becomes
`notes.md.age`, and the plaintext is removed. This is the repair for a file
that should never have been in the clear in a vault — the `E201` case.

The payload is read back and checked before the plaintext is deleted. When
one of your identities is among the vault's recipients, that check is a full
round trip and the recovered bytes are compared with the original; otherwise
only the header is parsed, and the command says so.

| Flag | Effect |
| --- | --- |
| `--keep` | Leave the plaintext in place. It then sits in the clear inside an encrypted vault, which `fjord verify` reports as `E201`. Not for a vault. |
| `--dry-run` | Vault only: say what would be re-encrypted, added and removed, and change nothing. |
| `--yes`, `-y` | Vault only: do not ask before removing the payloads of documents deleted while the vault was decrypted. |
| `--discard` | Vault only: throw the decrypted copies away without saving them, and end the checkout. |
| `--permanent` | Vault only: make a **plaintext** vault an encrypted one, for good. See [Making a vault encrypted or plaintext for good](#making-a-vault-encrypted-or-plaintext-for-good). |
| `--recipient <key>` | With `--permanent`: an age **public** key to encrypt to. Repeat for several. Without one, your identity's own. |
| `--commit` | With `--permanent`: commit the vault, and only what the conversion changed. |

The three checkout flags are explained in [Working on a whole vault](#working-on-a-whole-vault); the last three, below.

Refused if the vault has no recipients: spec §6.2 requires a client to
refuse rather than store plaintext.

In a [version 2 repository](#version-2-repositories) the payload is written to the repository's one recipient, so your
identity has to hold its key, and in a repository that names files by id the payload takes the document's id. The four files
kept in the clear (`fjord.json`, `.gitignore`, `.gitattributes`, the root `README.md`) are not encrypted.

### `fjord decrypt <path>`

Writes the plaintext of one file to **stdout**, so decrypted content never
lands in the repository by accident.

| Flag | Effect |
| --- | --- |
| `--out <path>` | Write to a file instead. Refused if it would land inside an encrypted vault (spec §6.5). |
| `--permanent` | Vault only: make an **encrypted** vault a plaintext one, for good. See [Making a vault encrypted or plaintext for good](#making-a-vault-encrypted-or-plaintext-for-good). |
| `--yes`, `-y` | With `--permanent`: do not ask first. |
| `--commit` | With `--permanent`: commit the vault, and only what the conversion changed. |

```bash
fjord decrypt Private/notes.md.age            # to stdout
fjord decrypt Private/notes.md.age -o ~/notes.md
```

Give it a **vault** instead of a file and it starts a checkout — see
[Working on a whole vault](#working-on-a-whole-vault). That is temporary: the vault **stays encrypted**, you edit its documents
as plaintext, and `fjord encrypt <vault>` puts it back. **Nothing commits or syncs until you have.** To make a vault
plaintext for good, add `--permanent`.

#### Making a vault encrypted or plaintext for good

```bash
fjord encrypt Private --permanent --commit    # plaintext → encrypted, one command
fjord decrypt Private                         # edit it: decrypted beside the payloads, still an encrypted vault
fjord encrypt Private                         # … and check it back in
fjord decrypt Private --permanent --commit    # encrypted → plaintext, for good
```

By default `fjord decrypt <vault>` and `fjord encrypt <vault>` are the checkout: they change nothing about **what the vault
is**. `--permanent` is the only thing that does, and it is never the default.

**`fjord encrypt <vault> --permanent`** needs a plaintext vault, and the identity that will open it (`--identity`, or the default at
`fjord key new`'s path). It encrypts to the keys given with `--recipient`, or, with none, to your identity's own public key. It then:

- writes the vault's recipients file and its plaintext guard `.gitignore`, and makes its manifest an encrypted one's: the vault keeps
  its id and every field it has, known or not;
- encrypts every file, **proves each payload opens to what it was made from**, and only then removes the plain files: it is a
  checkout that begins empty and is checked in at once (spec §6.6, §6.7), so nothing can commit the plaintext in between;
- with `--commit`, commits the vault, and what it changed outside it (`.gitattributes` gains the §9 merge guard), as
  `Encrypt vault <name>`, and nothing else you had staged.

It asks first, and with `--no-input` or no terminal that is a usage error unless you pass `--yes`, because **encrypting does not
unpublish anything**: what was committed in the clear stays in the repository's history, and anyone who cloned it has it. It refuses a
site's content (never encrypted, spec §3.1), a vault that is already encrypted, a vault with a checkout, and a vault that already has a
`recipients.txt` or a `.gitignore` of its own. If a step fails after the vault became an encrypted one, the vault is a checked-out
encrypted vault, and the message says to finish with `fjord encrypt <vault>`.

**`fjord decrypt <vault> --permanent`** needs an encrypted vault and an identity that opens it. It decrypts every document before
writing any, then makes the manifest a plaintext one's, removes the encrypted copies, the recipients file and the guard, and ends the
checkout. Plaintext is never removed, so an interruption leaves the files readable. It asks first, because the files become readable by
anyone who can read the repository and stay in its history once committed; the encrypted copies stay there too. `--commit` records it
as `Decrypt vault <name>`. A journal is encrypted by default (spec §3.1), and decrypting one is allowed, with that question.

`--recipient`, `--yes` and `--commit` mean something only with `--permanent`, and are refused without it; `--permanent` is refused for
a single file.

In a [version 2 repository](#version-2-repositories) a payload is read the same way. `--out` is refused anywhere inside an
encrypted repository, this one or another.

### Working on a whole vault

Editing an encrypted vault one document at a time is slow, and editors and
note applications expect the files to be where they belong. So you can check
a vault out:

```bash
fjord decrypt Private       # every document is decrypted beside its .age file
# … edit, add and delete files with any tool …
fjord encrypt Private       # check it back in
fjord sync
```

`notes.md.age` becomes `notes.md` in the same directory. The `.age` files
stay exactly as they were until check-in, and the vault's `.gitignore` keeps
the decrypted copies out of every `git add`, so even a plain `git commit`
cannot pick them up.

**This is the one place Fjord writes plaintext into an encrypted vault**
(spec §6.6), so it is fenced in:

- It only happens when you run `fjord decrypt <vault>`. Nothing else starts
  one.
- It refuses if the vault's guard `.gitignore` is missing (`E208`), if the
  vault already holds a file in the clear, or if it is already checked out.
- Every document is decrypted before any file is written, and a record of
  the checkout is written *before* the first one, under `.fjord/local/`
  (which git ignores).
- **While a vault is checked out, nothing commits or syncs: `fjord sync`, `rekey`, `open --commit`,
  `vault add --commit` and `--permanent` refuse**, for any vault in the repository, and say how to finish. `fjord status` and
  `fjord verify` show it too; `verify` still reports the files in the clear
  as `E201`, because they are.
- Decrypted files are created owner-only. Anything with access to the
  directory can read them until you check the vault back in.
- `fjord open` refuses a document in a checked-out vault: two copies of one
  document is how edits get lost.

`fjord encrypt <vault>` then:

- re-encrypts **only** the documents you changed (an untouched payload is
  left byte for byte as it was, so git sees no churn);
- encrypts new files, and removes the encrypted copies of files you deleted
  — **after listing them and asking** (`--yes` to skip the question; with
  `--no-input` it is a usage error without it). Git history still has them;
- removes editor and system files (`.DS_Store`, `*~`, `*.swp`, …) rather
  than encrypting them;
- checks that every payload it wrote decrypts to the document it was made
  from, and only then removes the plaintext and ends the checkout;
- **changes nothing at all** unless all of that can succeed, and refuses if a
  payload changed on disk since you decrypted (a pull, say) rather than
  overwrite it.

In an `id`-named vault a document keeps its payload name, which is its id, so
renaming a file in your editor is an edit of the same payload. A new Markdown
file that already carries an `id` is stored under it.

| Flag | Effect |
| --- | --- |
| `--dry-run` | Say what would be re-encrypted, added and removed, and change nothing. |
| `--yes` | Do not ask before removing the payloads of deleted documents. |
| `--discard` | Throw the decrypted copies away without saving them, and end the checkout. Asks first. |

If `fjord decrypt <vault>` is interrupted, the record says so, and check-in
refuses (the files that were never written would otherwise look deleted). Run
`fjord encrypt <vault> --discard`, then decrypt again; your payloads were
never touched.

#### A whole version 2 repository

In a [version 2 repository](#version-2-repositories) the repository takes the vault's place, named `.`:

```bash
fjord decrypt .                          # check it out: every payload decrypted beside itself
fjord encrypt .                          # check it in (--dry-run, --yes, --discard as above)
fjord encrypt . --permanent              # make a plaintext repository an encrypted one
fjord decrypt . --permanent              # make an encrypted one plaintext
```

The checkout keeps the same rules. A payload that decrypts to a `.gitignore` or `.gitattributes` stays encrypted, since the
file would change what git ignores, and a checkout git would still see any decrypted file of is undone.

`--permanent` encrypts to one key: your identity's, or the one `--recipient` names, which one of your identities has to hold.
`README.md` stays readable. Nested `.gitignore` and `.gitattributes` files are encrypted with the rest and stop applying, and
it says so first. It is refused while changes are staged, while git ignores files there (they would be committed,
encrypted), where there is a symbolic link, an `.age` file or another git repository inside, and for a site. `--commit`,
either way, needs a clean working tree. What was committed in the clear stays in the history.

### `fjord open <path>`

Decrypts a document to a private temporary file **outside the repository**,
opens your editor, re-encrypts when you are done, and shreds the temporary
copy.

This is how you use vim, VS Code, Obsidian or anything else on an encrypted
document without ever leaving plaintext in the repository.

```bash
fjord open Private/notes.md          # the `.age` is implied
fjord open Private/notes.md --commit
```

| Flag | Effect |
| --- | --- |
| `--editor <cmd>` | Editor to use. Overrides `$VISUAL` and `$EDITOR`. |
| `--commit` | Commit the re-encrypted document after a successful edit. |

- **GUI editors that fork on launch need to block.** Fjord appends `--wait`
  for editors it recognises (`code`, `code-insiders`, `codium`, `subl`,
  `sublime_text`, `zed`, `mate`); for anything else, include the flag
  yourself: `EDITOR="yourapp --wait"`.
- **If the content did not change, nothing is re-encrypted.** Merely reading
  a document does not create a new commit — which matters more than it
  sounds, because `age` output is non-deterministic, so a pointless
  re-encrypt writes a whole new object Git cannot delta-compress.
- **Interrupting the session cleans up.** `Ctrl-C` or `SIGTERM` shreds the
  decrypted file and releases the lock before exiting.
- **One session per document.** A second `open` of the same file is refused
  rather than letting one set of edits silently overwrite the other. The
  lock lives under `/.fjord/local/`, which is never committed.
- If your editor exits with an error but the document changed, the change is
  still saved: a GUI editor's exit code is not a reliable signal, and
  discarding your work on the strength of one would be worse.

A session is refused before anything is decrypted if the vault has no
recipients, since the edit could not be saved.

Shredding is best-effort on SSDs and copy-on-write filesystems; the operating
system may retain blocks regardless.

In a [version 2 repository](#version-2-repositories) the repository is the one thing that is encrypted or not. An encrypted
file left in a plaintext one is refused: an editor saving it would destroy it.

### `fjord new [path]`

Creates a Fjord Doc with valid frontmatter — a fresh ULID, `created`, and a
`title` — then opens it for editing. In an encrypted vault the document is
built in memory and written encrypted: the plaintext never touches the vault,
not even for the instant between creating a file and encrypting it.

`.md` is added if you leave it off. Another extension is refused, since a
PDF cannot carry frontmatter — bring those in with `fjord encrypt`.

There is one kind of Fjord Doc (spec §8.4): a `.fj.md` name is an ordinary
`.md` name, and how a client edits a Doc is its repository's kind's business,
not the name's. (`--document`, which named a file `*.fj.md`, is gone.)

Names are checked against the path rules of spec §5 *before* anything is
written, so a document that could not be checked out on Windows or macOS is
never created in the first place.

| Flag | Effect |
| --- | --- |
| `--title <text>` | Set the title. Defaults to the file stem (without `.md`). |
| `--no-edit` | Create the file without opening an editor. |
| `--draft` | For a post made in a site with no path: a draft, not for the site yet (Astro: `draft: true`; Jekyll: a file in `_drafts`). |
| `--date <date>` | For a journal entry made with no path: its `date`, RFC 3339 with an offset. Defaults to now. |

**In a journal the path may be left out** (`fjord new --title "Morning run"`): the new entry is dated
now, at this machine's offset from UTC, and filed by that date, `journal/2026/11/02/0814-morning-run.md`,
or at the vault's root in an encrypted journal. Its title becomes the end of its name. A second entry
in the same minute takes a number. Where the system will not say its offset, the entry is dated in UTC
and `new` says so. Anywhere else a path is required, and leaving it out exits `2`.

Paths in `open`, `encrypt`, `decrypt` and `new` may be given relative to the
working directory or to the repository root, whichever resolves — so `-C` and
shell completion both work.

In a [version 2 repository](#version-2-repositories): a Doc goes anywhere in an encrypted repository, and inside the content
directory of a plaintext one. An encrypted repository is written with your identity, which has to hold its key. A name
already taken in the folder is refused, also where files are named by id; an entry made without a path takes a number.

### `fjord ls [path]`

Lists Docs and vault files. At the repository root each vault is one line;
inside a vault, subdirectories collapse into one row unless you pass `-R`.
Payloads are listed under their document name, so you never have to think
about `.age`.

A plain listing reads **no** document contents, so it needs no identity: in
a `fileNaming: "plain"` vault the names are already visible to anyone who
can read the repository. `--long` and `--json` do read frontmatter, which in
an encrypted vault means decrypting every Markdown file in scope — without
an identity they list what they can and say what they could not read.

| Flag | Effect |
| --- | --- |
| `--json` | Machine-readable output. A Fjord Doc has `"kind": "doc"`; a Markdown file with no valid `id` is `"file"`. |
| `--long` | Show size, date, and for a Fjord Doc its id and title. |
| `-R`, `--recursive` | Recurse into subdirectories. |

In a [version 2 repository](#version-2-repositories) there are no vaults: `ls` lists the repository, which in a plaintext one is
its content directory, and in an encrypted one every file but the four kept in the clear.

### `fjord grep <pattern> [path]`

Searches document contents. In an encrypted vault this decrypts every file
to search it, so expect it to be slower than `grep` on plaintext. Decrypted
content is held in memory and never written anywhere.

The pattern is a **literal substring, not a regular expression** — a regex
engine is not among this project's dependencies, and promising regex syntax
while implementing substring matching would be worse than saying which it
is.

| Flag | Effect |
| --- | --- |
| `-i`, `--ignore-case` | Case-insensitive. |
| `--json` | Machine-readable output, with a match count. |

Unlike `grep(1)`, **no matches is not an error**: exit `1` means "problems
found in the repository" throughout this tool, and a search that found
nothing is not a problem. Encrypted vaults your identity cannot open are
skipped with a note on stderr, not silently.

In a [version 2 repository](#version-2-repositories) the whole repository is searched. In an encrypted one only payloads are:
a file in the clear is no document there, and `grep` names it as skipped.

### `fjord status`

Repository health and sync state: vault summary, pending git changes,
commits to push or pull, unresolved conflicts, and whether `fjord verify`
would report anything.

An encrypted vault's summary gives no document count, deliberately: nothing
is decrypted to produce it, so a Doc is indistinguishable from any other
file. `fjord ls --long` reads frontmatter and can tell you.

| Flag | Effect |
| --- | --- |
| `--json` | Machine-readable output. |

For a [version 2 repository](#version-2-repositories) the summary is one line for the repository, and `--json` carries it as
`repository`.

### `fjord sync`

Pulls, resolves conflicts, pushes.

```
$ fjord sync
  committed Sync local changes
  ↓ pulled 2 commits
  ⚠ Private/Inbox/groceries.md.age changed on both sides — merged
  ↑ pushed 2 commits
```

**This cannot be `git pull`.** Git cannot merge ciphertext, and spec §9.1
says clients must not ask it to: a textual three-way merge of two age
payloads produces a file that is neither side and decrypts to nothing. So
`.gitattributes` sets `*.age -merge`, which makes Git stop at a conflicting
payload instead of mangling it, and Fjord resolves it by **decrypting both
sides and their merge base, merging the plaintext, and re-encrypting.**
Plaintext vaults take the same path, so there is one implementation rather
than two.

Local changes are committed first — that is what "sync" means — and the
first sync after `git remote add` pushes and sets up branch tracking, so you
never need `git push -u` by hand.

**A merge is never left half done.** If a conflict cannot be resolved at all, `sync` undoes the whole merge: your files are
as you committed them, theirs are on the remote, and nothing is pushed. And while a merge is unfinished in the repository
(an interrupted `sync`, or one started with `git`), `sync` refuses and commits nothing: a commit then would keep one side of
a conflict and drop the other. Finish it, or `git merge --abort`, and run `sync` again.

| Flag | Effect |
| --- | --- |
| `--no-push` | Commit and pull, but do not push. |
| `--message <text>` | Commit message for local changes. Defaults to "Sync local changes". |

In a [version 2 repository](#version-2-repositories) a merged document is encrypted to the recipient of the **merged**
`fjord.json`. `sync` refuses an encrypted repository whose `.gitattributes` lets git merge `.age` files, and it undoes the
merge, committing and pushing nothing, when:

- one side changed whether the repository is encrypted, or to which format version;
- a file kept in the clear (`fjord.json`, `.gitignore`, `.gitattributes`, the root `README.md`) changed on both sides and does
  not merge as text (theirs is kept in `.fjord/local/conflicts/`);
- the key was replaced on one side and none of your identities holds the new one;
- the merged repository would hold a file in the clear.

Where the key was replaced on one side, what the other side wrote meanwhile is encrypted again to the new one, and `sync`
says which files.

### When a merge cannot complete

**Neither version is ever discarded.** Yours stays exactly where it was, and
theirs is written alongside it as a new Doc with a fresh `id` — the remedy
spec §9.1 gives. The fresh id matters: two files sharing one id would
resolve a conflict by creating an `E401`.

```
  ✗ conflict Private/Inbox/groceries.md.age
    both sides changed the same lines
    your version is unchanged at Private/Inbox/groceries.md.age
    theirs is kept alongside it at Private/Inbox/groceries.conflict-8YX194D6.md.age

  held back: nothing was pushed. Resolve the documents above, then run
  `fjord sync` again.
```

The command exits `1` and **does not push**: everyone else would otherwise
inherit a conflict only you can resolve. Read both with `fjord decrypt` or
`fjord open`, fold them together, and delete the one you do not want.

Four cases take this path rather than merging:

- Both sides changed the same lines.
- The document is not text — a PDF has no lines to merge, and merging it as
  text would corrupt it. Text with a NUL byte in it counts as not text.
- In a vault whose files are named by their ids, both sides renamed the
  document, each differently.
- No identity of yours decrypts it, so there is nothing to merge. The two
  ciphertexts are kept as they are.

In a vault whose files are named by their ids, the copy is a payload named by its own new id, and the name inside it says
it is the conflicting copy (`plan.conflict-8YX194D6.md`).

A file deleted on one side and changed on the other keeps the changed
version, since a deletion cannot be preserved as a file.

### The commit guard

A vault's `.gitignore` (spec §6.5) keeps a stray decrypted file out of a
commit, but quietly: the file is *skipped*, so your edit is in no commit and
`fjord sync` used to answer "already up to date". Worse, if that `.gitignore`
has been deleted, the file was committed and pushed.

So the commands that stage and commit on their own authority — `fjord sync`,
`fjord rekey` and `fjord vault add --commit` — check first, and refuse with
exit `1`, naming the files, when an encrypted vault:

- is [checked out](#working-on-a-whole-vault) with `fjord decrypt <vault>`,
- holds a file in the clear (`E201`), or
- has no plaintext-guard `.gitignore` (`E208`).

Nothing is staged, committed, pushed, encrypted or deleted. Fix it with
`fjord encrypt <path>` (or `fjord open <path>` to edit a document without
decrypting it into the repository), or move the file out of the repository,
and run the command again. `fjord verify` reports the same two codes.

This covers Fjord's own commands only. A plain `git commit` is not
intercepted; the vault's `.gitignore` is what protects that, which is why a
missing one is treated as an error.

### `fjord key`

```bash
fjord key new                            # generate an identity
fjord key show                           # your public key, and whether it is the repository's
fjord key replace                        # version 2: a new key, every file encrypted to it
fjord key add <recipient> --vault Private
fjord key list
fjord key remove <recipient> --vault Private
```

`fjord key new` writes the identity to `~/.config/fjord/identity.txt` (or
`$FJORD_CONFIG_DIR`, or the path given with `--out <path>`), readable only by you, and prints its **public key**.
The secret is never printed: a terminal is scrollback, a CI log, and
sometimes a screen share. It is in the file, which you own.

It refuses to write an identity anywhere inside a Fjord repository (spec
§11.3), and refuses to overwrite an existing one — doing so would make every
file encrypted to the old key unreadable.

A key is checked as it is added: right shape is not enough, because a bech32
key carries a checksum and one mistyped character breaks it. A key that does
not check out, a secret key, an SSH recipient and a passphrase recipient are
each refused with their own reason.

**Adding a recipient does not grant access to existing files.** age encrypts
each file to the recipients present when it was written, so a newly added key
cannot read anything older. Either copy one identity to each of your devices,
or run `fjord rekey` after adding one.

**Removing a recipient revokes nothing.** Every version already in git
history stays readable by that key, permanently. `fjord key remove` says so
before it acts.

#### In a version 2 repository

There is one recipient and one identity, so `add`, `list` and `remove` have nothing to change and say so.

`fjord key show` prints the public keys of your identity, never a secret, and marks the repository's.

`fjord key replace` makes a new identity, encrypts every file to it and commits, as one commit. It asks first (`--yes` answers),
and **it revokes nothing**: every version already committed stays readable with the old key, permanently. The new key is added at
the top of your identity file, above the old ones, which the history still needs; it is saved before any file is rewritten. If
the rewrite cannot finish, the repository is restored and running it again uses the same new key. It needs a git repository with
nothing uncommitted, an identity in a file (not on stdin) outside every repository, holding the current key, and every payload
opening with it. Give every other copy of your identity the new key, then `fjord sync`.

### `fjord rekey <vault>`

Re-encrypts every file in a vault to the current recipient list. Needed
after adding a device key if that device must read existing documents,
because age encrypts each file to the recipients present when it was
written. Rewrites the whole vault in one commit.

```bash
fjord key add <public-key> --vault Private
fjord rekey Private
```

| Flag | Effect |
| --- | --- |
| `--yes` | Skip the confirmation prompt. |

It asks before rewriting a vault. Without a terminal to ask on — a pipe, a
CI job, or `--no-input` — it refuses rather than hangs, and tells you to
pass `--yes`.

**It will not lock you out.** Re-encrypting to a recipient list that holds
none of your identities would make every document in the vault permanently
unreadable, and spec §11.4 leaves no way back from that. So one document is
re-encrypted and read back before anything is written, and a result Fjord
cannot read is refused. If handing a vault to someone else really is the
intent, use `age -R` directly.

**It revokes nothing.** Every version already committed stays decryptable
by every key it was written to, permanently, because Git keeps history.
Rekeying changes what happens from here. See
[Rotating and revoking keys](#fjord-key) above.

It refuses while any encrypted vault holds a file in the clear (`E201`) or
lacks its plaintext-guard `.gitignore` (`E208`), because it stages the whole
vault. Nothing is encrypted or moved for you: `fjord encrypt <path>` is the
repair. See [The commit guard](#the-commit-guard).

### `fjord vault`

```bash
fjord vault list
fjord vault add Archive                                  # plaintext
fjord vault add Secret --encrypted --recipient <key>     # encrypted, ready to use
fjord vault add Secret --encrypted --id-naming --recipient <key>
fjord vault add Secret --encrypted                       # encrypted, no keys yet
```

A vault is a directory at the repository root; its directory name is its
address. `add` writes the vault's manifest, its recipients file and its
plaintext guard, and adds it to `fjord.json` — preserving every other field
in that file, including ones this build does not understand. An encrypted
vault also brings spec §9's `*.age binary -diff -merge` line to `.gitattributes`
if the repository lacks it. The web client's *Add a vault* asks the same planner
(`fjord_core::scaffold::plan_vault`), so it writes the same files.

| Flag | Effect |
| --- | --- |
| `--encrypted` | Encrypt the vault with age. |
| `--id-naming` | Name files by ULID. Requires `--encrypted`. |
| `--recipient <key>` | Register an age **public** key, so the vault is writable immediately. Repeat for several. Requires `--encrypted`. |
| `--commit` | Commit the new vault, and only what adding it changed (`fjord.json`, and `.gitattributes` if it gained the guard). |
| `--json` | Machine-readable output: the vault's id, its settings, the recipients registered, whether it was committed, the files written in the vault (`files`) and the ones it changed outside it (`changed`). |

**Without `--recipient`, an encrypted vault is created unwritable.** Spec
§6.2 makes a vault with no recipients valid but unwritable, and `fjord
verify` warns about it (`W602`) until you run `fjord key add`. Giving
`--recipient` at creation skips that step: the first document can be written
straight away, and the new vault has nothing to warn about.

**`--commit` records the vault in one commit** — `Add vault <name>` — holding
the vault's files and its entry in `fjord.json`, and **nothing else**.
Anything you had already staged, edited or left untracked stays exactly as it
was: a plain `git commit` takes the whole index, so a commit that says it adds
a vault would otherwise carry whatever else was staged. Without `--commit`
nothing is committed, like `new`, `encrypt` and `key add`; `fjord sync` will
pick it up. It needs a git repository and refuses up front, creating nothing,
if there is none. If the vault is created but git then refuses the commit — an
unset `user.email`, most often — the error says the vault exists and how to
commit it by hand.

**Every key is checked before anything is written.** One mistyped character
leaves a key with the right length and alphabet and a failed checksum, and a
vault holding one — or holding some of its keys — looks usable and fails on
first write, often on someone else's machine. So a bad key refuses the whole
command and nothing is created. The same check applies to `fjord key add`.

A secret key given by mistake is refused and **never printed back**. It is
already in your shell history, and the message says to treat it as exposed.

SSH recipients are refused with the reason: this build links no RSA
implementation, on purpose, because of an unfixed key-recovery weakness in
it (RUSTSEC-2023-0071).

`--id-naming` requires `--encrypted`: naming files by id on a plaintext
vault conceals nothing and makes the vault unbrowsable, which spec §7.2
requires clients to reject. See [File naming](#file-naming) below.

### File naming

`fileNaming: "plain"` is the default: the file on disk is the document's
name plus `.age`, so `report.xlsx` becomes `report.xlsx.age`. Browsable,
and the original name and type survive decryption.

`fileNaming: "id"` names the file by the document's ULID instead:
`Projects/01jag7q2m5x3v8kdqz9r4t6yhb.age`. Directory names stay readable —
only leaf names are concealed, and spec §11.2 is worth re-reading before
you decide that is enough.

Because the name is then nowhere on disk, it lives inside the payload: the
plaintext is a single-entry tar archive whose entry name is the document's
real file name. So **`age -d | tar -x` recovers the file under its correct
name**, for any file type, including binaries that cannot carry
frontmatter:

```bash
age -d -i ~/.config/fjord/identity.txt Secret/01JAG7Q….age | tar -xf -
```

Two consequences worth knowing:

- **Git history gets better.** An id never changes when a title does, so
  renaming a document rewrites one file in place instead of appearing as a
  delete plus an add. Git's rename detection cannot see through ciphertext,
  so in `plain` mode a rename does break the chain.
- **Other editors become useless for that vault.** Nothing is lost — the
  recovery command above is the whole procedure — but nothing is browsable
  either.

`fjord ls --long` and `fjord grep` read through the container, so they show
and search documents by their real names.

### `fjord export <vault> <dir>` / `fjord import <dir> <vault>`

Bulk decrypt to a plain directory, and bring a directory of files in as
Docs. `export` is the escape hatch; it is deliberately simple and will keep
working.

```bash
fjord export Private ~/restored        # decrypt the whole vault
fjord import ~/incoming Private        # bring a directory in
```

**`export` writes outside the repository only.** Anything in a vault gets
committed, and anything in an encrypted vault must never be plaintext
(§6.5), so a destination inside the repository is refused. It will not write
over an existing directory's contents either. In a `fileNaming: "id"` vault
this is where the container earns its keep: files come out under their real
names rather than as ULIDs.

**`import` promotes Markdown to Docs.** A `.md` file without frontmatter
gains an `id`, a `created` timestamp and a `title` — taken from its first
`#` heading, else its file name. §8.2 permits that on an explicit
instruction while forbidding it on a mere scan, which is why importing does
it and `verify` never does. A file that already has an `id` comes in
untouched, keys and all. Everything that is not Markdown is stored as a
vault file, which is what §8 says it is.

Both are all-or-nothing about names: every path is checked against the rules
of §5, and against what already exists, *before* anything is written. A bulk
operation that stops halfway leaves a mess no error message can describe.

Symbolic links in the source directory are skipped rather than followed.

| Flag | Effect |
| --- | --- |
| `--json` | Machine-readable output, listing what was transferred. |

## Diagnostics

Codes are stable published API. Once released, a code's meaning never
changes — new checks get new codes.

### Repository — `E1xx`

| Code | Meaning |
| --- | --- |
| `E101` | `fjord.json` missing |
| `E102` | `fjord.json` is not valid JSON |
| `E103` | Format version newer than this tool reads — read-only |
| `E104` | Required field missing |
| `E105` | Field is not a valid ULID |
| `E106` | Vault listed in the manifest does not exist on disk (version 1) |
| `E108` | Vault `id` disagrees with its `fjord.vault.json` (version 1) |
| `E109` | `.gitattributes` missing or lacks the `*.age -merge` guard |
| `E110` | Field value is not valid for its type or domain |
| `E111` | A `journal` or `ssg` repository does not have exactly one vault (version 1) |
| `E112` | An `ssg` repository, or in version 1 its vault, is encrypted; a site's content must be plaintext (spec §3.1) |
| `E113` | `content` does not name a directory of the repository (spec §3.3) |

### Vault — `E2xx`

| Code | Meaning |
| --- | --- |
| `E201` | Plaintext file in an encrypted repository or vault |
| `E202` | `fjord.vault.json` is not valid JSON (version 1) |
| `E203` | `encryption.tool` is not supported |
| `E204` | Recipients file named in the manifest is missing (version 1) |
| `E206` | Passphrase recipient present — forbidden by spec §6.2 |
| `E207` | Nested vault — not permitted (version 1) |
| `E208` | Encrypted repository or vault is missing its plaintext-guard `.gitignore` |
| `E209` | Malformed recipient: a line of a version 1 recipients file, or an `encryption.recipient` that is not an age X25519 key |

### Encryption — `E3xx`

| Code | Meaning |
| --- | --- |
| `E301` | age payload is corrupt or unreadable. `fjord verify` checks the header, which needs no key; the body is authenticated when the file is read |
| `E302` | `.age` file in a plaintext vault, or in a plaintext repository's content |
| `E303` | tar container is malformed: not exactly one regular file, or the entry name contains a path. Reported when a document is read — the archive is inside the ciphertext, so `fjord verify` cannot see it without your key |
| `E304` | `fileNaming` is `"id"` but the file name is not a valid ULID |
| `E305` | `container` is `"none"` but `fileNaming` is `"id"` |
| `E306` | `fileNaming` is `"id"` on a plaintext vault (version 1) |
| `E307` | `encryption` is neither an object nor `null`, so whether the repository is encrypted cannot be told (spec §3.2) |
| `E308` | A payload of a version 2 repository names no age X25519 recipient (only a passphrase, SSH or plugin one), so the repository's key cannot open it (spec §6.2) |

### Documents — `E4xx`

| Code | Meaning |
| --- | --- |
| `E401` | Duplicate `id` — two documents claim the same identity |
| `E402` | Frontmatter present but not parseable as a YAML mapping |
| `E403` | `id` present but not a valid ULID |
| `E404` | Frontmatter does not begin at byte 0, or a BOM precedes it |
| `E405` | Timestamp is not RFC 3339 in UTC — `createdAt` in either manifest, or a document's `created` |

### Paths — `E5xx`

| Code | Meaning |
| --- | --- |
| `E501` | Forbidden character in a file or directory name |
| `E502` | Name ends with a dot or a space |
| `E503` | Windows reserved device name |
| `E504` | Path component exceeds 255 bytes |
| `E505` | Two entries in one directory differ only by case |
| `E506` | Name is not Unicode NFC |
| `E507` | Manifest path is absolute or contains `..` |
| `E508` | Symlink resolves outside the repository |

`E107`, `E205` and `W603` are reserved: they were drafted and withdrawn
before release, and will never be assigned.

### Warnings — `W6xx`

| Code | Meaning |
| --- | --- |
| `W601` | Vault on disk is not listed in `fjord.json` (version 1) |
| `W602` | Encrypted vault has no recipients — valid, but unwritable (version 1) |
| `W604` | File exceeds 25 MB — Fjord is for documents, not media |
| `W605` | Path exceeds 240 bytes — may fail to check out on Windows |
| `W606` | A Doc's `date` is not an RFC 3339 date-time or full-date; tolerated, since other tools write their own forms (spec §8.1) |
| `W607` | A payload of a version 2 repository is written to further recipients besides an X25519 one: somebody else may be able to read it (spec §6.2) |

Codes marked **(version 1)** are about vaults and are only reported for a version 1 repository. The others hold for both versions.

### What `--fix` does

It repairs `fjord.json` where it disagrees with the disk, because the
filesystem is authoritative and the manifest is only a convenience (spec
§2.1). That is the whole of it:

- a vault on disk that `fjord.json` does not list (`W601`) is **added**, with
  the `id` its own `fjord.vault.json` declares;
- a listed vault whose directory is gone (`E106`) has its entry **removed**.

Unknown keys, their order, and the other entries are carried through
untouched. It leaves alone a vault whose own `id` is missing, malformed or
already listed under another path, because adding it would trade a warning
for an error. It changes nothing else and commits nothing: `git diff
fjord.json` shows what it did, and a second run reports `nothing to repair`.
It refuses to write to a repository of a format version this build does not write, version 2 included, which has no
vault list to repair.

It does **not** rename or move anything to resolve a case collision, delete
or relocate plaintext found in an encrypted vault, merge duplicate ids,
write a missing `.gitattributes` or `.gitignore` guard (`E109`, `E208`), or
normalise a name to NFC. Those are reported and left for a human, because
each can lose data or has not been built; none of them is a disagreement
between the manifest and the disk. It never touches document content.

It will also not add an `id` to a file that has none. A Markdown file without
frontmatter is a vault file, not a broken Doc (spec §8.2), and a client "MUST
NOT rewrite files merely because it scanned them". Use `fjord new` to create
a Doc, or edit the file to promote one.

`fjord verify --fix --json` adds a `repairs` array saying what changed.

### Conformance

Spec §10 asks a client to declare which levels it implements. This build
declares **L0 through L3**: it reads and writes plaintext repositories and
vaults, and reads and writes encrypted ones. The declaration is published in
`fjord verify --json` as `conformance`, and a repository of a format version
newer than 2 is read-only whatever it says.

One limit on L3: spec §6.2 lets a vault list SSH recipients and requires
every file to be encrypted to *all* recipients. This build links no RSA
implementation (RUSTSEC-2023-0071), so it **refuses** to write to such a
vault by name rather than encrypt to only the recipients it can handle. It
still reads that vault if you hold a key it supports. On such a vault it is an
L2 client.

## Environment

| Variable | Effect |
| --- | --- |
| `FJORD_IDENTITY` | Path to the age identity file. |
| `FJORD_CONFIG_DIR` | Overrides `~/.config/fjord`. |
| `EDITOR`, `VISUAL` | Editor used by `open` and `new`. |
| `NO_COLOR` | Disables colour. |

Identities are passed by path or on stdin, never as a command-line argument —
`argv` is visible to every process on the machine:

```bash
fjord --identity ~/.config/fjord/identity.txt decrypt Private/notes.md.age
pass fjord/identity | fjord --identity - decrypt Private/notes.md.age
```

Fjord warns if an identity file is readable by other users.

## Exit codes

| | |
| --- | --- |
| `0` | Success, or repository conforms |
| `1` | Problems found |
| `2` | Usage error |
| `3` | IO or git failure |

## Changed since 0.1.0

The full history of every release is in [CHANGELOG.md](CHANGELOG.md).

**Identifiers are now lowercase** (spec §8.3). 0.1.0 wrote them uppercase,
so a repository it created does not conform to the current format, and
`fjord verify` says so — with a message that names the old spelling, so it
is not mistaken for a typo:

```
E105  field is not a valid ULID
      id is uppercase, but ids are lowercase (spec §8.3). Repositories made
      by Fjord 0.1.0 use the old spelling
```

Nothing is accepted in both forms. §8.3 permits exactly one, so that every
client can compare and sort identifiers without negotiating, and tolerating
the old spelling would quietly bring that negotiation back. The format is
still a draft and breaking changes are expected until it is declared stable.

If a 0.1.0 repository holds nothing you need, run `fjord init` again. If it
does, **do not hand-edit it**: identifiers also appear as file names in
`id`-named vaults and inside encrypted documents, where a text replacement
cannot reach.

## Known limitations

- **Comments in frontmatter are not preserved** when Fjord rewrites a file.
  Unknown *keys* always are, with their values and their order. Preserving comments needs an AST-level YAML
  parser; the specification permits losing them. A frontmatter block that Fjord could not write back exactly is reported as
  unparseable (`E402`) and is not rewritten: a key given twice, a YAML tag, and a whole number too large to be one
  (quote it to keep it as text). Numbers are read as the library reads them, which is slightly wider than YAML 1.2: `1_000` is the
  number 1000, as in YAML 1.1 and Obsidian, and is written back as `1000`.
- **`fjord grep` in an encrypted repository or vault decrypts everything** to search it.
- **A Fjord repository should be the root of its git repository.** In a folder of a larger one, `sync`, and `--commit` of a
  version 2 conversion, take in changes outside the folder, and a version 2 `sync` cannot finish a merge there.
- **Shredding temporary files is best-effort** on SSDs and copy-on-write
  filesystems.

## Licence

[MPL-2.0](https://github.com/sovereignfs/fjord/blob/main/LICENSE) — the Mozilla Public License, version 2.0.

It is file-level copyleft, which means two things in practice:

- **Changes to Fjord come back.** If you modify one of these source files
  and distribute the result — as source or as a binary, free or paid — that
  file's source must be published under the MPL too.
- **What you build around it stays yours.** Fjord can be embedded in a
  larger work, including a proprietary or paid application, without that
  work becoming MPL. Only Fjord's own files are covered.

That bargain applies to everyone equally, including the authors: there is
no contributor licence agreement and no commercial exception, so nobody
holds rights here that you do not.

**The specification itself remains [CC0](https://github.com/sovereignfs/fjord/blob/main/docs/specs/Fjord.spec.md#licence)** — public domain,
deliberately. The format is meant to outlive this implementation, and
anyone should be able to write another one without asking.

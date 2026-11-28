# Fjord

Keep your documents as plain files in a Git repository you control, with
optional end-to-end encryption using [age](https://age-encryption.org/v1).
Fjord is a **format**, written down in [`docs/specs/Fjord.spec.md`](docs/specs/Fjord.spec.md), and the
tools that read and write it. Anything that follows the specification can open
a Fjord repository, and a repository stays readable without any of them: the
files are plain files, and an encrypted one is recovered with `age -d` alone.

This repository holds the specification, the reference implementation, and the
clients and integrations built on it, so that a change to the format and the
code that implements it is one commit.

The specification is at **version 2**, where a repository is encrypted as a whole
to one key, or not at all. Version 1 (repositories of vaults) is kept in the
specification's appendix, and `fjord verify` checks both. The command-line tool
now works in version 2 repositories, but `fjord init` and the web client still
make version 1, and `fjord migrate` is not built yet.
The move is planned in [workstream 0004](docs/workstreams/0004-one-repository-one-key.md).

## What is here

| Component | What it is | Status | Install |
| --- | --- | --- | --- |
| [`docs/specs/`](docs/specs/Fjord.spec.md) | The repository format. Canonical; CC0. | Draft | — |
| [`crates/fjord-core`](crates/fjord-core) | The format as a library: manifests, paths, Docs, encryption, `verify`. Built to run anywhere (desktop, mobile, WASM). | Released with the CLI | — |
| [`crates/fjord-cli`](crates/fjord-cli) | **`fjord`**, the command-line tool. | Released | [Install](crates/fjord-cli/README.md#install) |
| [`clients/web`](clients/web) | The hosted web client: browse, edit, share and comment on documents. | Phase 1 built; encrypted files next ([plan](clients/web/ROADMAP.md)) | — |
| [`clients/mobile`](clients/mobile) | The iOS and Android client: browse, edit and capture quick notes, offline. | Design ([plan](clients/mobile/ROADMAP.md)) | — |
| [`clients/mcp`](clients/mcp) | **`fjord-mcp`**: Claude (and later ChatGPT) saves and manages documents in your repository. | Design ([plan](clients/mcp/ROADMAP.md)) | — |
| `clients/desktop` | The desktop app. | Planned | — |
| `plugins/vscode`, `plugins/obsidian` | Editor integrations. | Planned | — |

Directories for planned components are created when work on them starts.

[`tests/fixtures/`](tests/fixtures) is the format's conformance suite: a valid
repository, and one minimal broken repository per diagnostic. It belongs to the
format, not to the CLI, and every client is expected to pass it.

## The command-line tool

```bash
# macOS / Linux, with Homebrew
brew install sovereignfs/tap/fjord

# macOS / Linux, without it
curl --proto '=https' --tlsv1.2 -LsSf \
  https://github.com/sovereignfs/fjord/releases/latest/download/fjord-cli-installer.sh | sh

fjord init notes && cd notes
fjord verify
```

Everything it does is in the [CLI's README](crates/fjord-cli/README.md), and what
changed between versions is in its [CHANGELOG](crates/fjord-cli/CHANGELOG.md).

## Building

```bash
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
```

Rust 1.89 or newer. [`AGENTS.md`](AGENTS.md) is the build brief: the
invariants nothing may break, the architecture, and what a new component owes
the rest. [`ROADMAP.md`](ROADMAP.md) records what is done and what is not, and [`docs/`](docs/) holds the specification, the detail of every task and the security reviews.
[`RELEASING.md`](RELEASING.md) explains how each component is released.

## Contributing

Work goes through pull requests: a short-lived branch from `main`, a draft PR,
rebase and merge. [`CONTRIBUTING.md`](CONTRIBUTING.md) has the rules and
[`AGENTS.md`](AGENTS.md) the version for agents.

## Licence

The reference implementation is licensed under the
[Mozilla Public License 2.0](LICENSE). The specification is dedicated to the
public domain under [CC0](docs/specs/Fjord.spec.md#licence), so that anyone can implement it. Fjord Web
([`clients/web`](clients/web)) is licensed under the
[AGPL-3.0-or-later](clients/web/LICENSE) (chosen when `@sovereignfs/ui` was AGPL; it is now
MPL-2.0, so the design system no longer requires it: [DESIGN.md §18](clients/web/DESIGN.md#18-licence)).
The editor that Fjord Web and the other clients share ([`packages/fjord-editor`](packages/fjord-editor)) is
MPL-2.0, and does not depend on `@sovereignfs/ui`, so that every client can embed it.

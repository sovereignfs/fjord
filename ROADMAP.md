# Roadmap

What is built, what is being built and what is next, across the whole repository. **This file tracks progress; it does not define behaviour.**
[`docs/specs/Fjord.spec.md`](docs/specs/Fjord.spec.md) is authoritative on the format and [`CLAUDE.md`](CLAUDE.md) on how to build it; where either
disagrees with this file, this file is stale and should be corrected. The detail of every task is in [`docs/epics/`](docs/epics/), and how a task is run is in
[`CONTRIBUTING.md`](CONTRIBUTING.md).

_Status key: ✅ Done · ⏳ In progress · 📋 Planned · 🚧 Open (waits on a decision) · ❌ Out of scope_

State as of 2026-11-08: the CLI's milestones are all done and `fjord-cli` 0.5.0 is released (all 43 diagnostics are implemented, repository kinds' `E111`, `E112` and `W606` among them); **Fjord Web's phases 1, 2 and 3 are built** and `fjord-web` 0.3.0 is released (sign in, connect, browse, write and version, share, comment; encrypted files in the browser; repository kinds, bar 3d.2, an outline); **a media library for sites is built** ([RFC 0004](docs/rfcs/0004-site-media-library.md)); **collaborative editing is next** (Fjord Web's phase 4, an outline still to be planned into tasks); mobile and the MCP server are designs.

## Priorities

One order of what is next, across components. Each item links to the table that tracks it; the tables stay with their
components (task IDs are only unique within one), and this list says which comes first.

| # | What | Component | Plan | State |
| --- | --- | --- | --- | --- |
| 1 | Review and accept RFC 0001, repository kinds | The format, Fjord Web | [RFC 0001](docs/rfcs/0001-repository-kinds.md) · [Research 0001](docs/research/0001-ssg-kind.md) | ✅ Accepted and implemented, 2026-11-03 |
| 2 | Repository kinds: the format change (P9–P12), then kinds, Journal, SSG and previews in the web client | The format, `fjord-core`, the CLI, `fjord-wasm`, Fjord Web | [Workstream 0001](docs/workstreams/0001-repository-kinds.md) · [Web phase 3](clients/web/ROADMAP.md#phase-3--repository-kinds) | ✅ Done |
| 3 | A media library for sites (RFC 0004) | The format (§1.1, a sentence), `fjord-core`, `fjord-wasm`, `fjord-editor`, Fjord Web | [RFC 0004](docs/rfcs/0004-site-media-library.md) · [Web 3j](clients/web/ROADMAP.md#3j--media-library) | ✅ Done, 2026-11-08 (3j.4 tested in the editor package only) |
| 4 | One repository, one key (RFC 0005): no vaults, format version 2, one age key per person under the suite's encryption, the server's stores encrypted | The format, `fjord-core`, the CLI, `fjord-wasm`, Fjord Web | [RFC 0005](docs/rfcs/0005-repository-encryption-on-the-suite-model.md) · [Workstream 0004](docs/workstreams/0004-one-repository-one-key.md) · [Web phase 5](clients/web/ROADMAP.md#phase-5--one-repository-one-key) | ⏳ Leg 1: P21–P23 done (version 2 read, written and migrated to in `fjord-core`) |
| 5 | Collaborative editing | Fjord Web | [Web phase 4](clients/web/ROADMAP.md#phase-4--collaborative-editing) | 📋 Outline |
| 6 | Fjord Mobile, `fjord-mcp` | Their own | [Mobile](clients/mobile/ROADMAP.md) · [MCP](clients/mcp/ROADMAP.md) | 📋 Design only |

A cross-component change is planned as a workstream ([`docs/workstreams/`](docs/workstreams/)), which orders tasks from
several tables into legs.

## Components

| Component | What | State | Plan |
| --- | --- | --- | --- |
| The format | The repository format, CC0 | ✅ Draft 2 (the CLI works in it; `init` and the web write version 1 until RFC 0005's work is done) | [`docs/specs/Fjord.spec.md`](docs/specs/Fjord.spec.md) |
| `fjord-core`, `fjord-cli` | The format as a library, and the CLI | ✅ M0 to M7 done, 0.5.0 released | [Milestones](#fjord-core-and-fjord-cli) |
| `fjord-wasm` | `fjord-core`'s pure subset for WebAssembly | ✅ Built into the web client | [Web prerequisites](docs/epics/web-prerequisites.md) |
| Fjord Web | The hosted web client | ✅ Phases 1 and 2 built · ✅ phase 3, repository kinds, built (3d.2 an outline) · phase 4 an outline | [`clients/web/ROADMAP.md`](clients/web/ROADMAP.md) |
| `fjord-editor` | The document and note editors the clients share | ✅ Note editor, document editor, comment marks | [Web 1b](docs/epics/web-1b.md) |
| Fjord Mobile | iOS and Android | 📋 Design only | [`clients/mobile/ROADMAP.md`](clients/mobile/ROADMAP.md) |
| `fjord-mcp` | MCP server for Claude, later ChatGPT | 📋 Design only | [`clients/mcp/ROADMAP.md`](clients/mcp/ROADMAP.md) |
| Desktop, VS Code and Obsidian | | 📋 Not started | |

## fjord-core and fjord-cli

The acceptance criteria of each milestone are in [`CLAUDE.md`](CLAUDE.md), under Milestones. The journal of how each was built, and what it caught, is
[`docs/epics/cli.md`](docs/epics/cli.md).

| # | Milestone | Status | Detail |
| --- | --- | --- | --- |
| M0 | Groundwork: CI, the MSRV, age cross-validation, the fixture harness | ✅ Done | [Detail](docs/epics/cli.md#groundwork--m0) |
| M1 | `fjord verify`, read-only, no crypto | ✅ Done | [Detail](docs/epics/cli.md#m1-breakdown) |
| M2 | `fjord init` | ✅ Done | [Detail](docs/epics/cli.md#m2-notes) |
| M3 | Keys, encrypt, decrypt | ✅ Done | [Detail](docs/epics/cli.md#m3-notes) |
| M4 | `fjord open` | ✅ Done | [Detail](docs/epics/cli.md#m4-notes) |
| M5 | `new`, `ls`, `status`, `grep` | ✅ Done | [Detail](docs/epics/cli.md#m5-notes) |
| M6 | `fjord sync` | ✅ Done | [Detail](docs/epics/cli.md#m6-notes) |
| M7 | `fileNaming: "id"` and the tar container | ✅ Done | [Detail](docs/epics/cli.md#m7-notes) |

### After the milestones

| Item | Status | Detail |
| --- | --- | --- |
| Fixtures and the test suites | ✅ Done | [Fixtures](docs/epics/cli.md#fixtures) · [Tests](docs/epics/cli.md#test-suites) |
| `fjord rekey`, `fjord export` and `fjord import`, `cargo deny` in CI | ✅ Done | [Detail](docs/epics/cli.md#beyond-the-milestones) |
| Lowercase identifiers (a format change) | ✅ Done | [Detail](docs/epics/cli.md#format-change-lowercase-identifiers) |
| `vault add`: one step, `--json` | ✅ Done | [Detail](docs/epics/cli.md#vault-add-one-step---json-and-a-validation-bug-it-found) |
| The `generator` field | ✅ Done | [Detail](docs/epics/cli.md#generator) |
| Licence | ✅ Done | [Detail](docs/epics/cli.md#licence) |
| Release machinery, `scripts/release.sh`, the changelog as release notes | ✅ Done | [Detail](docs/epics/cli.md#release) |
| Conformance levels and `verify --fix` | ✅ Done | [Detail](docs/epics/cli.md#conformance-levels-and-the---fix-that-was-never-built) |
| A checkout, and the commit guard | ✅ Done | [Detail](docs/epics/cli.md#a-checkout-and-the-commit-guard-it-needed) |
| One repository, several components | ✅ Done | [Detail](docs/epics/cli.md#one-repository-several-components) |
| A development flow | ✅ Done | [Detail](docs/epics/cli.md#a-development-flow) |
| Homebrew tap | ✅ Done | [Detail](docs/epics/cli.md#homebrew) |
| M0.5: hold the README diagnostics tables to `diagnostics::Code` (checked by a test, not generated) | ✅ Done | [Detail](docs/epics/cli.md#groundwork--m0) |
| Replace `unsafe-libyaml` as the frontmatter parser | ✅ Done | [Detail](docs/epics/cli.md#beyond-the-milestones) |
| Publish to crates.io | ✅ Done: `fjord-core` and `fjord-cli` 0.4.0 are on crates.io | [Detail](docs/epics/cli.md#beyond-the-milestones) |
| Kinds, second pass: one kind of Doc, vaults at any depth, journals encrypted by default, `init --adopt` (RFC 0002, P13–P16) | ✅ Done | [Detail](docs/epics/web-3.md#kinds-second-pass-rfc-0002) · [Workstream](docs/workstreams/0002-kinds-second-pass.md) |
| Frontmatter comment preservation | ❌ Out of scope for v1 (needs an AST-level YAML parser) | [Detail](docs/epics/cli.md#out-of-scope) |

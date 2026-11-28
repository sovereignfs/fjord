# Workstream 0004 — One repository, one key

**Status:** ⏳ Leg 1 in progress (P21–P23 done)\
**Date:** November 2026\
**Author:** Claude Code, from a design conversation with the owner (2026-11-27)\
**Goal owner:** the repository's owner (kasunben)\
**Governs:** [RFC 0005](../rfcs/0005-repository-encryption-on-the-suite-model.md); spec §1.3, §2, §3, §4 (withdrawn), §6, §7, §9, §10, §11, §12;
[`docs/epics/web-5.md`](../epics/web-5.md) (P21–P27, 5a–5d)\
**Research:** none of Fjord's. It builds on Sovereign's [RFC 0005](https://github.com/sovereignfs/sovereign/blob/develop/docs/rfcs/0005-end-to-end-encryption.md)
and research 0008, and on Shopper's [RFC 0001](https://github.com/sovereignfs/shopper/blob/develop/docs/rfcs/0001-encryption-the-server-cannot-read.md)
and [ADR 0001](https://github.com/sovereignfs/shopper/blob/develop/docs/adrs/0001-sign-in-on-sovereignfs-auth.md), which ran the same move first

---

## Goal

A Fjord repository is one thing: a drive, a journal or a site, described by one `fjord.json`, encrypted as a whole or not at all. A person has
one age key, which signing in unlocks on any browser, the suite's recovery kit brings back, and the CLI and `age` can use once exported. What
Fjord's server keeps of people's work (their key, their drafts, comments, share records, repositories it holds before they reach git) is
encrypted in the browser, so a copy of its database or disk reads as nothing. Existing repositories move to the new format with one command or
one click, and nothing anyone wrote is lost on the way.

## Definition of done

- [x] The spec is version 2: no vaults, `encryption` and `content` in `fjord.json`, one recipient, the two layers in §11 (P21).
- [ ] `fjord-core` writes and verifies version 2 and plans a migration from version 1; the CLI has one repository and one key, and `fjord migrate`
      (P22–P25, P27).
- [ ] `fjord-wasm` agrees with the CLI on every fixture, version 1 and 2 (P26).
- [ ] Fjord Web signs in on `@sovereignfs/auth`, with no password reaching the server (5a.1).
- [ ] The app key comes from core's key release or from Fjord's own app vault, and the person's age key is kept on the server wrapped under it,
      exportable and importable (5a.2–5a.4).
- [ ] Fjord Web browses and writes repositories with no vaults, and moves a version 1 repository (5b).
- [ ] Drafts, comments, share records and repositories kept on the server hold nothing readable: the marker test of `encrypting-an-app.md` passes
      over every table and stored file (5c, 5d.1).
- [ ] The security review of the two layers is written, every promise a test (5d.1).
- [ ] No document but history mentions vaults; RFC 0005's status says implemented (5d.2).

## Decisions locked

Settled with the owner on 2026-11-27 (RFC 0005, Decisions). An agent running this workstream cannot see that conversation: do not reopen these
without asking.

| Decision | Choice | Rejected alternative and why |
| --- | --- | --- |
| The layers | The suite's encryption (`@sovereignfs/sdk`) covers only what Fjord's server stores. age is the only cryptography in a repository, so `age -d` recovers it | The SDK's formats in git (breaks the format's first promise and the build brief); the browser talking to the git host (a different product) |
| What is said about plaintext repositories | The server reads a plaintext drive or site while it works on it, and the product says so. Never that the operator "cannot" read anything | Claiming the server holds nothing readable for every repository |
| Vaults | Gone. The repository is the unit; a drive with several vaults splits into repositories, only on confirmation | Keeping vaults and changing only the keys |
| Format version | `fjord: 2`, with `fjord migrate` and a prompt in the web client | Breaking version 1 in place (released CLIs made it) |
| Recipients | One, inline in `fjord.json` (`encryption.recipient`), the owner's key | A recipients file of one line; several recipients |
| Several readers of an encrypted repository | Not supported. Sealed links stay; sharing a server-held copy with a person of the same core later, through SDK document keys | Extra age recipients (brings back the list anyone with write access can extend) |
| Defaults by kind | Drive plaintext, encryption chosen per repository; journal encrypted, plaintext only by an explicit choice with a warning; site never encrypted | A journal that must be encrypted |
| Plaintext in an encrypted repository | `fjord.json`, `.gitignore`, `.gitattributes`, and a root `README.md` (with a warning that it is readable) | Machinery only |
| Where the person's key lives | On the server, wrapped by the app key (`age_identity`), exportable as an `AGE-SECRET-KEY-1…` file, importable | The scrypt-sealed key in IndexedDB of phase 2, with its second passphrase |
| The app key | Core's key release when signed in through core; Fjord's own `AppVault` and `localVault` with no core | Fjord's own key scheme |
| Sign-in | On `@sovereignfs/auth`, as Shopper moved (its ADR 0001): the sign-in value derived in the browser, the session's key secret at `/api/auth/sv/key-secret` | Building the derivation and the key secret into Fjord's own better-auth setup |
| Repositories kept on the server (3i) | Always age-encrypted while there; the server stores age bytes and moves them to git itself | Encrypted by the app key and moved from the browser; left readable |
| Drafts of plaintext repositories | Encrypted at rest; the browser commits; the worker no longer commits a draft on its own | Drafts left readable so the worker can commit them |
| Comments | Encrypted under a comment key per document, carried after `#` in a share link for anonymous commenters; no comment text in a notification or mail | Encrypted for the owner only; left readable |
| Escrow | Accepted: a core with escrow on can recover a person's age key and so their encrypted repositories; said before the first encrypted repository and to operators | Keeping the age key out of escrow's reach; a choice per person |

**Still open, and settled in the task named:** whether a reader accepts a payload with several age stanzas (P21; the RFC proposes read, never
write); whether password-sealed links move onto an SDK KDF (5c.3); how a native client gets the key (5d.2, which only writes it down as open).

## Prerequisites

- ~~**RFC 0005 accepted**~~ Done: accepted by the owner on 2026-11-27, with the decisions above.
- **`@sovereignfs/auth` and `@sovereignfs/sdk` at versions with the key secret** (auth.md §8.1, task 20.6 in `sovereign`) and a way in for each of
  Fjord's three databases (sqld, a `file:` database and PostgreSQL). Shopper's ADR 0001 found only PostgreSQL published at 0.4.0: check the current
  release before leg 2, and if it is still so, the package's owner (`sovereign`) adds the others first.
- A Rust toolchain and the reference `age` binary for leg 1; `pnpm build:wasm` and `pnpm build:editor` for the web legs.
- **The owner's repositories backed up** before leg 1's gate, since the gate is migrating them.

## Legs

| Leg | Name | Epic tasks | Gate? | Done when |
| --- | --- | --- | --- | --- |
| 1 | The format and the CLI | P21, P22, P23, P27, P24, P25, P26 | **Yes**: the owner migrates their own repositories with `fjord migrate` and checks them with `age -d` before any web task depends on version 2 | Every fixture, version 1 and 2, gives the CLI's answer in the module too; a migrated repository verifies clean and every file decrypts with the one identity |
| 2 | Sign-in and the app key | 5a.1, 5a.2, 5a.3 | **Yes**: the owner signs in on a test instance as a local account, a core account and a linked one, on two browsers, before the key is moved onto it | No password reaches the server; the app key opens from either source and is gone with the session |
| 3 | The age key | 5a.4 | No | The person's key is on the server wrapped, exports and imports with the CLI, and phase 2's IndexedDB key is moved |
| 4 | Repositories with no vaults | 5b.1, 5b.2, 5b.3 | **Yes**: the owner moves their own connected repositories through the web prompt | Every kind browses and writes as version 2; a version 1 repository moves to what the CLI makes |
| 5 | What the server stores | 5c.1, 5c.2, 5c.3, 5c.4 | No | The marker test finds nothing in drafts, comments, share records or repositories kept here |
| 6 | Review and words | 5d.1, 5d.2 | **Yes**: the owner reads the review before a release says any of it | Every promise is a test or a stated exception; no document but history mentions vaults |

Each task is committed to `develop` directly, locally and one logical change at a time, at the owner's request (2026-11-27), instead of a branch and
draft PR each; every commit builds and passes its checks, and nothing is pushed without being asked. A leg ends at its review gate
([README](README.md#legs)). No version bumps in a leg: releases are their own PRs (`RELEASING.md`), and leg 1's release waits (see Risks).

## Leg detail

### Leg 1 — The format and the CLI

**Epic tasks:** P21, P22, P23, P27, P24, P25, P26

**Why here:** the CLI is the reference implementation, and every web task asks the format module what a repository is. The migration has to exist
before anyone's repository can be version 2, and is cheapest to prove on the CLI, against real `age`.

**Technical notes:**

- The spec changed in P21 with the code that reads it (`docs/rfcs/README.md`); P22 and P23 correct it where the code shows it wrong.
- P22 built the version 2 planners and writer beside version 1's. P27 ported each command but `init` to version 2 (with the checkout and sync);
  then P24 makes `init` write version 2 and removes version 1's writing.
- P21 added version 2 beside version 1 so that nothing broke: the writers still write version 1 (`FORMAT_VERSION`), and version 2 fixtures are in
  `tests/fixtures/v2/`. P24 carries the flip: rebuild `conforming/`, move version 1's fixtures to `v1/`, and decide whether the vault codes are
  retired (then into the explained gaps in `diagnostics.rs`, with the CLI README saying why, or `readme_diagnostics.rs` fails).
- P23's migration cases (several recipients, a key not listed, `fileNaming: "id"`, armor, a vault below the root, several vaults, files outside one)
  are made at test time with fresh keys, never committed. Its leg-1 gate case: a drive as `fjord init` made it, with `Private` empty, migrates in
  place.
- `vault.rs` is where most of the removal is; `listing.rs`'s discovery from a listing must stay in the pure subset (`cargo check -p fjord-core
  --no-default-features --target wasm32-unknown-unknown`).
- The cross-validation with the reference `age` binary is the most important test in the repository (AGENTS.md); it must pass with one recipient
  both ways, and with a several-stanza payload read if P21 decides so.
- P26's API change breaks the web client's build until leg 4: land P26 with the web's `src/format/` types adjusted to compile, the screens still on
  version 1 through the module's version 1 reading, or hold P26 on its branch until leg 4 begins. Decide in P26's PR; never leave `develop` red.

**Do not proceed if:** a migration of any `v1/` fixture loses a byte of any file; or the reference `age` binary cannot decrypt a payload written to
the one recipient.

### Leg 2 — Sign-in and the app key

**Epic tasks:** 5a.1, 5a.2, 5a.3

**Why here:** the key that will hold the age key comes from sign-in. Moving sign-in is the riskiest change to people's accounts in the workstream,
so it is done once, before anything depends on it, and on its own gate.

**Technical notes:**

- Shopper did this first: read its ADR 0001 (the `Database` wrapper over its own connection, the migration of better-auth's tables, the one-time
  move of a password account) and its `src/keys/` (one interface over `appKeys` and `localVault`, `secretPath: '/api/auth/sv/key-secret'`).
- Fjord's sign-in tests go through `auth.handler` over real requests on three database legs, and a fake Sovereign (`src/auth/testing/`). Keep both
  harnesses; adapt them to the package rather than replacing them with mocks (clients/web CLAUDE.md, Sign-in).
- Passkeys that unlock need core; a local account's passkey sign-in asks for the password once per browser session to unlock (5a.2).
- The manifest's `encryption` field needs manifest 4 or later; Fjord's is 5. The core range in the manifest may need raising to a core that
  releases keys.
- Every new table that holds something of a person is deleted in `src/sovereign/people.ts` in the same change (`people.test.ts` seeds one of each).

**Do not proceed if:** the package cannot run on sqld or a `file:` database; any of Fjord's sign-in security tests cannot be kept; a local account
cannot be moved without asking the person to reset their password.

### Leg 3 — The age key

**Epic tasks:** 5a.4

**Why here:** it needs leg 2's app key, and leg 4's migration re-encrypts to this key.

**Technical notes:** the wrap is AES-256-GCM under the app key with associated data binding `sub`, purpose and recipient, the same shape as Shopper's
household keys (its RFC 0001, Amendment 1 (2)). The escrow sentence needs to know whether the core has escrow on: find where core says so to an app
before building the sentence, and if core does not say, record it as a gap in the epic and show the sentence to every core account.

**Do not proceed if:** the identity, at any step, would be sent to the server in the clear.

### Leg 4 — Repositories with no vaults

**Epic tasks:** 5b.1, 5b.2, 5b.3

**Why here:** it needs the format module (leg 1) and the person's one key (leg 3), which the migration re-encrypts to.

**Technical notes:** about 150 files of `clients/web/src` mention vaults; most are `browse/`, `kinds/`, `files/`, `working/`, `encrypted/`. The
addresses (`/repo/<repo>/v/<vault>/…`) are in links people have kept: redirect what can be redirected. The phase 2 review's hostile-API tests
(findings 1 and 3) are the guard for 5b.2.

**Do not proceed if:** a version 1 repository could be written to by a client that does not understand it (the module must refuse, spec §10.1).

### Leg 5 — What the server stores

**Epic tasks:** 5c.1, 5c.2, 5c.3, 5c.4

**Why here:** each needs the app key (leg 2) and, for 5c.4, version 2 repositories (leg 4). They are independent of each other and can run in any
order inside the leg.

**Technical notes:**

- One marker test helper (a random marker in text, a name and a type, searched in plain, base64 and hex in every row and stored file), written in
  5c.1 and reused by the rest and by 5d.1.
- 5c.1 changes the worker: idle versions (1b.13) are made by the browser. Check every job the worker runs (`clients/web/src/worker`) and keep only
  those that need no content.
- 5c.2's link key is in the fragment: read it and remove it from the address before anything else, as the SDK's `receive()` does.

**Do not proceed if:** a change would leave a draft or a comment unreadable to its owner after a deploy (each task moves existing rows, or reads
both forms until they are moved).

### Leg 6 — Review and words

**Epic tasks:** 5d.1, 5d.2

**Why here:** last, against what was built.

**Do not proceed if:** the review finds a promise that does not hold and cannot be fixed in the leg: stop, and the owner decides whether it is an
exception or a fix before any release says it.

## Risks

- **The format and the web client drift.** After leg 1, the CLI writes version 2 and the released web client reads only version 1. Do not release
  `fjord-cli` with version 2 until the web client that reads it is released too (after leg 4), or release them together.
- **Sign-in moves under every account** (5a.1). A mistake locks people out. The gate is there for this; keep the move of a password account to the
  one-time path Shopper used.
- **One key, larger reach.** A leaked key opens every encrypted repository of a person, with history (RFC 0005, Security considerations). The key
  on the server is wrapped, but a guessed password can be tried against the wrap at Argon2id's cost.
- **Escrow reaches the age key** (decided, 9). The sentence that says so must be right on every instance, or the decision is not honoured.
- **Splitting a drive with several vaults** makes new repositories; a person who expects one may lose track of the others. The split is shown in
  full and runs only on confirmation.
- **The worker loses idle commits** (5c.1). Someone who closes the tab mid-edit gets their version at their next visit, not at once.

## Kill criteria

- `@sovereignfs/auth` cannot carry Fjord's sign-in (its databases, passkeys, the second step) and `sovereign` will not add what is missing: stop
  after leg 1. What survives: version 2 of the format and the CLI with one key per person, which stand on their own; the web client stays on
  version 1 until the question is settled.
- Migration cannot be made lossless for some version 1 repositories: stop at leg 1's gate, and the owner decides whether those repositories stay
  version 1 (readable, not written) or are moved by hand.

## Changelog

| Version | Date | Change |
| --- | --- | --- |
| 0.1 | 2026-11-27 | Initial draft, from RFC 0005 and its nine decisions |
| 0.2 | 2026-11-27 | RFC 0005 accepted by the owner; leg 1 may start |
| 0.3 | 2026-11-27 | P21 done, additively (version 2 read beside version 1; the flip of fixtures, codes and schema moved to P24). Tasks are committed straight to `develop`, at the owner's request |
| 0.4 | 2026-11-27 | P22 done: the version 2 planners and writer. The checkout and sync's merge, which are the command-line tool's, split into P27, before P24 |
| 0.5 | 2026-11-27 | P23 done: the migration plan. The spec's A.8 now says an empty vault counts for nothing |
| 0.6 | 2026-11-27 | P27 done: the CLI works in version 2 repositories, `init` aside. It also fixes two defects released in 0.5.0 (`sync` over an unfinished merge; id-named vaults), which are worth a release of their own or a note in the next |

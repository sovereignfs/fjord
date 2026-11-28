# Fjord Web — 5 — One repository, one key

The detail of the tasks in this part of [`clients/web/ROADMAP.md`](../../clients/web/ROADMAP.md#phase-5--one-repository-one-key), and of the prerequisites
in `fjord-core`, the CLI and `fjord-wasm` they need. The design is [RFC 0005](../rfcs/0005-repository-encryption-on-the-suite-model.md), with the owner's
nine decisions of 2026-11-27; the order of work, leg by leg, is [workstream 0004](../workstreams/0004-one-repository-one-key.md).

**Status:** planned on 2026-11-27; P21, P22 and P23 done.

## What the phase promises, and what it does not

- **The repository is the unit.** No vaults: `fjord.json` (format version 2) says whether a repository is encrypted, to whose key, and where a kind's
  content lives. A drive is plaintext unless its owner turns encryption on, a journal is encrypted unless its owner chooses plaintext, a site is never
  encrypted. Version 1 repositories are moved by `fjord migrate` or the web client's prompt.
- **One age key per person**, kept on the server wrapped under the suite's app key (core's key release, or Fjord's own app vault), unlocked by signing
  in, recovered by the suite's kit (and escrow, where a core's owner turned it on, which is said), exportable as an ordinary age key file.
- **What Fjord's server stores, it cannot read when it is copied:** the age key, drafts, comments and share records are encrypted in the browser;
  repositories kept on the server are always age-encrypted.
- **Not in it:** protection from whoever runs the server, which serves the page's code (the CLI is the answer, as in phase 2); encrypted repositories
  that several people read; the browser talking to the git host; a plaintext repository the server does not read while it works on it. **Not yet
  audited:** every page and document that describes it says so.

| # | Task |
| --- | --- |
| P21 | Spec, fixtures and `verify`: format version 2 |
| P22 | `fjord-core`: writing a version 2 repository |
| P23 | `fjord-core`: the migration plan |
| P27 | CLI: work in a version 2 repository |
| P24 | CLI: one repository, one key |
| P25 | CLI: `fjord migrate` |
| P26 | `fjord-wasm`: version 2 and the migration plan |
| 5a.1 | Sign-in on `@sovereignfs/auth` |
| 5a.2 | Fjord's own app vault, for accounts with no core |
| 5a.3 | Key release from core |
| 5a.4 | The age key on the server |
| 5b.1 | Browsing a repository with no vaults |
| 5b.2 | Writing in an encrypted repository |
| 5b.3 | Moving a version 1 repository |
| 5c.1 | Drafts encrypted at rest |
| 5c.2 | Comments encrypted, the key in the link |
| 5c.3 | Share and sealed-link records |
| 5c.4 | Repositories on this server, always encrypted |
| 5d.1 | Security review of the two layers |
| 5d.2 | The other clients' designs and the suite's words |

## Prerequisites in fjord

### P21 Spec, fixtures and `verify`: format version 2

**Status:** ✅ Done, additively: version 2 is read beside version 1 (below)

**Design:** RFC 0005 §2, Gaps and changes (Spec, Diagnostics, `schema/`, fixtures)

The spec becomes version 2 in this task, with the code that reads it (the spec changes with its code, `docs/rfcs/README.md`): §2.3 and §4 withdrawn;
§3 gains `encryption` (one inline `recipient`, `suffix`, `container`, `armor`, `fileNaming`) and `content`; §3.1's table by kind (drive off, journal on
with an explicit plaintext choice, ssg `null`); §6.2 one recipient; §6.5 the guard at the root, re-permitting `*.age`, `fjord.json`, `.gitignore`,
`.gitattributes` and a root `README.md`; §6.6 and §6.7 per repository; §7 per repository; §10's levels without vaults; §10.1 a version 1 repository is
read and offered migration; §11 the two layers and what each covers, and §11.2 without "the number of devices". `fjord-core` parses version 2 and
reports on it: `manifest.rs`, discovery (a repository is `fjord.json`, nothing more), `verify.rs`. The retired codes (`E106`, `E108`, `E111`,
`E202`, `E204`, `E207`, `W601`) join the explained gaps beside `E107`, `E205`, `W603`; new codes for a malformed `encryption`, a payload written to
more than the one recipient, a `content` that is missing or leaves the root, and a version 1 repository; each with a fixture under
`tests/fixtures/broken/`. `tests/fixtures/conforming/` is rebuilt as version 2 (one plaintext drive, one encrypted journal, one site with `content`),
and a `tests/fixtures/v1/` set kept for P23. The `verify --json` schema loses its vault parts. AGENTS.md's invariant 1 and its out-of-scope line
("any cryptography other than unmodified age" → "in a repository") are reworded in the same change.

**Decides, and records in RFC 0005:** whether a reader accepts a payload with several age stanzas (the RFC proposes: read, never write).

**Accepts when:** every fixture under `conforming/` emits nothing and each under `broken/` exactly its code; `readme_diagnostics.rs` passes with the
retired codes explained; the `verify --json` output validates against the schema; `verify` mutates nothing; the pure subset builds for
`wasm32-unknown-unknown`; RFC 0005 says which sections P21 implemented.

- **Done as:** additive, so that `develop` keeps working while the writers (`init`, `scaffold`, `adopt`, the web and the module) still write
  version 1.
  - **Spec version 2** as described, with version 1 condensed into Appendix A (§2.3, §4 and §4.1 keep their numbers and point to it, since the
    code and diagnostics cite them).
  - **`fjord-core`:** `FORMAT_VERSION` stays 1 (what is written, and what `ensure_writable` allows) beside `NEWEST_READABLE_VERSION` 2.
    `manifest.rs` reads `content` and the repository's `encryption`; `listing.rs` classifies a version 2 repository's files in the pure
    subset (`RepositorySettings`, `classify_repository_file`); `crypto::recipient_stanzas` reads the age header's stanza types, grease left
    out, which `age` does not expose; `verify.rs` checks version 2 and leaves version 1's path as it was. A version 2 repository is
    `read_only` and no command writes it.
  - **Codes:** `E113`, `E307`, `E308`, `W607`. The messages of `E112`, `E201`, `E208`, `E209`, `E302` are worded for both versions. `E103` is for
    versions above 2. A `content` that leaves the root is the existing `E507`.
  - **Decided:** a reader accepts a payload with further recipients and a writer never writes one: `W607`, a warning (the file reads; somebody
    else may read it). A payload with no X25519 recipient at all is an error, `E308`: the repository's key cannot open it. The one recipient is
    required, and is an X25519 key as written (`E209`, `E206`).
  - **Fixed on the way:** `encrypt <file>`, `decrypt --out` into the repository and `key add|remove` did not check the version, and with a vault
    left in a newer repository they wrote to it (invariant 4); they do now.
  - **`--json`** adds `repository` for version 2 and keeps `vaults` (empty there): the shape is published, and fields may only be added.
  - **Fixtures** are under `tests/fixtures/v2/` (four conforming, seventeen broken) with real payloads, made by `scripts/make-v2-fixtures.py`;
    `broken/E103/` declares version 3.
  - **Tests:** `fixtures.rs` (exact codes, summaries, nothing changed, each field and path rule), the schema test over version 2 too, goldens,
    and a test that no writing command touches a version 2 repository. Seven protections switched off one at a time were each caught.
- **Not here, moved to P24** (they need writers that write version 2): rebuilding `conforming/` as version 2 (the CLI's `init` test, the web's
  and the module's tests hold it to version 1 until they move); a "version 1 repository" diagnostic and retiring the vault codes (`verify` still
  checks version 1, so its codes are still emitted: they are marked *version 1 only*, not retired); the schema's vault parts; `v1/` fixtures
  (today's are the version 1 set until `conforming/` is rebuilt). `W602` and `E306` cannot arise in version 2.

### P22 `fjord-core`: writing a version 2 repository

**Status:** ✅ Done: the planners and the writer; the checkout and sync's merge moved to P27

**Design:** RFC 0005 §2, §6

Everything that writes, per repository: `scaffold` (a drive, a journal, a site, each with its default encryption), `adopt` (a site's `content` from its
engine, as P16 detected it), the checkout and its record (one per repository), conversion (RFC 0003's rules per repository; a site refuses), the merge
of §9.1 with one recipient, `listing.rs` and `journal.rs` and `site.rs` without a vault. `vault.rs` and the per-vault planners go. A writer encrypts to
exactly `encryption.recipient`, and refuses an identity whose public key is not it.

**Accepts when:** every plan, applied, verifies clean as version 2; the checkout tests of §6.6 pass per repository (nothing written before every file
decrypts, publishing refused during it, nothing destroyed on a changed payload); a merge of divergent edits to one encrypted Doc round-trips; the
pure subset still builds for `wasm32-unknown-unknown`.

- **Done as:** additive, beside version 1, which the command-line tool and the module still write.
  - **`scaffold::v2`** (pure): a new drive, plaintext or encrypted; a journal, either; a site, with its content in `content/` and engine files
    that name no vault; the §6.5 guard added after a `.gitignore`'s own lines and taken off only as it was added; and a repository made encrypted
    or plaintext (§6.7), keeping every field. Version 2 templates (`templates/v2/`).
  - **`adopt::v2`** (pure): any kind; an encrypted adoption lists every file a checkout must encrypt (all but the four §6.5 names, at every
    depth, content or not) and says when a `README.md` stays readable. Refused: a `fjord.json` or vault manifests already there, an encrypted site,
    anything that would pass for a payload, a content directory with no file in it, an unusable path.
  - **`store`:** `Layout` (from a vault or a version 2 manifest; the vault functions wrap it) and `Writer`, made only for a version 2
    repository this build may write, whose `encryption` `verify` finds nothing wrong with, that is not a site, and whose one recipient is among
    the user's identities. `crypto::one_recipient` and `Identities::holds`; `manifest::is_recipient_shaped`, so a secret key is never written
    where a public one goes.
  - **Decided:** a new encrypted repository gets no starter document (a plan cannot encrypt one); a journal has no `content` (Git keeps no empty
    folder, and an empty one would be `E113`); conversion uses plain file names (§6.7); a plaintext repository left with a guard of someone's own
    is reported (`still_ignored`), not edited. `listing.rs`, `journal.rs` and `site.rs` needed no change: they work on paths relative to a
    directory, which is now the content.
  - **Tests:** the planners' unit tests; `tests/v2_plans.rs`, every plan applied to a disk and verified, an encrypted adoption leaving exactly its
    list in the clear until sealed, and a repository encrypted and made plaintext again with its files byte for byte; the writer's refusals and a
    merge of divergent encrypted edits; `fjord-cli`'s `tests/v2_guard.rs`, the guard as `git` reads it. Each refusal switched off was caught.
- **Not here:** the checkout and its record, sync's merge through git, and the acceptance criteria about them (they are the command-line tool's
  code: **P27**); removing `vault.rs` and the version 1 planners (**P24**, once nothing uses them); the module's API (**P26**).

### P23 `fjord-core`: the migration plan

**Status:** ✅ Done

**Design:** RFC 0005 §8; spec Appendix A.8

(The version 1 fixtures are `tests/fixtures/` outside `v2/` until P24 moves them to `v1/`; this task adds the migration cases among them.)

`migrate.rs`, in the pure subset: given a version 1 listing and its manifests, a plan. One vault with files (any kind): its manifest folded into
`fjord.json` (`encryption`, `fileNaming`, `content` = its path), its guard to the root, its recipients file removed, every payload confirmed or
re-encrypted to the one key (the plan lists them; the caller decrypts and encrypts). Several vaults with files, or an encrypted one with files
outside it that version 2 would not allow in the clear: no plan in place, but a proposed split (which vault becomes which repository) that the caller
shows and runs only on confirmation. Doc ids are untouched. A repository in a checkout is refused.

**Accepts when:** every fixture under `tests/fixtures/v1/` gets the plan the test expects; a plan, applied, leaves a version 2 repository that verifies
clean and in which every file decrypts with the one identity to the bytes it had; nothing in the plan deletes a file whose contents are not written
elsewhere first.

- **Done as:**
  - **`migrate::plan`** (pure): an in-place plan (the root guard, the merge guard, a `.gitkeep`, the payloads, the new `fjord.json`, the removals,
    applied in that order), or a split into one repository per vault with files (new `fjord.json`, `.gitattributes`, `.gitignore`, `README.md` from
    the version 2 templates, copies and payloads), leaving the original untouched. `texts_needed` says what to read; the caller says whether a
    checkout is under way, since a listing leaves out `.fjord/`.
  - **`migrate::reseal`** (with `crypto`): a payload is kept byte for byte only if its header names one X25519 recipient **and** it opens with the
    chosen key alone (`crypto::identity_for`); otherwise it is decrypted with any identity that opens it, encrypted to the chosen key, and checked
    to open to the same bytes. Neither the recipients file nor the header says whose key a payload is for.
  - **Decided** (spec A.8 amended with the code): a vault with no files of its own counts for nothing, so a drive as `fjord init` made it (`Public`
    and an empty `Private`) migrates in place; when no vault holds files, an encrypted one is chosen; an empty plaintext vault keeps a `.gitkeep`.
    Only an encrypted vault with outside files forces a split (the spec's rule, where this task's earlier wording said any plaintext files outside the
    vault). A guard counts as changed only if it says a rule the version 1 guard does not; comments are not rules.
  - **The listing is every file on disk** but git's and `.fjord/`'s, ignored ones too (a host's tree, which has none, for the web): a listing of
    what git would commit would hide a file in the clear that a vault's guard ignores, and the migration would remove the guard.
  - **The keys left behind** (listed in the recipients files besides the chosen one) are returned, since they still open the history (§11.4).
  - **Refused:** not version 1; a checkout; files in the clear in an encrypted vault; `.age` files in a plaintext one; nested vaults; a manifest that
    cannot be read; encryption settings that are wrong; an encrypted site; a guard with added rules; `content` or `encryption` already in
    `fjord.json`; no recipient or not an X25519 one; a new repository's name clash, or an id or time that cannot be written.
  - **What migration does not fix:** a defect in the content carries over to version 2 under its own code (`broken/E304` migrates in place and is
    still `E304`). A migration refuses only what it would itself lose or expose.
  - **Tests:** unit tests of the planner; `tests/migrate.rs`, every committed version 1 fixture's plan, and repositories made with the version 1
    planners and fresh keys migrated step by step, verified as version 2 with nothing to say and read back with the chosen key to the same bytes.
    Each refusal and the re-encryption rules switched off were caught.
- **Not here:** `tests/fixtures/v1/`, which P24 makes by moving today's version 1 fixtures; fixtures with real keys (an identity is never committed,
  so the round trips are made at test time); applying a plan with git, which is `fjord migrate` (P25).

### P27 CLI: work in a version 2 repository

**Status:** ✅ Done

**Design:** RFC 0005 §6; spec §6.6, §6.7, §9.1. Split from P22 and P24 on 2026-11-27: the checkout and sync's merge are the command-line tool's
code. It comes **before P24**, so that no state has `init` making repositories that commands cannot work in.

In an encrypted repository a `.gitignore` below the root is read after the root guard and can let a file back in (`fjord-cli`'s
`tests/v2_guard.rs`), so every commit a command makes first refuses on any file in the clear (`E201`), such a `.gitignore` among them; before an
adoption's checkout, which would encrypt it (it is in the plan's `to_encrypt`), the command says so.

Every command that works in a repository works in a version 2 one, while `init` still makes version 1: `new`, `ls`, `grep`, `status`, `open`,
`encrypt` and `decrypt` (the checkout of the repository, its record under `.fjord/local/`, and `--permanent` the conversion, from P22's planners),
`sync` (decrypting both sides and their base, merging, and sealing through `store::Writer`), and `key new | show | replace` for the one identity
(`replace` re-encrypts every file to a new key, commits, and says that history still opens with the old one). A command may write version 2 only
once it is ported; the others keep refusing. The README is the command reference (`readme_commands.rs`).

**Accepts when:** the checkout tests of §6.6 pass per repository (nothing written before every file decrypts, nothing published during it, nothing
destroyed on a changed payload); `sync` resolves divergent edits to one encrypted Doc, and keeps both sides when it cannot; the cross-validation
with the reference `age` binary passes both ways with the one recipient; the identity still arrives as a path or on stdin (invariant 2).

- **Done as:**
  - **`fjord_core::repository`** walks a version 2 repository's content. `ls`, `grep` and `status` read it.
  - **One gate** for a command that writes both versions (`open_for_writing`): version 2 is written, a newer one and a
    `fjord.json` that does not say its version are not. `rekey`, `vault`, `key add | list | remove`, `export`, `import` and
    `verify --fix` still refuse version 2 and say it has no vaults. A commit refuses while any file is in the clear, a nested
    `.gitignore` among them, or the guard is gone.
  - **The repository is named `.`** (`fjord decrypt .`, `fjord encrypt .`): a bare `fjord decrypt` must not start a checkout,
    which §6.6 rule 1 wants asked for. `path` stays required.
  - **The checkout is written once,** over a vault or the repository. In both, a payload that would decrypt to a `.gitignore` or
    `.gitattributes` stays encrypted, a checkout git would see any file of is undone, and check-in refuses a link.
  - **`--permanent`** encrypts to one key an identity of yours holds, and is refused over staged changes, files git ignores,
    links, `.age` files, a nested git repository and a site; `--commit` needs a clean tree either way. What §6.5 and §6.7 require
    to be said is said with `--yes` too.
  - **`sync`** seals merged documents to the merged `fjord.json`'s recipient. It undoes the merge when one side changed the
    encryption or the format version, a file kept in the clear does not merge (theirs is kept in `.fjord/local/conflicts/`, since
    a copy beside it would be plaintext), or a file would be committed in the clear.
  - **A key replaced on one side:** `sync` encrypts what the other side added or changed meanwhile to the new key, and refuses
    without the new identity.
  - **`key replace`** adds the new key at the top of the identity file, saved before any file is rewritten, keeps the old ones,
    restores the repository if it cannot finish, and uses the same key when run again. It needs everything committed.
  - **`new`** refuses a name its folder already has, also where files are named by id (two could not both be checked out); a
    made-up name takes a number. In a site whose content is Jekyll's `_posts`, a post goes straight into it and a draft needs a
    path.
  - **`FORMAT_VERSION` stays 1** (the module writes 1); the CLI computes `readOnly` itself.
  - **Fixed on the way,** released in 0.5.0 and in the CLI's changelog: `sync` committing over a merge left unfinished, which
    dropped one side of a conflict from the tree; `open` and `sync` in vaults that name files by id.
  - **Tests:** `fjord-cli`'s `tests/v2_*.rs`, with the `age` cross-checks both ways (`v2_age`, now run by CI's cross-validation
    job). Refusals and safeguards were switched off one at a time; each was caught but three that nothing could tell apart: the
    site refusal and the refusal to convert a checked-out repository, both made again further on, and the read-back of a payload
    `key replace` re-encrypts, which only a faulty writer would fail.
- **Not here:** `init` making version 2, and `export` and `import` of a repository (**P24**); `fjord migrate` (**P25**); the
  module (**P26**).


### P24 CLI: one repository, one key

**Status:** 📋 Planned

**Design:** RFC 0005 §6. After P27.

**Carried from P21:** once nothing writes version 1, rebuild `tests/fixtures/conforming/` as version 2 and move today's version 1 fixtures to
`tests/fixtures/v1/`; decide whether `verify` keeps checking a version 1 repository or reports only that it should be migrated (a new diagnostic),
and if it stops, retire the version 1 codes (`E106`, `E108`, `E111`, `E202`, `E204`, `E207`, `E306`, `W601`, `W602`) into the explained gaps; take
the vault parts out of the `verify --json` schema, as a breaking change of the CLI.

**Carried from P27:** the commands already work in a version 2 repository. What is left of version 1 in the CLI is `init`, the
commands that only know vaults, the version 1 halves of `crypt`, `checkout`, `convert`, `sync`, `new`, `open` and the guard, and
`cmd::check`'s own `readOnly`, which goes once `FORMAT_VERSION` is 2.

**Carried from P22:** the rebuilt `tests/fixtures/conforming/` is exactly `scaffold::v2::plan_new`'s plaintext drive (`welcome.md` at the root,
the version 1 root `.gitignore` template), since `init`'s test holds its output to that fixture. Once nothing uses them, remove `vault.rs`, the version 1 planners of `scaffold` and `adopt` and the vault forms of `store`
(the module with P26). `fjord-core` takes the recipient when a repository is made, so an encrypted `init` needs the identity before it plans.

`fjord init --kind … --encrypt | --no-encrypt` (journal encrypted by default, drive plaintext, site refuses `--encrypt`), with `--identity <file>`
or a new identity written outside the repository with today's warning. `export <dir>` and `import <dir>` of the repository. Removed: `vault`,
`rekey`, `key add | list | remove`, the vault arguments, `init --adopt --encrypt-existing`'s vault form (it applies to the repository). The README
is the command reference (`readme_commands.rs`), and its "Changed since" section says what went.

**Accepts when:** `fjord init x && cd x && fjord verify` exits 0 for each kind and each choice; `readme_commands.rs` passes; a removed command exits
2 with a message naming what replaced it.

### P25 CLI: `fjord migrate`

**Status:** 📋 Planned

**Design:** RFC 0005 §8

`fjord migrate` applies P23's plan, after showing it, in one commit, refusing during a checkout; it asks for the identity when payloads must be
re-encrypted, and confirms each payload opens before the old one goes (§6.6 (8)). With several vaults it prints the proposed split and runs it only with
`--split`, each vault becoming a repository in a directory the person names, its history left in the original. `--json` reports the plan.

From P23: it gives the plan the files `verify` walks (every file on disk but `.git/` and `.fjord/`), never `git ls-files`; OS files such as
`.DS_Store` then count as files in the clear, so it names them and asks for them to be deleted first. It says which keys are left behind and
what they still open. The plan's order does not by itself keep a migration whole: a run that fails after `fjord.json` becomes version 2 leaves
version 1's recipients file in the clear (`E201`), so a failed run restores the working tree.

**Accepts when:** each `v1/` fixture, copied and migrated, verifies clean as version 2, and every file decrypts with the one identity; an interrupted
migration leaves the repository either version 1 or version 2, never a mixture; the owner has migrated their own repositories with it (the leg's gate).

### P26 `fjord-wasm`: version 2 and the migration plan

**Status:** 📋 Planned

**Design:** RFC 0005 §2, §8

(The version 2 fixtures of P21 join `discovery.json` here.)

The module's API without vaults (discovery from a listing, manifests, the guard, the plans of P22) and P23's plan, for the web client. Its README
changes with it.

**Accepts when:** the module agrees with the CLI on every fixture, version 1 and 2 (the web's tests hold it to that); the plan for each `v1/` fixture
equals the CLI's.

## 5a — Keys

### 5a.1 Sign-in on `@sovereignfs/auth`

**Status:** 📋 Planned

**Design:** RFC 0005 §3 (the prerequisite gap); Shopper's [ADR 0001](https://github.com/sovereignfs/shopper/blob/develop/docs/adrs/0001-sign-in-on-sovereignfs-auth.md); `sovereign/docs/specs/auth.md`

Fjord Web's sign-in moves from better-auth configured by hand onto `@sovereignfs/auth`, as Shopper's did: the package's flows (the sign-in value
derived in the browser, never a password; passkeys and the second step; core as a way in by `sub`), its account tables (better-auth's moved by the
migration the package checks and records, on both dialects), and the session's key secret at `/api/auth/sv/key-secret`. A local password account
moves once at its next sign-in (the page sends the old password and the derived value together; the one time a password reaches the server again).
DESIGN §6 and the CLAUDE.md rules on sign-in are rewritten for it.

**Accepts when:** every sign-in test still passes over real requests on all three database legs, each security behaviour (origin check, lockout,
sessions ended on a reset, the first-account rule) seen to fail with it switched off; no request carries a password after the move; a local account,
a core account and a linked one each sign in; `/api/auth/sv/key-secret` answers only the session's own pages and is gone with the session.

### 5a.2 Fjord's own app vault, for accounts with no core

**Status:** 📋 Planned

**Design:** RFC 0005 §3; sdk §9.5

`AppVault` on Fjord's database (`vaultMigrations`, recorded apart from Fjord's own), `vaultRoute` at `/api/auth/vault`, `localVault` in the page:
keys set up at the first sign-in, the recovery kit shown once (`RecoveryKit` from `@sovereignfs/ui`) and confirmed, unlocking with the kit after a
forgotten password, a password change through `prepareChange` and `finishChange`. A passkey sign-in asks for the password once per browser session to
unlock, and says why. `src/keys/` gains one interface over both sources (`open`, `unlock`, `forget`), as Shopper's. The account's vault rows are
deleted with the account (`people.ts`).

**Accepts when:** a new local account sets up, signs out and in on another browser, and opens; the kit opens after a reset; nothing the vault route
stores or answers opens without the person's secret (a test reads every row); the route refuses another origin and a request naming another `sub`.

### 5a.3 Key release from core

**Status:** 📋 Planned

**Design:** RFC 0005 §3; sdk §9.3; Sovereign RFC 0005 §4

`sovereign.manifest.json` gains `"encryption": { "return": "/keys/return" }` (and the `keys` scope with it); `appKeys` with
`secretPath: '/api/auth/sv/key-secret'`; the return page calls `receive()`. Locked, a page shows `LockedState` with `unlock()`. A local account linked
to core uses core's key once linked, and linking moves the vault's records (sdk §9.5).

**Accepts when:** against the fake Sovereign, a release round-trips and every refusal of sdk §9.3 is tested (another `state`, another `sub`, an old
answer, a changed signing key); the manifest passes its schema test; a session ended by back-channel logout leaves nothing in the browser that opens.

### 5a.4 The age key on the server

**Status:** 📋 Planned

**Design:** RFC 0005 §3, Security considerations (escrow, decision 9)

A table `age_identity` (both dialects: `account_id`, `recipient`, `wrapped`, `created_at`, `replaced_at`), holding the identity wrapped by the app key
(AES-256-GCM, associated data binding `sub`, purpose and recipient). The identity is made in the browser at the first moment one is needed, opened
from here, and never sent in the clear. *Settings › Your key*: export as an `AGE-SECRET-KEY-1…` file after the password again, import one the CLI
made, replace it (P24's `key replace` in the browser). The IndexedDB identity of phase 2 (`src/keys/store.ts`) is moved once: the old passphrase
typed, the identity wrapped and stored, IndexedDB cleared; the scrypt store, its idle lock and second passphrase go. Before a person's first
encrypted repository, on an instance whose core has escrow on, the page says that the core's owner can open their encrypted repositories. Deleted
with the account.

**Accepts when:** the server never receives an identity in the clear (a test searches every request and row for the key's bytes, in plain, base64
and hex); a row moved to another account or purpose does not open; export and import round-trip with the CLI's `fjord decrypt`; the IndexedDB move
works once and leaves nothing behind; the escrow sentence is shown exactly when escrow is on.

## 5b — Repositories with no vaults

### 5b.1 Browsing a repository with no vaults

**Status:** 📋 Planned

**Design:** RFC 0005 §7; DESIGN §8

The repository is its listing: no vault level in `kinds/`, `browse/` or the addresses (`/repo/<repo>/v/<vault>/…` redirects to its place, or
retires). _Create a new vault_ and the default vault (`account_default`'s vault part) go; _Encrypt this repository…_ and _Make this repository
plaintext…_ are repository settings, refused for a site. Creating a repository offers each kind's default (a journal's plaintext choice with its
warning). An encrypted repository's root `README.md` is shown as plaintext, with a note that anyone who reads the repository reads it. Setup of an
existing repository writes `fjord.json` (and the guard, if encrypted) only. A version 1 repository is read and shows 5b.3's offer.

**Accepts when:** every kind opens as version 2 from the format module's answer; no address names a vault; an old address leads to the same file or
says it is gone; DESIGN §8 says *as built*.

### 5b.2 Writing in an encrypted repository

**Status:** 📋 Planned

**Design:** RFC 0005 §2, §7; web-2.md 2b.2–2b.5

Create, open, edit, rename, move, delete and put back in an encrypted repository with the person's one key: every payload to exactly
`encryption.recipient`, and a repository whose recipient is not the person's own key is read-only with the reason. 2b.6 (moving between vaults) goes;
moving a file between repositories of different encryption is a copy with the warning 2b.6 gave. Put back keeps the phase 2 finding 1 rule per
repository (an encrypted repository takes only payloads).

**Accepts when:** the phase 2 hostile-API tests pass rewritten per repository (nothing plaintext written into an encrypted repository by any route,
the guard and `fjord.json` not deleted or moved by a call); a file made here decrypts with the CLI and the exported key.

### 5b.3 Moving a version 1 repository

**Status:** 📋 Planned

**Design:** RFC 0005 §8

The offer on a version 1 repository: the plan from P26, shown file by file; payloads re-encrypted in the browser to the person's one key when the vault
had several recipients (opening each with the old IndexedDB identity, or an imported one); one commit, never forced. Several vaults: the proposed split,
run only on confirmation, each into a new repository the person connects or makes here.

From P23: the plan's listing is the git host's tree, which holds no ignored file, so nothing is hidden from it. The offer names the keys left
behind and says they still open the history.

**Accepts when:** each `v1/` fixture, on `MemoryProvider` and the git-backed fake, migrates to what the CLI's `fjord migrate` makes; an interruption
leaves version 1 or version 2, never a mixture; nothing is offered for a repository the token cannot write.

## 5c — What the server stores

### 5c.1 Drafts encrypted at rest

**Status:** 📋 Planned

**Design:** RFC 0005 §5 (decision 7); DESIGN §11

A plaintext repository's draft is encrypted in the browser (`encryptContent` under a document key wrapped by the app key) before it is saved;
an encrypted repository's draft stays age bytes. A version is made by the browser (or, for a plaintext repository, the browser sends the plaintext for
that one commit); idle versions (1b.13) are made when one of the person's pages is open or at their next visit, never by the worker alone, which
keeps only jobs that need no content. A guest editing through a link (1c) encrypts under the key the link carries (5c.2).

**Accepts when:** a test writes a draft carrying a random marker and finds it nowhere in the database, in plain, base64 or hex; an idle draft is
committed at the next visit and not lost; DESIGN §11 says what changed.

### 5c.2 Comments encrypted, the key in the link

**Status:** 📋 Planned

**Design:** RFC 0005 §5 (decision 8); DESIGN §13

Each document's comments are encrypted under a comment key: the owner holds it wrapped by the app key, an account it is shared with by `share()`
where a core serves their keys, and a share link carries it after `#` (as Shopper's), so an anonymous commenter's browser encrypts and reads and the
server never has it. A link's fragment is read and removed from the address at once. Revoking a link makes a new key for later comments. The live
stream says only that comments changed; a notification or mail says who commented on which document, never what. Anchors' quotes are encrypted with
the text.

**Accepts when:** the marker test finds no comment text, quote or name of a file in any row; a link without the fragment opens nothing; the limits of
1d.4 still hold; a revoked link's holder cannot read a comment made after.

### 5c.3 Share and sealed-link records

**Status:** 📋 Planned

**Design:** RFC 0005 §4, §5

What the server keeps of a share that it does not need to read is encrypted: a sealed copy's title and the share's labels. Sealed links (2c.1) with
the key in the fragment move onto the SDK's document key and `encryptContent`; the password form moves only if the SDK exposes a password KDF, and
otherwise stays on age's scrypt (the task records which). A **public** published page stays readable, and its panel says so.

**Accepts when:** a sealed copy made before still opens; a new one opens in another browser with the link alone; the marker test finds nothing of it.

### 5c.4 Repositories on this server, always encrypted

**Status:** 📋 Planned

**Design:** RFC 0005 §5 (decision 6); DESIGN §7a

A repository kept on the server is made as an encrypted drive or journal (version 2, the person's key), so the server holds only age bytes and moves
them to git as it does now. Making a plaintext one is no longer offered. An existing plaintext one is offered encryption in the browser (5b.1's
conversion) or a move to git as it is; nothing is changed without the person's choice.

**Accepts when:** `LocalProvider` refuses a plaintext content file in a repository kept here; the move to git still checks every blob id; the marker
test finds no file's text in `local_blob`.

## 5d — Review

### 5d.1 Security review of the two layers

**Status:** 📋 Planned

**Design:** RFC 0005, Security considerations; `sovereign/docs/encrypting-an-app.md`

As phase 2's review: what is promised (safe from someone who reads the server, its disk or its backups, and from anyone who reads an encrypted
repository; not from whoever runs the server), tried against the running app; each promise a test seen to fail with the protection off; the marker
test of `encrypting-an-app.md` over every table and stored file. `docs/security-review-phase-5.md`, `clients/web/docs/encryption.md` in the suite's
words with "Not yet audited", the operators' note on escrow, and DESIGN §15 rewritten.

**Accepts when:** every row of the review's table is a test or a stated exception; the marker test passes; nothing says the operator "cannot" read.

### 5d.2 The other clients' designs and the suite's words

**Status:** 📋 Planned

**Design:** RFC 0005, Gaps and changes (Mobile, MCP, Docs)

`clients/mobile/DESIGN.md` and `clients/mcp/DESIGN.md` without vaults, and with the key model open as RFC 0005 leaves it (the exported identity file
until the SDK has a release for a native client); their epics' tasks that name vaults rewritten. The repository's README, ROADMAP and RFC 0002/0003
("superseded in part by RFC 0005") say what is now true; RFC 0005's status says it is implemented.

**Accepts when:** `grep -ri vault` over the docs finds only history (changelogs, implemented RFCs, security reviews) and the format's migration text.

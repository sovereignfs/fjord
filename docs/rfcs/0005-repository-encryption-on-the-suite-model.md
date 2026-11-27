# RFC 0005 — One repository, one key: encryption on the suite's model

| | |
| --- | --- |
| **Status** | Accepted by the owner on 2026-11-27, with its nine decisions (see [Decisions](#decisions)); to be built as [workstream 0004](../workstreams/0004-one-repository-one-key.md) |
| **Date** | 2026-11-27 |
| **Author** | Claude Code, from the owner's brief of 2026-11-27 |
| **Scope** | [`docs/specs/Fjord.spec.md`](../specs/Fjord.spec.md) §1.3, §2, §3, §4 (withdrawn), §6, §7, §9, §10, §11, §12 — a breaking format change; `fjord-core`, `fjord-cli`, `fjord-wasm`, `schema/`, `tests/fixtures/`; Fjord Web ([`clients/web/DESIGN.md`](../../clients/web/DESIGN.md) §5–§17); the designs of [`clients/mobile`](../../clients/mobile/DESIGN.md) and [`clients/mcp`](../../clients/mcp/DESIGN.md) |
| **Builds on** | Sovereign [RFC 0005](https://github.com/sovereignfs/sovereign/blob/develop/docs/rfcs/0005-end-to-end-encryption.md) (keys, key release, the app vault), sdk §9.3–§9.5, `encrypting-an-app.md`; Shopper [RFC 0001](https://github.com/sovereignfs/shopper/blob/develop/docs/rfcs/0001-encryption-the-server-cannot-read.md) and its two amendments |
| **Tasks** | [`docs/epics/web-5.md`](../epics/web-5.md): P21–P26, 5a–5d |
| **Workstream** | [0004 — One repository, one key](../workstreams/0004-one-repository-one-key.md) |
| **Withdraws** | Vaults ([RFC 0002](0002-kinds-second-pass.md)'s vault at any depth, [RFC 0003](0003-vault-encryption-lifecycle.md)'s per-vault conversion, which becomes per repository) |

## Summary

The owner's brief: the encryption is messy; adopt the suite's end-to-end model, as Sovereign core and Shopper have; keep the
three kinds; remove vaults; one `fjord.json` at the root; a drive is plaintext unless its owner turns encryption on, a journal is
encrypted unless its owner turns it off, a site is never encrypted; two layers, the suite's on top for everything the server holds,
and age underneath for content, with **one key per person** instead of a recipients list.

This RFC turns that into a plan:

1. **No vaults.** The repository is the unit. `fjord.vault.json`, the `vaults` array, nested-vault rules and per-vault
   recipients go. `fjord.json` says whether the repository is encrypted, and how.
2. **Two layers, with a hard boundary between them.**
   - **Layer 1, the suite's** (`@sovereignfs/sdk`: app key from core's key release, or Fjord's own app vault with no core):
     encrypts, in the browser, **what Fjord's server stores**: the person's age identity, drafts and working copies, comments,
     share records, repositories kept on the server before they move to git, and anything cached. **It never touches a byte that
     is committed to git.**
   - **Layer 2, age**: the **only** cryptography in a repository. A repository's files are encrypted to exactly one age
     recipient, its owner's key, so `age -d -i key.txt` still recovers every file with no Fjord software (spec §1).
3. **One age key per person,** made in the browser, kept on the server wrapped under layer 1's app key, exportable as an ordinary
   `AGE-SECRET-KEY-1…` file for the CLI, and recoverable through the suite's recovery kit (and escrow, where the owner of a core
   turned it on). It replaces the passphrase-sealed identity in IndexedDB.

## Motivation

- **Three ideas carry one decision.** Today a repository has a kind, any number of vaults, each with its own manifest, encryption,
  recipients file, guard, file naming and checkout state. A journal must have exactly one vault, a site exactly one plaintext one,
  and a drive may mix. That is where most of the format's rules, diagnostics (`E106`–`E112`, `E2xx`, `E302`, `E306`, `W601`,
  `W602`) and the web client's special cases live (finding 1 of the phase 2 review was a file put back across the line between a plaintext and an encrypted vault, and finding 3 the API reaching a vault's own machinery files).
  With the repository as the unit, every one of those cases disappears.
- **Recipients lists are a model nobody uses well.** One identity per browser, sealed by a passphrase the person must remember on
  top of their sign-in, and a recipients file anyone with write access can extend (phase 2 review, finding 5 / exception E5).
  The suite already answers "how does a person hold a key across devices, recover it, and never type a second secret": sign-in
  unlocks it.
- **Fjord's server reads more than any other app of the suite.** Shopper, Tally and Wallet encrypt what people write; Fjord's
  drafts of plaintext files, its comments and its server-side repositories are plain in its database.

## Current state

- Spec §2.3/§4: vaults at any depth, each with `fjord.vault.json`; §6.2 recipients file, every file to **all** recipients; §6.5
  per-vault `.gitignore` guard; §6.6 checkouts per vault; §6.7 conversion per vault (RFC 0003); §7 `fileNaming` per vault.
- `fjord-core`: `vault.rs`, `scaffold.rs`, `adopt.rs`, `verify.rs`, `container.rs`, `crypto.rs`; ~40 source files mention vaults.
  CLI: `vault`, `key`, `rekey`, `encrypt/decrypt <path|vault>`, `export/import <vault>`, `init --adopt --encrypt-existing`.
- Web: ~150 files mention vaults. The identity is an age key per browser, scrypt-sealed in IndexedDB (`src/keys/store.ts`).
  Encrypted files are decrypted in the browser and the server only ever holds age bytes for them (`src/encrypted`, `src/working`).
  Credentials are sealed by the server under `FJORD_ENCRYPTION_KEY` (`src/crypto`). Comments, plaintext drafts, share records and
  `LocalProvider` repositories are plain in the database. Addresses carry a vault (`/repo/<repo>/v/<vault>/…`).
- Manifest 5, `@sovereignfs/sdk` 2.11.0, no `encryption` in `sovereign.manifest.json`, so no key release yet.

## Design

### 1. The boundary between the layers (decided, 1)

The build brief says "any cryptography other than unmodified age" is out of scope, and the spec's first promise is that a
repository can be recovered with a text editor, `git` and `age`. The suite's formats (SVE1 chunks, HPKE, Argon2id) are not age. So:

| | Layer 1: the suite's | Layer 2: age |
| --- | --- | --- |
| Protects | What Fjord's **server** stores: its database, its disk, its backups | What the **git host** and anyone who reads the repository stores |
| Key | The app key: core's key release when hosted, Fjord's app vault standalone | The person's one age identity |
| Covers | The wrapped age identity; drafts and working copies; comments; share and sealed-link records; any cache or index | Every content file of an encrypted repository, and of every repository kept on the server (decided, 6) |
| Never covers | Anything committed to git | Anything not in git |

**What this does not change, said plainly** (`encrypting-an-app.md` forbids saying more): for a **plaintext drive** and a **site**,
the server fetches every file from the git host to show and edit it, and so reads them while it works, as the git host does. Layer 1
keeps them out of Fjord's database and backups; it cannot keep them from a running server, nor from whoever runs it, who serves the
page's code. The product says "the server stores nothing it can read" only where true, and never that the operator "cannot" read.

*An alternative, recorded in [Alternatives](#alternatives-considered): the browser talks to the git host directly, so a plaintext
repository's files never pass through Fjord's server at all. It is a different product (credentials in the browser, CORS, no
worker), and is not proposed.*

### 2. The format

**`fjord.json` is the only manifest.** Proposed shape:

```json
{
  "fjord": 2,
  "id": "01jagc4k7pqw2xn8rvty5zb3md",
  "name": "Journal",
  "createdAt": "2026-11-27T09:34:00Z",
  "kind": "journal",
  "encryption": {
    "tool": "age",
    "recipient": "age1…",
    "suffix": ".age",
    "container": "tar",
    "armor": false,
    "fileNaming": "id"
  }
}
```

| Field | Change |
| --- | --- |
| `vaults` | **Removed.** |
| `encryption` | **New**, `null` or the object above. Absent is read as `null`. |
| `encryption.recipient` | **One** `age1…` X25519 recipient, inline, replacing the recipients file. (`age -r <it>` encrypts; `age -d -i <identity>` decrypts.) |
| `encryption.fileNaming`, `container` | Moved here from the vault manifest; the rules of §6.4 and §7 are unchanged, applied to the repository. |
| `content` | **New, optional**: the directory, from the root, that is the kind's content (`src/content` for an Astro site, `_posts` for Jekyll, `entries` for a journal). Absent means the root. Replaces "the vault is where the engine reads". |
| `kind`, `<kind>` settings | Unchanged. |

**Kinds:**

| Kind | Encryption | Default when created |
| --- | --- | --- |
| `drive` | Optional | **Off.** The owner may turn it on, at creation or later (§6.7 per repository) (decided, 4). |
| `journal` | Optional | **On.** The owner may create it plaintext, by an explicit choice, and a client says what that means (decided, 4). |
| `ssg` | **Forbidden**: `encryption` MUST be `null` | — |

**What stays plaintext in an encrypted repository.** The guard is one root `.gitignore` (spec §6.5), re-permitting `*.age`,
`fjord.json`, `.gitignore`, `.gitattributes` and a root `README.md` (decided, 5: so a repository on a host says what it is; a client
warns that it is readable by anyone who reads the repository, and never writes into it on its own). Every
other file, at any depth, MUST be an age payload. "Files outside every vault" no longer exist for drive and journal; for a site
they are the engine's files outside `content`, which is plaintext anyway.

**Mixed repositories are gone.** A drive that today has a `Public` and a `Private` vault becomes two repositories (§8).

**Unchanged:** §5 paths, §8 Docs and frontmatter, §8.3 identifiers, §9 `.gitattributes` and the merge-on-plaintext rule, §6.1 (age,
unmodified), §6.3 suffix, §6.4 containers, §6.6 checkouts (now of the repository: `fjord decrypt .`), §6.7 conversion
(now of the repository; a site refuses).

**One recipient.** A writer MUST encrypt to exactly `encryption.recipient`. A reader MUST be able to decrypt with that identity.
A reader accepts a payload with several stanzas (one from today's multi-recipient vaults), since age decrypts it with any one of
them, and a writer never writes one (settled in P21); `verify` warns (`W607`). A payload with no X25519 recipient at all is an error
(`E308`).

**Format version.** `fjord: 2` (decided, 2), with version 1 readable and migrated by an explicit command (§8), because version 1 is
written by released CLIs and lives in people's repositories. A v1 client meeting a v2 repository already refuses to write (§10.1),
which is exactly right. Breaking version 1 in place was rejected.

### 3. The person's key

- **One age X25519 identity per account,** made in the browser at the first moment one is needed (the first encrypted repository,
  or the first unlock if the person has none). Not per repository, not per device.
- **Kept on the server, wrapped by the app key** (AES-256-GCM, associated data binding `sub`, purpose and the recipient), in a new
  table `age_identity` (`account_id`, `recipient`, `wrapped`, `created_at`, `replaced_at`). This is Shopper's Amendment 1 (2):
  each member's own key wrapped under their app key, since `localVault` has no `identity()`. The server holds ciphertext and a public
  key. `FJORD_ENCRYPTION_KEY` keeps sealing only what the server needs itself (git host credentials), as in Shopper.
- **The app key:**
  - **Hosted on a core**: `appKeys({ core, clientId, returnTo })` (sdk §9.3). `sovereign.manifest.json` gains
    `"encryption": { "return": "/keys/return" }` and the `keys` scope. Passkeys that unlock, the recovery kit and escrow are core's.
  - **Prerequisite gap — the session's key secret.** The SDK serves it from `nextAuth` or from `@sovereignfs/auth/server`'s
    `keySecrets`. Fjord runs better-auth directly and uses neither. Shopper solved the same question by moving onto
    `@sovereignfs/auth` (its ADR 0001), with the secret at `/api/auth/sv/key-secret` as `secretPath`. Fjord needs the same move,
    or its own route serving a per-session secret, before any of this works. Paths here follow Fjord's `/api/auth/…` layout.
  - **Standalone**: `AppVault` on Fjord's database, `vaultRoute` at `/api/auth/vault`, `localVault` in the page (sdk §9.5). Password
    sign-in sends the derived `svp1.` value, never the password (TOTP, a second factor after the password, is unaffected); the
    recovery kit is shown once after sign-up. **Passkey
    sign-in of a local account cannot unlock** without core: a person who signs in with a passkey is asked for their password
    (or passphrase) once per browser session to unlock. Existing local password accounts move once at their next sign-in, as
    Shopper's Amendment 1 (1).
  - A local account linked to a core uses core's key once linked; linking moves the vault's records (sdk §9.5).
- **Exportable** (spec §11.3): *Settings › Your key* gives the identity as an `AGE-SECRET-KEY-1…` file after the password again,
  for the CLI and for `age -d`. **Importable**: a person who already has a key from the CLI can bring it, so one key serves both.
- **Recovery**: the kit (and escrow) recovers the app key, which opens the wrapped identity. Without the kit, the password and the
  exported file, an encrypted repository is gone for good, and the product says so before the first one is made.
- **A new key** (compromise, or by choice): make one, re-encrypt every file of every encrypted repository of the person to it,
  commit; history still opens with the old one (§11.4 is unchanged in substance, simpler in practice: there is one key to retire).
  The old key stays in `age_identity` with `replaced_at`, so history stays readable in the app.

### 4. Sharing, with one key per person

A recipients list was how a second person read an encrypted vault. With one recipient there is no second reader of a repository.

- **Repositories with several people encrypted to them are not supported.** A collaborator can still write to a plaintext drive
  through git; an encrypted repository is one person's (decided, 3).
- **Sealed links** (2c.1) keep working: a snapshot sealed in the browser, the key in the fragment or derived from a password. Proposed
  to move them from age passphrase/X25519 onto the SDK's document key and `encryptContent`, so one primitive set serves layer 1;
  they are server-stored, so they are layer 1's anyway. The key-in-fragment form moves freely; the **password** form moves only if
  the SDK exposes a password KDF (today Argon2id is reachable only inside `localVault.derive`), otherwise it stays on age's scrypt.
- **Sharing with a person of the same core** (not a link) becomes possible later through `share()` and `checkPerson` (sdk §9.4),
  for server-held copies only, never as a second age recipient. Standalone, with no core, there is no person-to-person sharing
  (sdk §9.5, "Not here").

### 5. What layer 1 encrypts on the server

| Data | Today | Decided |
| --- | --- | --- |
| The age identity | In the browser only, scrypt-sealed | `age_identity`, wrapped by the app key |
| Drafts / working copies of an encrypted repository | age bytes | Unchanged (already ciphertext); optionally wrapped again |
| Drafts / working copies of a plaintext repository | Plain | `encryptContent` under a per-document key the owner's app key wraps. **Consequence:** the idle worker cannot commit a plaintext draft by itself any more; the browser commits, or sends the plaintext for the one commit (decided, 7). Idle versions (1b.13) are therefore made when a page of the person is open, or at their next visit, never by the worker alone; the worker keeps only jobs that need no content. |
| Comments | Plain | Encrypted under a comment key of the document's (decided, 8). The owner holds it wrapped under their app key; a share link carries it after `#`, as Shopper's links do, so an anonymous commenter's browser encrypts and reads comments and the server never has the key. Revoking a link makes a new key for later comments. Notifications and mail carry no comment text (Sovereign RFC 0005 §8). |
| Share and published-page records | Plain | Encrypted where the server need not read them. A **public** published page is public by nature and stays readable; say so. |
| `LocalProvider` repositories (3i) | Plain blobs in the database | **Always age-encrypted** (decided, 6): a repository kept on the server is an encrypted drive or journal until it moves, so the server stores only age bytes and can still move them to the git host itself, blob ids and all. Making a plaintext repository on the server is no longer offered; existing plaintext ones are encrypted by the person (a browser task, §8) or moved to git as they are, before the feature changes. |
| Caches, tree cache, search index | Plain paths and names | Paths of an encrypted repository with `fileNaming: "plain"` are visible on the host anyway; the cache keeps no content. Name it in the security doc. |
| Credentials, names, emails | Server-sealed (`FJORD_ENCRYPTION_KEY`) | Unchanged, as in Shopper: the server needs them. |

### 6. The CLI

- `fjord init` takes `--kind`, `--encrypt` / `--no-encrypt` (journal defaults to encrypted, drive to plain, ssg refuses), and an
  identity (`--identity <file>`, or makes one and writes it outside the repository, with the warning it prints today).
- **Removed:** `fjord vault …`, `rekey <vault>`, `key add|list|remove` (no recipients list), `export/import <vault>`.
  **Changed:** `encrypt`/`decrypt` act on the repository (`fjord decrypt .` begins the checkout; `--permanent` converts, RFC 0003's
  rules per repository); `key new|show|replace` for the one identity; `export <dir>` / `import <dir>` of the repository.
- **New:** `fjord migrate` (§8).
- The identity still arrives as a file path or on stdin, never in `argv` (invariant 2).

### 7. The web client

- **Keys** (`src/keys/`): `appKeys`/`localVault` behind one interface (`open`, `unlock`, `forget`, `identity`), as Shopper's
  `src/keys/`; the age identity opened from `age_identity` with the app key; `LockedState` from `@sovereignfs/ui` where locked; the
  15-minute idle lock and second passphrase go. Migration from IndexedDB: the person types their old passphrase once, the identity
  is wrapped under the app key and uploaded, IndexedDB is cleared.
- **Browsing**: no vault level. `/drive/<repo>/…` is the repository; `/repo/<repo>/v/<vault>/…` addresses are redirected or
  retired; _Create a new vault_, _Encrypt this vault…_ become repository settings (_Encrypt this repository…_ for a drive, refused
  for a site). The default vault (`account_default`'s vault part) goes.
- **Moving files in and out of vaults** (2b.6) and its review finding go: there is nowhere to move to inside a repository. Moving
  between repositories of different encryption is a copy with the same warning.
- **Setup of an existing repository** (`scaffold::plan_setup`) writes `fjord.json` only (and the guard if encrypted).
- **Manifest and SDK:** manifest gains `encryption`; the CSP keeps `'wasm-unsafe-eval'` (already there for age) for Argon2id.
- **Security review:** the phase 2 review's table is redone for the two layers, and the acceptance check of `encrypting-an-app.md`
  (a random marker in text, name and type, searched in plain, base64 and hex in every table and stored file) becomes a test.

### 8. Moving existing repositories

`fjord migrate` (CLI) and a one-time prompt in the web client, on a version 1 repository, at the owner's request:

- **One vault, at the root or the kind's content** (every journal, every site, most drives): the vault's manifest folds into
  `fjord.json` (`encryption`, `fileNaming`, `content` = the vault's path), the vault's guard moves to the root, the recipients file
  goes. If the vault was encrypted to several recipients, every file is re-encrypted to the person's one key (needs an identity that
  opens them all).
- **A drive with several vaults**, or plaintext files outside its one vault: not migrated in place. The command says which vaults
  would become which repositories, and splits only with explicit confirmation (each vault's history stays in the original).
- **Unique ids** of every vault manifest are dropped; Doc ids are untouched, so `/d/<id>` addresses survive.
- A migration is one commit, refuses during a checkout (§6.6 (6)), and leaves nothing undecryptable (§6.6 (8)).

## Gaps and changes, by component

| Component | Remove | Change | Add |
| --- | --- | --- | --- |
| **Spec** | §2.3, §4, recipients file (§6.2), "vault file" and "vault" terms, §12 "nested vaults" | §1.3, §2, §2.1 (discovery is just `fjord.json`), §3, §3.1 table, §6.2 (one recipient), §6.5 guard at root, §6.6/§6.7 per repository, §7 per repository, §10 levels (L0 no longer "discover vaults"), §11.2 (one recipient: "number of devices" no longer leaks), §11.4 | `encryption` and `content` in §3, version 2 and §10.1 migration note, the layer boundary in §11 |
| **Diagnostics** | Retire, never reuse: `E106`, `E108`, `E111`, `E202`, `E204`, `E207`, `W601`; `E302`/`E306` reworded per repository | `E112` (encrypted site), `E201`, `E208`, `W602` reworded for the repository | Encryption object malformed; more than one recipient written; `content` missing or outside the root; v1 repository (migrate). Each with a fixture under `tests/fixtures/broken/`. The retired codes join the explained gaps (`E107 \| E205 \| W603` in `diagnostics.rs`), and the README says why each is missing, or `readme_diagnostics.rs` fails |
| **`schema/`, fixtures** | Vault parts of the `verify --json` schema; `conforming/` rebuilt | — | A v1 fixture set for `migrate` |
| **`fjord-core`** | `vault.rs` discovery, per-vault scaffolding | `manifest.rs`, `verify.rs`, `scaffold.rs`, `adopt.rs`, `journal.rs`, `site.rs`, `merge.rs` (one recipient), `listing.rs` | `migrate.rs` (planner, pure subset) |
| **`fjord-cli`** | `vaults.rs`, `rekey.rs`, recipients in `keys.rs` | `init`, `crypt`, `checkout`, `convert`, `guard`, `adopt`, `sync`, `bulk`; README and `readme_commands.rs` | `migrate` |
| **`fjord-wasm`** | Vault APIs | Discovery and manifests | Migration planner |
| **Web** | Vault level of browsing, 2b.6, IndexedDB identity, default vault, plaintext repositories kept on the server, the worker committing drafts on its own | `keys/`, `encrypted/`, `sealed/`, `working/`, `comments/`, `local/`, `browse/`, `kinds/`, `journal/`, `site/`, addresses, settings, DESIGN §5, §7–§15, ROADMAP | `age_identity` table and migration; app vault tables (`vaultMigrations`); `/api/auth/vault`, the session's key secret (`/api/auth/sv/key-secret`, after the move onto `@sovereignfs/auth`), `/keys/return`; key export/import; migration prompt |
| **Mobile, MCP** (designs only) | Vault concepts | Key model, **open**: key release is a browser redirect with the key in the fragment, and the SDK has no release for a native client. Until it does, a native client takes the exported identity file, as the CLI does | — |
| **Docs** | — | AGENTS.md invariant 1 ("encrypted vault" → "encrypted repository") **and its out-of-scope line** ("any cryptography other than unmodified age" → "…in a repository": layer 1 is the suite's, on the server's data only), architecture diagram, RFC index; RFC 0002/0003 marked "Superseded in part by 0005" | `docs/encryption.md` in the suite's words, "Not yet audited" |

## Security considerations

- **Promise:** safe from someone who **reads** Fjord's server (database, disk, backups) and from anyone who reads an encrypted
  repository. **Not** against whoever runs the server, who serves the page's code; the CLI remains the answer for that threat, as
  the phase 2 review says.
- **One recipient is a smaller attack surface:** nobody with write access to a repository can add a recipient and receive future
  files (phase 2 exception E5 is closed by construction). The CLI SHOULD refuse to encrypt to a recipient that is not the person's
  own identity's public key.
- **One key is a larger blast radius:** a leaked identity opens every encrypted repository of the person, with all their history.
  Today a leaked browser identity opens the vaults it was a recipient of. Accepted by the brief; said in the product.
- **The key lives on the server, wrapped.** A guessed password can be tried against the standalone wrap at Argon2id's cost (Sovereign
  RFC 0005 §1.4); against a core's wrap, likewise. Today's scrypt-sealed file is in the browser only. This is the suite's trade, made
  knowingly.
- **Server never decrypts to help**, never logs content, a name or a type (`encrypting-an-app.md`).
- **The age key now reaches the core, through the app key.** Today only the person can open an encrypted repository on the git
  host. Under this design, a core whose owner turned **escrow** on can recover a person's account key, hence the app key, hence
  the wrapped age identity, hence every encrypted repository and all its history. Likewise a core (or a Fjord server) that serves
  altered code now reaches the age key, not only what a page shows. This is a real loss against today, **accepted** (decided, 9):
  escrow recovers Fjord as it recovers every app of the suite, and Fjord says so where it matters, before a person makes their
  first encrypted repository ("the owner of this server's Sovereign instance has turned on recovery, and can open your encrypted
  repositories") and in its documentation for operators.
- **Not yet audited.** Every page and doc that describes it says so.

## Alternatives considered

| Alternative | Why not |
| --- | --- |
| The suite's formats in the repository too (SVE1 instead of age) | Breaks the format's first promise (`age -d` recovers) and the build brief's scope line; ties a published format to an SDK |
| Keep vaults, change only keys | The brief removes them; most of the format's complexity is in them |
| Keep a recipients file, one line | Two places to look for one key, and a file anyone can append to; inline in `fjord.json` is visible and diffable. (The inline field is chosen.) |
| A key per repository, wrapped by the person's key | Limits a leak to one repository, but a second layer of age keys to keep and export; the brief asks for one key |
| Browser talks to the git host directly | The server would never see plaintext repositories at all, but credentials move to the browser, the worker and webhooks lose their role, and CORS limits hosts; a different product |
| Break version 1 in place | Repositories made by released CLIs would fail with no path forward |

## Decisions

Taken by the owner on 2026-11-27, each on the option this RFC recommended.

| # | Question | Decision |
| --- | --- | --- |
| 1 | The boundary between the layers | The suite's encryption covers only what Fjord's server stores; age is the only cryptography in a repository, so `age -d` still recovers it. The product says plainly that the server reads a plaintext repository while it works, and never that the operator "cannot" read |
| 2 | Format version | `fjord: 2`, with `fjord migrate` in the CLI and a prompt in the web client for version 1 repositories |
| 3 | Encrypted repositories with several people | Dropped: an encrypted repository has one reader, its owner. Sealed links remain; sharing with a person of the same core later, through SDK document keys, for server-held copies only |
| 4 | Defaults by kind | Drive plaintext unless the owner turns encryption on; journal encrypted unless the owner explicitly chooses plaintext, with a warning; site never encrypted |
| 5 | Plaintext files in an encrypted repository | Fjord's machinery (`fjord.json`, `.gitignore`, `.gitattributes`) and a root `README.md` |
| 6 | Repositories kept on the server (3i) | Always age-encrypted while on the server; the server stores only age bytes and moves them to git itself |
| 7 | Drafts of plaintext repositories | Encrypted at rest with the app key; the browser commits them, the worker no longer commits a draft on its own |
| 8 | Comments | Encrypted under a comment key per document, carried in a share link's fragment for anonymous commenters; nothing of a comment in notifications or mail |
| 9 | Escrow and the age identity | Accepted: a core with escrow on can recover a person's age key and so their encrypted repositories; said before a person's first encrypted repository and in the operators' documentation |

Still open, to settle in the workstream rather than here: the move onto `@sovereignfs/auth` for the session's key secret (a
prerequisite); how a native client gets the key while the SDK has no release for one; and whether password-sealed links move onto an
SDK KDF. Settled since: a reader accepts a payload with several age stanzas and a writer writes one only (P21).

## Implementation

| Task | Implemented |
| --- | --- |
| P21 | §2's format and the spec's version 2 text (§1–§12, version 1 in Appendix A); `verify` reads version 2 beside version 1 (`E113`, `E307`, `E308`, `W607`). Not yet: the writers, the retirement of vault codes, the v1-repository diagnostic, the rebuilt fixtures and the schema's vault parts, which P24 takes (P21 would otherwise have broken every writer, which still writes version 1) |
| P22 | §2 and §6's planning and writing in `fjord-core`: new, adopted and converted version 2 repositories, their templates, and a writer to the one recipient. Not yet: the checkout and sync (P27), the commands (P27, P24), the module (P26) |
| P23 | §8's migration plan and re-encryption in `fjord-core`, pure; spec A.8 amended: an empty vault counts for nothing, and only an encrypted vault with files outside it is split. Not yet: `fjord migrate` (P25), the web (5b.3) |
| P27 | §6's commands, but `init`, `export` and `import`: the CLI reads, writes, checks out, converts and syncs a version 2 repository, and shows and replaces its key. §6 amended: the repository is named `.`. Not yet: `init` making version 2 and `export`/`import` (P24), `migrate` (P25) |

Where this differs from the design above: a version 2 payload with several stanzas is a warning; the version 1 codes are not retired
while version 1 is checked; `--json` keeps `vaults`, empty for version 2, and adds `repository`.

The next step is a workstream that orders the tasks: spec and `fjord-core` (with `migrate`) first, the CLI, then `fjord-wasm`, then
the web client's move onto `@sovereignfs/auth`, its keys, browsing and migration, then the server-side data of §5, then the security
review.

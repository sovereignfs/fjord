# Fixtures

`conforming/` is one valid repository. `fjord verify` must exit 0 against it
with **no diagnostics at all** — not even a warning.

`documents/` is a second valid repository, with the one thing `conforming/` leaves out: a Doc named
`Public/plan.fj.md` beside one named `Public/idea.md`. Since spec §8.4 was withdrawn (RFC 0002) there is one kind
of Doc and `.fj.md` means nothing more than `.md`, so it must verify with no diagnostics and count both as Docs.
(It is separate from `conforming/` because `fjord init` must produce exactly what `conforming/` describes.)

`depth/` is a valid `ssg` repository whose one vault is `src/content`, below the root (spec §2.3): an Astro
site that already existed, adopted where its engine reads its content. The engine's files and its `src/layouts/`
are outside the vault. It must verify with no diagnostics.

`journal/` and `ssg/` are valid repositories of the two kinds that are not drives (spec §3.1), each
with exactly one vault. `journal/` has entries at the conventional dated paths and one that is not, a
`date` with a local offset and one that is a day alone, and tags in two spellings. `ssg/` is an Astro
site: its engine's files (`astro.config.mjs`, `package.json`) and a `README.md` are outside the vault,
which spec §2 permits. Both must verify with no diagnostics.

`broken/<code>/` is a minimal repository that triggers exactly diagnostic
`<code>` and nothing else: for example `broken/E201/` holds a plaintext file
inside an encrypted vault. Each is the same minimal conforming base — a
`fjord.json`, a `.gitattributes` with the `*.age -merge` guard, and one
plaintext `Public` vault — plus a single defect.

The suite lives in `crates/fjord-core/tests/fixtures.rs`, and
`every_diagnostic_is_covered` there fails if a code has no fixture and is not
recorded as deferred. Adding a diagnostic therefore means adding a fixture,
or saying in that file why it has none.

`broken/E103/` declares version 3, newer than any build reads.

## `v2/`: format version 2

The fixtures above are version 1 (repositories of vaults, spec Appendix A). Version 2
has no vaults, and its fixtures are apart, under `v2/`, until the clients that read only
version 1 move (ROADMAP P24, P26); they are not in `discovery.json` until then.

- `v2/conforming/` holds four valid repositories, each verifying with **no diagnostics**:
  `drive` (plaintext, its whole tree content),
  `journal` (encrypted, `fileNaming` `"id"`, tar containers), `encrypted-drive`
  (encrypted, plain names, ASCII armor) and `site` (an Astro `ssg` whose `content` is
  `src/content`, with the engine's files, one of them carrying an `id`, outside it).
- `v2/broken/<code>/` emits exactly `<code>`, for each code a version 2 repository can raise
  from its files.

Their `.age` files are real, written with the reference `age` to throwaway keys whose
identities are not kept: `verify` never decrypts. Migration tests need their own. They are
written by [`scripts/make-v2-fixtures.py`](../../scripts/make-v2-fixtures.py), which deletes
`v2/` and rebuilds it (new keys, so new bytes): change the script, not the files.

## `discovery.json`

What the filesystem walk said about every committed fixture — which directories are vaults, what each
file in them is and its size, which vault manifests are nested, and what `verify` counted — recorded
from the code **before** vault discovery was moved onto `fjord_core::listing` (ROADMAP P3).
`crates/fjord-core/tests/discovery.rs` holds three things to it: the pure function over a bare list of
paths, the CLI's own filesystem API, and `verify`. It is a recording, not something to regenerate: if a
change makes it disagree, the change is what needs explaining. Adding a fixture means adding its entry
(a test checks they are in step). Where a fixture declares a repository kind (spec §3.1), its `verify` entry records it as
`kind`; an entry without one is a drive.

## Why some fixtures are not here

A fixture for most of the `E5xx` path rules **cannot** be a committed
directory, and the reason is the rules themselves:

- A repository holding both `Notes.md` and `notes.md` does not check out on
  macOS, where the two names collapse into one file.
- One holding `CON.md`, `a?b.md`, or a name ending in a dot or a space does
  not check out on Windows at all.
- A path component over 255 bytes cannot be created on any mainstream
  filesystem, so it is reachable only by validating a name *before* writing
  it.
- A 25 MB file to trigger `W604` has no business in version control.

Committing those would make this repository unclonable on the very platforms
the rules exist to protect. So they are synthesised into a temporary
directory at test time instead, from the same scaffold the committed
fixtures use. `crates/fjord-core/tests/fixtures.rs` lists which codes are
covered which way.

## Placeholders to replace at M3

Two things here are shaped correctly but are not real cryptography, because
M1 performs none:

- **The age recipient** in `conforming/Private/recipients.txt` and in the
  encrypted `broken/` fixtures is syntactically valid — `age1` plus 58
  bech32 characters — but it is **not a real public key**, and no identity
  exists that can decrypt to it. M3 must replace it with a generated
  keypair, and record the test identity outside the repository.
- **The `.age` payloads** in `broken/E302/` and `broken/E304/` are
  placeholder text. M1 never opens a payload. As soon as M3 parses one,
  these will need to be real age files, or those fixtures will start
  emitting `E301` as well as the code they are named for.

## A trap when adding one

An encrypted vault's `.gitignore` is the §6.5 plaintext guard: it ignores
everything and re-permits only payloads and machinery. Git applies it to the
fixture like any other `.gitignore` — so a fixture whose defect *is* a
plaintext file in an encrypted vault cannot be committed with the canonical
guard in place, because git will refuse to track the file under test.

`broken/E201/` handles this the way the real failure happens: its guard has
been weakened by hand with an extra `!notes.md`. The guard still contains `*`
and `!*.age`, so `E208` does not fire, and `E201` is the only code emitted.

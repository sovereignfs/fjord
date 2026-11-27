<!-- SPDX-License-Identifier: CC0-1.0 -->

# The Fjord Repository Format

**Version:** 2 (draft)
**Status:** Draft. Not yet stable; breaking changes possible until declared stable.
**Date:** 2026-11-27
**Licence:** [CC0 1.0](#licence) (public domain)

---

## 1. Introduction

Fjord is a specification for storing **documents** in a Git repository that
the owner controls, with optional end-to-end encryption using
[age](https://age-encryption.org/v1).

The specification is the product. Fjord client applications are
implementations of it, not owners of it. A conforming repository can be read,
edited and fully recovered using a text editor, `git`, and `age` — with no
Fjord software involved, at any point, ever.

Version 2 makes the repository the unit: one `fjord.json`, and a repository
encrypted as a whole to one key, or not at all. Version 1 divided a
repository into vaults, each configured on its own.
[Appendix A](#appendix-a--version-1-repositories) describes it, so that such a
repository can be read and migrated.

### 1.1 Scope

Fjord stores documents and the attachments that belong to them: Markdown,
PDFs, spreadsheets, scanned pages, pasted images.

Fjord is **not** a photo or video store. Media libraries are explicitly out
of scope and there is no plan to extend the format to cover them. Git is a
poor fit for large binary files, and a format that invited them would fail
its users. Implementations SHOULD warn when a single file exceeds 25 MB, but
MUST NOT refuse it.

A client MAY present the images in a repository as a library and let a person
add them to Docs; they remain ordinary files under the rules of this document.

### 1.2 Transport

Git is the only transport defined by this version. History, ancestry and
three-way merge all come from Git, and the format depends on them.

All state defined here lives in ordinary files. Nothing is stored in Git
objects, refs, notes or hooks. A future version may therefore define
non-Git storage, with reduced guarantees, without breaking this one.

### 1.3 Terminology

The key words MUST, MUST NOT, REQUIRED, SHALL, SHALL NOT, SHOULD, SHOULD NOT,
RECOMMENDED, MAY and OPTIONAL are to be interpreted as described in
[RFC 2119](https://www.rfc-editor.org/rfc/rfc2119).

| Term | Meaning |
| --- | --- |
| **Repository** | A Git repository containing `fjord.json` at its root. |
| **Kind** | What a repository is for: `drive`, `journal` or `ssg`. Changes presentation, and whether it may be encrypted. See §3.1. |
| **Content** | The part of a repository its documents are in: the directory `content` names, else the whole repository. See §3.3. |
| **Encrypted repository** | One whose `encryption` is an object. Every file in it is a payload, but for the few §6.5 names. |
| **Payload** | A file encrypted with age, whose name ends in the suffix (§6.3). |
| **Fjord Doc** | A `.md` file of a repository's content whose frontmatter contains a valid `id`; in an encrypted repository, what a payload decrypts to. See §8. |
| **File** | Any other file of the content. First-class, synced and encrypted, but carrying no Fjord metadata. |
| **Client** | Any software that reads or writes a repository. |
| **Identity** | An age private key, held by a person, never stored in a repository. |
| **Recipient** | The age public key an encrypted repository's payloads are written to. |

---

## 2. Repository structure

```
<root>/
├── fjord.json              REQUIRED
├── .gitattributes          REQUIRED
├── .gitignore              REQUIRED if encrypted, RECOMMENDED otherwise
├── README.md               OPTIONAL, plaintext even in an encrypted repository
├── .fjord/                 RESERVED
└── …                       documents and directories, nested freely
```

In an encrypted repository, every file other than `fjord.json`,
`.gitattributes`, the root `.gitignore` and the root `README.md` MUST be a
payload (§6.5), at any depth.

In a plaintext repository whose `content` names a directory (§3.3), the files
outside it, such as the configuration and layouts of a site's engine (§3.1),
are ordinary files of the repository. They are never Fjord Docs, whatever
their names, and nothing in this specification applies to them beyond the
path rules of §5.

### 2.1 The filesystem is authoritative

`fjord.json` describes a repository. It is **not** an index of documents and
MUST NOT be treated as one. What the repository holds is what is on disk.

Clients MUST tolerate files and directories they did not create. A document
added by another editor, or arriving via `git pull`, is part of the
repository immediately and MUST NOT be quarantined, renamed or deleted. In an
encrypted repository a file in the clear breaks §6.5: a client reports it,
and does not move or delete it on its own.

### 2.2 Reserved paths

The following are reserved and MUST NOT be used to store user documents:

- `/fjord.json`
- `/.gitattributes`, and the root `.gitignore` of an encrypted repository
- `/.fjord/` and everything under it

`/.fjord/` is reserved for client machinery. Its layout is not specified in
this version. Clients MUST NOT assume anything they place there will be
understood, or preserved, by another client. Derived data — search indexes,
caches, decrypted working copies — MUST NOT be committed.

### 2.3 Vaults (version 1)

Withdrawn in version 2: the repository is the unit of encryption. Appendix A
describes the vaults of a version 1 repository.

---

## 3. `fjord.json`

Plaintext, at the repository root, UTF-8, no BOM. The only manifest.

```json
{
  "fjord": 2,
  "id": "01jagc4k7pqw2xn8rvty5zb3md",
  "name": "Notebook",
  "createdAt": "2026-11-27T09:34:00Z",
  "generator": "fjord 0.6.0",
  "kind": "journal",
  "encryption": {
    "tool": "age",
    "recipient": "age1ql3z7hjy54pw3hyww5ayyfg7zqgvc7w3j2elw8zmrj2kg5sfn9aqmcac8p",
    "suffix": ".age",
    "container": "tar",
    "armor": false,
    "fileNaming": "id"
  }
}
```

| Field | Type | Required | Notes |
| --- | --- | --- | --- |
| `fjord` | integer | yes | Format version. `2` for this specification. |
| `id` | ULID | yes | Identifies the repository. Immutable. |
| `name` | string | yes | Display label. |
| `createdAt` | RFC 3339 | yes | MUST be UTC, with `Z`. |
| `generator` | string | no | Tool and version that created the repository. |
| `kind` | string | no | What the repository is for. See §3.1. Absent means `"drive"`. |
| `<kind>` | object | no | Settings for the kind, under a key named after it, such as `ssg`. See §3.1. |
| `encryption` | object or `null` | no | How the repository is encrypted. Absent and `null` mean plaintext. See §3.2. |
| `content` | string | no | The directory the content is in. Absent means the root. See §3.3. |

`fjord.json` MUST NOT contain secrets. A recipient is a public key and is not
one. A repository's `name` is not protected by its encryption.

### 3.1 Kinds

A repository's **kind** says what it is for, and therefore how a client
presents it: as files and folders, as a timeline of entries, as a website's
content. This revision defines three.

| Kind | Encryption | When a client creates one | Settings |
| --- | --- | --- | --- |
| `drive` | Optional | Plaintext, unless the user turns encryption on | None |
| `journal` | Optional | Encrypted, unless the user chooses plaintext | None |
| `ssg` | None: `encryption` MUST be `null` or absent | Plaintext | `ssg`: `{ "engine": "astro" }` or `"jekyll"` |

```json
{
  "fjord": 2,
  "id": "01jagc4k7pqw2xn8rvty5zb3md",
  "name": "Notebook",
  "createdAt": "2026-11-27T09:34:00Z",
  "kind": "ssg",
  "ssg": { "engine": "astro" },
  "content": "src/content"
}
```

A kind changes how a repository is presented, never what its files mean. It
is also what decides how a client presents each Doc in it: a drive's Docs as
documents to write at length, a journal's as entries, a site's as posts and
pages. Nothing in a file's name or content says which (§8.4). For every kind:

- A client that does not know a repository's kind, or the `engine` of an
  `ssg` repository, MUST treat the repository as a `drive`. A kind added by a
  later revision therefore needs no new format version.
- A client MUST be able to present any repository as a `drive`, and MUST NOT
  refuse to read a repository because of its kind.
- A client MUST preserve `kind` and every settings object when it rewrites
  `fjord.json` (§10.1), including those it does not know.
- A kind MAY be changed by editing the field. Nothing else changes, and the
  repository then has to meet the new kind's rules.

A journal is personal by nature. A client that creates one SHOULD encrypt it
unless the user chooses otherwise, and SHOULD say what a plaintext journal
means: anyone who can read the repository can read it. This is a default, not
a rule: a plaintext journal conforms.

An `ssg` repository is a static site whose engine builds it from the content.
`content` MAY name the folder the engine already reads its content from, such
as `src/content` for Astro or `_posts` for Jekyll, so that an existing site
can become a Fjord repository without moving a file. A site is plaintext
because it is published: one built from ciphertext would need its key in the
build.

A repository that breaks its kind's rules is still readable, and a client
SHOULD say which rule it breaks rather than refuse it.

### 3.2 `encryption`

| Field | Type | Required | Notes |
| --- | --- | --- | --- |
| `tool` | string | yes | MUST be `"age"`. |
| `recipient` | string | yes | The one age X25519 recipient (`age1…`) every payload is written to. See §6.2. |
| `suffix` | string | yes | Appended to a payload's name. MUST be `".age"`. |
| `container` | string | yes | `"none"` or `"tar"`. See §6.4. |
| `armor` | boolean | yes | `true` for age ASCII armor, `false` for binary. `false` RECOMMENDED. |
| `fileNaming` | string | yes | `"plain"` or `"id"`. See §7. |

An `encryption` that is neither an object nor `null` does not say whether the
repository is encrypted. A client MUST NOT write to such a repository.

### 3.3 `content`

The content is the part of a repository a client presents and makes documents
in. Without `content` it is the whole repository.

A `content` value MUST be a relative path, `/`-separated, with no leading
`/`, no backslash and no empty, `.` or `..` component; it MUST NOT be `.git`
or `.fjord`, or under either; and it MUST name a directory of the repository.

`content` says what a client shows. It never relaxes encryption: in an
encrypted repository every file §6.5 does not name is a payload, inside the
content or not.

---

## 4. `fjord.vault.json` (version 1)

Withdrawn in version 2, where `fjord.json` is the only manifest. See Appendix
A.

### 4.1 `encryption` (version 1)

Withdrawn in version 2. See §3.2, and Appendix A for version 1.

---

## 5. Paths and names

These rules exist so a repository created on one operating system can be
checked out on another without loss.

Clients MUST, when creating or renaming any file or directory:

1. Encode names as **UTF-8, Unicode NFC**. macOS supplies NFD from some
   APIs; clients MUST normalise to NFC before writing, or Git will present
   the same name twice.
2. Reject the characters `/` `\` `:` `*` `?` `"` `<` `>` `|` and control
   characters `U+0000`–`U+001F`.
3. Reject names ending in `.` or a space.
4. Reject the Windows device names `CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`
   and `LPT1`–`LPT9`, with or without an extension, case-insensitively.
5. Keep each path component at or below 255 bytes.
6. Not create two entries in one directory whose names differ only by case.
   Case-insensitive filesystems collapse them and data is lost.

Clients SHOULD keep a document's whole path under 240 bytes, for Windows
checkouts without long-path support.

Clients MUST NOT follow or create symbolic links that resolve outside the
repository, and MUST reject any path from a manifest containing `..`, a
leading `/`, or a backslash.

---

## 6. Encryption

### 6.1 Algorithm

Encrypted repositories use the age file format,
[`age-encryption.org/v1`](https://age-encryption.org/v1), unmodified. No
Fjord-specific cryptography is defined, and none may be added: the guarantee
that `age -d` suffices for recovery is load-bearing.

### 6.2 The recipient

An encrypted repository has **one** recipient, `encryption.recipient`: an age
X25519 public key, written `age1…`. SSH recipients, plugin recipients and
passphrases MUST NOT be used. The one identity that goes with it, held by the
person the repository belongs to, opens every payload. The recipient is what
`age -r` takes, so the repository can be written to with the `age` command
alone.

A writer MUST encrypt every payload to that recipient and to no other. A
client MUST refuse to write when the recipient is missing or malformed, or is
one it cannot encrypt to, rather than store plaintext. It SHOULD refuse to
write when the recipient is not the public key of the identity its user holds,
since what it wrote could not be read back.

A reader MUST decrypt a payload that carries further recipients beside the
repository's (written by another tool, or left from version 1): age opens it
with any one of them. Such a payload is readable, but somebody else may be
able to read it too: a writer MUST NOT produce one, and a client that checks a
repository SHOULD warn of it. A payload written to no X25519 recipient at all
cannot be opened by the repository's identity and does not conform. Without an
identity it can be seen what kinds of recipient a payload has, and how many,
though not whose they are.

### 6.3 File names

The suffix is **appended**, never substituted: `report.xlsx` becomes
`report.xlsx.age`. The original name and type therefore survive decryption.

### 6.4 Containers

`container` declares what the age payload contains.

**`"none"`** — the payload is exactly the file's bytes. `age -d` yields the
file. REQUIRED when `fileNaming` is `"plain"`.

**`"tar"`** — the payload is a POSIX `ustar` or `pax` archive containing
exactly one regular file entry, whose name is the document's real file name
with no directory component. `age -d | tar -x` yields the file under its
correct name. REQUIRED when `fileNaming` is `"id"`, because the name is not
on disk.

Clients MUST reject an archive containing more than one entry, a non-regular
entry, or an entry name containing `/` or `..`.

### 6.5 Plaintext must never enter an encrypted repository

Clients MUST NOT write an unencrypted document into an encrypted repository,
and MUST NOT commit one, except through a checkout (§6.6). The only files in
the clear are `fjord.json`, `.gitattributes`, the root `.gitignore` and the
root `README.md`, which says what the repository is to someone who opens it on
a git host. A client MUST tell a user that the `README.md` can be read by
anyone who can read the repository, and MUST NOT write into it on its own.

An encrypted repository MUST carry, at its root, a `.gitignore` that ignores
everything and re-permits only payloads and those files:

```gitignore
*
!*/
!*.age
!/fjord.json
!/.gitignore
!/.gitattributes
!/README.md
```

This makes the common accident — decrypting a file to edit it elsewhere and
forgetting to clean up — fail safe.

That guard is a safety net, not a lock. It makes a commit *skip* a stray
plaintext file, so the edit is silently not saved, and it does nothing at all
if the `.gitignore` has been deleted. A client that commits on its own
authority (a sync, a bulk rewrite) MUST therefore check for a file in the
clear, and for a missing guard, before it stages anything, and MUST refuse
rather than proceed.

### 6.6 Checkouts

Editing an encrypted repository one document at a time is slow, and tools such
as editors and note applications expect the files to sit where they belong. A
client MAY therefore offer a **checkout**: at the user's explicit request,
decrypted copies of the repository's documents are written beside their
payloads. Checkouts are optional, and no conformance level (§10) requires one.

A client that offers a checkout:

1. MUST begin one only on an explicit request for it. Reading, searching,
   syncing and committing never create one.
2. MUST refuse unless the repository's guard `.gitignore` (§6.5) is present and
   correct, and MUST refuse if the repository already holds a file in the clear
   other than those §6.5 names, or is already checked out.
3. MUST decrypt every document before writing any, so that a failure leaves
   nothing behind. It MAY leave unwritten a document whose plaintext would
   change what Git ignores (a `.gitignore` or `.gitattributes` below the root);
   it MUST then say so, and leave that payload as it is.
4. MUST record the checkout durably, in client-local state that is outside
   version control, *before* writing the first plaintext file. A client that
   finds a file in the clear in an encrypted repository with no such record has
   found a violation of §6.5 and MUST report it as one.
5. MUST leave the encrypted payloads in place and unmodified while the
   checkout lasts.
6. MUST NOT commit, push, sync or otherwise publish the repository while a
   checkout of it exists, including when it is acting on its own authority, and
   MUST say why and how to end the checkout.
7. MUST end a checkout only by re-encrypting: every changed or new document to
   the recipient (§6.2), and unchanged payloads left byte for byte as they were.
   It MUST NOT delete a payload because its plaintext is gone without the user's
   confirmation, and MUST NOT overwrite a payload that has changed since the
   checkout began — in that case it refuses and changes nothing, since neither
   version may be destroyed (§9.1).
8. MUST confirm that each payload it writes decrypts to the document it was
   made from before removing any plaintext, and then MUST remove the plaintext
   and the record (§11.3). If any step fails, the plaintext and the record
   remain, and the prohibition on publishing continues to apply.
9. SHOULD tell the user that the contents are readable by anything with access
   to the directory for as long as the checkout lasts.

A checkout MAY also begin when a client makes an existing directory of
plaintext files an encrypted repository, at the user's explicit request. There
are then no payloads yet, and rule 2's refusal of files in the clear does not
apply; rules 4 to 9 do, from before `fjord.json` says the repository is
encrypted. The client MUST tell the user, before it begins, that every version
of those files already committed stays readable in Git's history (§11.4).
Ending the checkout encrypts every file (rule 7) and removes the plaintext
from version control as well as from the disk.

Other clients see a checked-out repository as one with files in the clear
(§6.5), and report it as such. That is accurate.

### 6.7 Changing a repository's encryption

A client MAY make a plaintext repository an encrypted one, or an encrypted
repository a plaintext one, at the user's explicit request. The repository is
the same repository afterwards: its `id`, its `name` and every other field of
`fjord.json`, known or not (§10.1), are kept.

To **encrypt** a plaintext repository the client:

1. MUST refuse unless it has a recipient to encrypt to (§6.2), and MUST refuse
   a repository whose kind forbids it (§3.1: a site is never encrypted).
2. MUST tell the user, before it begins, that every version of the files already
   committed stays readable in Git's history (§11.4).
3. MUST write the guard (§6.5) and begin the checkout of §6.6 for adopting a
   directory *before* `fjord.json` says the repository is encrypted: the
   plaintext then in the repository is what that checkout is for. It then sets
   `encryption` as §3.2 describes, with `fileNaming` `"plain"`.
4. MUST end that checkout as §6.6 requires (rules 7 to 9), which is what
   encrypts the files and removes the plaintext.

To **decrypt** an encrypted repository the client:

1. MUST begin an ordinary checkout (§6.6), which decrypts every document before
   it writes any, and MUST tell the user, before it begins, that the files will
   be readable by anyone who can read the repository, that they stay so in the
   history once committed, and that the encrypted copies stay there too.
2. MUST NOT remove a file in the clear. It then sets `encryption` to `null`,
   removes the payloads and, if it is the one §6.5 describes, the guard, and
   only then removes the checkout's record. An interruption leaves every
   document readable and the record in place.

Neither is a checkout that the user can work in: both are over when the command
ends, and a repository that is still checked out is not one that either
accepts.

---

## 7. File naming

`encryption.fileNaming` controls how a payload is named on disk. A plaintext
repository has no such setting: its files have their own names.

### 7.1 `"plain"`

The file name is the document's name: `Projects/Fjord/sync-design.md.age`.
Browsable; other editors can navigate the repository. File and directory names
are visible to anyone who can read the repository.

### 7.2 `"id"`

The file name is the document's `id` plus the suffix:
`Projects/Fjord/01jag7q2m5x3v8kdqz9r4t6yhb.age`. Directory names remain
plaintext; only leaf names are concealed.

When `fileNaming` is `"id"`:

- `container` MUST be `"tar"`.
- The on-disk name MUST equal the document's `id`, so it never changes when
  the document is renamed. Git therefore records a rename as a modification
  in place rather than a delete and an add.

---

## 8. Fjord Docs

A **Fjord Doc** is a `.md` file of a repository's content (§3.3) whose
frontmatter contains a valid `id`; in an encrypted repository, it is what such a
payload decrypts to. Every other file is a **file**: stored, synced and
encrypted identically, but carrying no Fjord metadata and expected to carry
none.

### 8.1 Frontmatter

```markdown
---
id: 01jag7q2m5x3v8kdqz9r4t6yhb
title: Sync design
created: 2026-10-16T09:12:04Z
tags: [fjord, architecture]
fjord:
  schema: 1
  starred: true
---

# Sync design
```

The block MUST begin at byte 0 — no byte-order mark, no leading blank line.
It opens with a line containing exactly `---` and closes with a line
containing exactly `---`. Between them is a YAML mapping.

Clients MUST parse it with a safe YAML loader: no custom tags, no arbitrary
object construction. Frontmatter is untrusted input.

| Key | Type | Required | Notes |
| --- | --- | --- | --- |
| `id` | ULID | yes | The document's identity. Immutable. Unique within the repository. |
| `title` | string | no | Display name. |
| `created` | RFC 3339 | no | UTC. Set once. |
| `date` | RFC 3339 date-time or full-date | no | The moment the Doc is about. Keeps the writer's local offset. See below. |
| `tags` | array of string | no | Compared as below. |
| `aliases` | array of string | no | Obsidian-compatible. |
| `fjord` | mapping | no | Reserved for client state. Clients MUST NOT place their own keys outside it. |

**`date`** is the moment a Doc is about: the day and time of a journal entry,
the publication date of a post. It is not `created`, which records when the
file was made and is set once; `date` may be set and changed by the writer.
It is an RFC 3339 date-time with any offset (`2026-11-02T08:14:00+05:30`),
or an RFC 3339 full-date alone (`2026-11-02`).

Unlike every other timestamp in this specification, `date` keeps the
writer's **local offset** rather than UTC. A Doc is read by the writer's day:
an entry written at 01:00 in Colombo falls on the previous day in UTC, and
would be shown on the wrong day. A client writing `date` SHOULD write the
local offset of the moment it records.

Other tools write dates in other forms (Jekyll writes
`2026-11-02 08:14:00 +0530`), and §2.1 requires them to be tolerated. A
`date` that is neither form is therefore not an error: a client SHOULD warn,
and SHOULD fall back to the path, then to `created`, wherever it needs the
Doc's date.

**Tags** are compared case-insensitively. Clients SHOULD treat two tags as
the same when they are equal after NFC normalisation and Unicode's default
lowercase mapping, and SHOULD treat `/` as nesting: `project/fjord` is a tag
under `project`. Comparison never rewrites a file; a tag is kept as it was
written. Only the frontmatter's `tags` are tags; a `#word` in the text is not.

### 8.2 Rules

**Unknown keys MUST be preserved**, with their values, when a client writes
the file back. Key order SHOULD be preserved. Comments SHOULD be preserved
where the YAML implementation allows; losing a comment is tolerable, losing a
key is not. This single rule is what makes "edit it in any tool" survive more
than one round trip.

**Absent frontmatter is valid.** A `.md` file with no frontmatter is a file,
not a malformed Doc. A client MAY assign an `id` and promote it to a
Doc when the user edits it, and MUST NOT rewrite files merely because it
scanned them.

**`id` is immutable.** It MUST NOT change on rename, move, or edit. Where two
documents share an `id` — typically a copy-paste — clients SHOULD retain it
on the one with the earlier `created` and assign a fresh `id` to the other.

**There is no `modified` field.** External editors would not maintain it, and
Git already records the answer.

**`title` is advisory.** Where it is absent, clients SHOULD fall back to the
first level-one heading, then to the file name.

### 8.3 Identifiers

An `id` MUST be a [ULID](https://github.com/ulid/spec) written in
**lowercase**: 26 characters of Crockford base32 — `0`–`9` and `a`–`z`
without `i`, `l`, `o` and `u` — whose first character is `0`–`7`. ULIDs sort
lexicographically by creation time, contain no characters that require
escaping in a path, and are valid file names — which §7.2 depends on.

The ULID specification names uppercase as its canonical form but defines
decoding as case-insensitive, so this is a profile of ULID rather than a
different identifier: the same 128 bits and the same sort order, with one
spelling.

Exactly one identifier form is permitted, so that every client can compare,
sort and validate identifiers without negotiation. An identifier in
uppercase or mixed case is therefore not valid, and a client MUST reject one
rather than fold it to lowercase.

Drafts of this specification before 2026-10-17 required uppercase, and
repositories created by Fjord 0.1.0 carry identifiers in that form. Those
repositories do not conform to this revision.

### 8.4 One kind of Doc

Every Fjord Doc is the same kind of file. A client MUST NOT infer anything
about a Doc from its name beyond §8: how it is edited or presented is decided
by the repository's kind (§3.1) and by the client, never by an extension.

Drafts of this specification from 2026-10-23 to 2026-11-02 called a Doc whose
name ends in `.fj.md` a *document* and any other a *note*. That distinction
is withdrawn. A `.fj.md` file is a `.md` file like any other: a Fjord Doc if
its frontmatter has a valid `id`, a file otherwise, and nothing in a
repository has to change.

---

## 9. Git requirements

A conforming repository MUST contain a `.gitattributes` that prevents Git
from diffing or merging ciphertext:

```gitattributes
*         text=auto eol=lf
*.age     binary -diff -merge
```

Without `-merge`, Git will attempt a three-way textual merge of two
ciphertexts and write a conflicted, unusable file.

### 9.1 Conflicts

Git cannot merge encrypted payloads, and clients MUST NOT ask it to.

A client resolving a conflict in an encrypted repository MUST decrypt both
sides and their merge base, merge the plaintext, and re-encrypt the result.
Clients SHOULD use the same path for plaintext repositories, so one
implementation serves both.

Where a merge cannot be completed automatically, a client MUST NOT discard
either side. It MUST preserve both — for example by keeping one in place and
writing the other alongside it as a new Doc with a fresh `id` — and surface
the conflict to the user.

### 9.2 Commits

Commit granularity is not specified. Clients SHOULD commit per editing
session rather than per keystroke: age output is non-deterministic, so each
write of an encrypted document stores a complete new object that Git cannot
delta-compress.

---

## 10. Conformance

Clients declare one or more levels. A client MUST NOT perform an operation
above its declared level.

| Level | Name | Requirements |
| --- | --- | --- |
| **L0** | Plaintext reader | Parse `fjord.json`; find the content; parse frontmatter; identify Docs and files. MUST NOT write. |
| **L1** | Plaintext writer | L0, plus: assign ULIDs to new Docs; preserve unknown frontmatter keys (§8.2) and unknown fields of `fjord.json`; obey path rules (§5). |
| **L2** | Encrypted reader | L0, plus: decrypt age payloads, including those with further recipients (§6.2); handle both container modes (§6.4); resolve `fileNaming: "id"` names. |
| **L3** | Encrypted writer | L1 + L2, plus: encrypt to the repository's recipient and no other (§6.2); never write plaintext into an encrypted repository (§6.5) outside a checkout (§6.6); refuse to write where it cannot encrypt; merge conflicts by decrypting (§9.1). |

### 10.1 Version handling

A client encountering a `fjord` value greater than the version it implements
MUST NOT write to that repository. It MAY read, and SHOULD tell the user the
repository was made by a newer version.

A version 1 repository is read as Appendix A describes, and a client that
reads one SHOULD offer to migrate it (A.8). A client that implements only
version 2 MUST NOT write to a version 1 repository other than to migrate it; a
client that implements both writes it as version 1. No client changes a
repository's version except by a migration the user asked for.

Clients MUST preserve unknown fields in `fjord.json` when rewriting it, for
the same reason as §8.2.

---

## 11. Security considerations

### 11.1 What an encrypted repository conceals

Document contents, and any metadata inside them — titles, tags, Fjord state.

### 11.2 What remains visible

To anyone who can read the repository, including the Git host:

- **Directory names**, in every mode. A path like `Legal/Divorce/` discloses
  the substance without a single file name. This is the most commonly
  underestimated leak in the format.
- **File names**, when `fileNaming` is `"plain"`.
- The **number of documents** and the **size of each**.
- **Commit timestamps**, and which file changed in which commit — so the
  editing history of one specific document is observable.
- The **recipient public key**. Two repositories with the same recipient are
  shown to belong to the same person.
- The **root `README.md`**, and `fjord.json`'s `name`, `kind` and `content`.
- The **commit author** name and email.
- The **`generator`** field of `fjord.json`, if one was recorded, which names
  the tool and its exact version.

Implementations MUST NOT describe an encrypted repository in terms that imply
metadata protection it does not provide.

A client that chooses paths for the user in an encrypted repository SHOULD NOT
put in them what the encryption is meant to hide. A journal's entries, for
instance, filed in a directory for each day (`2026-11-02/`) show which days
have entries, since directory names are never encrypted; with `fileNaming`
`"id"` (§7.2) the entries inside are named by their ids, so only the day is
shown and not the time or what an entry says. A client MAY file them so when
its owner chooses to accept that (Fjord does, as `YYYY-MM-DD/<id>.age`), and
one that does not puts them at the content's root.

### 11.3 Identities

An identity MUST NOT be stored in the repository it decrypts. Clients SHOULD
hold it in platform key storage — Keychain, Android Keystore, Windows
Hello, or a system keyring — and MUST make it exportable, because an identity
the user cannot extract is lock-in by another name. A person MAY use one
identity for several repositories; it then opens all of them, with all their
history.

Clients SHOULD zeroise key material and decrypted plaintext in memory when
no longer needed, and MUST remove temporary decrypted files when an external
editing session ends.

### 11.4 Revocation is not possible

Replacing a repository's recipient, with every payload encrypted again,
affects only what is written from then on. Every version already committed
remains decryptable by the old identity, permanently, because Git retains
history.

Retiring a compromised key requires re-encrypting every file **and**
rewriting history — in practice, a new repository. Clients MUST state this
plainly when a user replaces a key, rather than implying revocation.

### 11.5 Untrusted input

Frontmatter, manifests, file names and tar entry names all arrive from
outside and MUST be validated before use: paths checked against §5, tar
archives against §6.4, YAML parsed without arbitrary object construction.

### 11.6 What a service keeps of its own

A service that hosts or edits repositories may protect what it stores of them,
such as drafts, by any means of its own. That is outside this format, and MUST
NOT be applied to anything committed: the only encryption in a repository is
age, as above, so that `age -d` recovers every file in it. A service that has
to read a plaintext repository to show or edit it reads it, and MUST NOT
describe a plaintext repository as protected from it.

---

## 12. Not specified in version 2

Reserved, with no defined layout or behaviour yet:

- Trash and restore, under `/.fjord/`.
- Sharing a repository or document with another person. An encrypted
  repository has one recipient, and a client MUST NOT write a second.
- Publishing a plaintext repository to the web.
- Non-Git storage.
- Metadata for files that are not Markdown.

A later version may define these. Version 2 clients MUST ignore, and
preserve, anything they encounter under `/.fjord/`.

---

## Appendix A — Version 1 repositories

Version 1 divided a repository into **vaults**, each configured and encrypted
on its own. This appendix is what a client needs to read such a repository and
to migrate it. Where it says nothing, the body of this specification applies,
reading "vault" for "repository". The section numbers of version 1 are given
in brackets, since tools and their diagnostics cite them.

### A.1 The repository (§3, §3.1)

`fjord.json` declares `"fjord": 1` with `id`, `name`, `createdAt`,
`generator`, `kind` and settings as in §3, and a REQUIRED `vaults` array of
`{ "path", "id" }`: each vault's directory from the root (relative,
`/`-separated, no `..`, no leading `/`) and that vault's own `id`. It has no
`encryption` and no `content`. A `drive` may have any number of vaults; a
`journal` has exactly one; an `ssg` repository has exactly one, which is
plaintext. Files outside every vault are ordinary files of the repository,
never Docs.

### A.2 Vaults (§2.1, §2.3)

A directory is a vault **if and only if** it contains `fjord.vault.json`, at
any depth below the root but never the root itself, never inside another
vault, and never under `.git/` or `/.fjord/`. The filesystem is
authoritative: the `vaults` list is a convenience, and a client that finds the
two disagreeing SHOULD repair the list. A vault's directory name is its
address and its `name` field its label; the two need not match.

### A.3 `fjord.vault.json` (§4, §4.1)

Plaintext, one per vault, always readable. MUST NOT contain secrets.

| Field | Type | Required | Notes |
| --- | --- | --- | --- |
| `fjord` | integer | yes | Format version: `1`. |
| `id` | ULID | yes | Immutable. MUST match the entry in `fjord.json`. |
| `name` | string | yes | Display label. |
| `createdAt` | RFC 3339 | yes | UTC. |
| `encryption` | object or `null` | yes | `null` for a plaintext vault. |
| `fileNaming` | string | yes | `"plain"` or `"id"` (§7); `"id"` only with encryption. |

`encryption` has `tool` (`"age"`), `recipients` (the recipients file's path
from the vault), `suffix` (`".age"`), `container` (§6.4) and `armor`, all
required.

### A.4 Recipients (§6.2)

The recipients file holds one age recipient per line; blank lines and lines
whose first non-whitespace character is `#` are ignored. X25519 (`age1…`) and
SSH recipients are allowed, passphrases are not. Every file MUST be encrypted
to **all** the recipients listed when it is written. A vault with none is valid
but unwritable: a client MUST NOT store plaintext instead.

### A.5 The guard (§6.5)

Every encrypted vault MUST carry this `.gitignore`:

```gitignore
*
!*/
!*.age
!fjord.vault.json
!recipients.txt
!.gitignore
```

The rules of §6.5 apply to each encrypted vault.

### A.6 Checkouts and changing encryption (§6.6, §6.7)

A checkout is of one vault, begun on an explicit request naming it, and its
record names it. A client MUST NOT publish anything while any checkout in the
repository exists. A checkout MAY begin when a client makes an existing
directory an encrypted vault. A client MAY make one vault encrypted or
plaintext as §6.7 does for a repository, writing or removing its recipients
file as well.

### A.7 What is visible (§11.2)

As in §11.2, and additionally the recipient public keys of each vault, and so
how many devices or people can read it.

### A.8 Migrating to version 2

A migration:

- MUST be at the user's explicit request, MUST be one commit, and MUST refuse
  while a checkout exists or while a file in an encrypted vault is in the clear.
- MUST keep every Doc's `id`, so that references to it survive.
- MUST NOT lose unknown fields of either manifest (§10.1). A field of a vault
  manifest with no place of its own goes into `fjord.json`, unless a field of
  that name is there already or has a meaning in version 2, in which case the
  client says so.
- MUST NOT remove anything whose content is not first written elsewhere, except
  a vault's own files once the result no longer needs them: its manifest, its
  recipients file, and a guard to which no rule has been added.
- MUST confirm that each payload it re-encrypts decrypts to the same bytes
  before the old one goes (§6.6 rule 8).
- MUST say which keys, besides the chosen one, the vaults were written to: they
  open nothing written from then on, and still open every version in the
  history (§11.4).

A vault that **holds no files** besides its own (its manifest, its
`.gitignore` and its recipients file) counts for nothing: those of its files
that are version 1's go, and its other fields move as above. When no vault
holds files, an encrypted one among them is the repository's, so that what was
meant to be private stays so.

A repository with **one vault** that holds files is migrated in place: the
vault's `encryption` becomes the repository's, with the recipients file
replaced by one `recipient` and `fileNaming` moved into it; `content` names the
vault's directory; the guard moves to the root as §6.5 writes it; and the vault
manifest and recipients file go. Git keeps no empty folder, so where the vault
holds nothing, an encrypted repository names no `content` and a plaintext one
keeps an empty `.gitkeep` there. Payloads written to several recipients, or to
a recipient other than the one chosen, are encrypted again to it. A guard to
which a person added rules is not removed: the migration is refused until what
they say is kept elsewhere. A site whose vault is encrypted is not migrated
(§3.1).

A repository with **several vaults** that hold files, or whose encrypted vault
has files outside it that version 2 would not allow in the clear, is not
migrated in place. A client says which vaults would become which repositories,
and makes them only on explicit confirmation, each with its vault's files at
their paths from the vault, leaving the original and its history as they are.

---

## Licence

This specification is dedicated to the public domain under the Creative Commons
CC0 1.0 Universal Public Domain Dedication.

To the extent possible under law, the authors have waived all copyright and
related or neighbouring rights to this specification. You can copy, modify,
distribute and implement it, even for commercial purposes, without asking
permission.

The full legal text of the dedication is at
<https://creativecommons.org/publicdomain/zero/1.0/legalcode>.

The rest of this repository, including the reference implementation, is
licensed under the Mozilla Public License 2.0; see the `LICENSE` file at the
repository root. The licence of this document is the one stated here, and it
travels with the document if it is copied or moved.

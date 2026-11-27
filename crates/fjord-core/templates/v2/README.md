# Fjord

A [Fjord](https://github.com/sovereignfs/fjord) repository: your documents as
plain files in a Git repository you control, in an
[open format](https://github.com/sovereignfs/fjord/blob/main/docs/specs/Fjord.spec.md).
Nothing here belongs to the Fjord app. You can read, edit, search and recover
all of it with a text editor, `git` and, where it is encrypted,
[`age`](https://age-encryption.org), with Fjord, without it, or long after it
stops existing.

It holds documents and the files that belong to them: Markdown, PDFs,
spreadsheets, scans, pasted images. It is not a photo or video library: Git
handles large binary files badly, and encryption makes that worse.

## Layout

```
.
├── README.md          this file
├── fjord.json         what this repository is, and how it is encrypted
├── .gitattributes     keeps Git from merging ciphertext
├── .gitignore
└── …                  your files and folders, nested as you like
```

**The filesystem is the source of truth.** A file you add, move or rename with
any tool is simply part of the repository.

{{encryption}}
## Documents

A document is a Markdown file whose frontmatter has an `id`:

```markdown
---
id: 01jagc4k7pt8y3wqnmzv5xrb7h
title: Sync design
tags: [fjord]
---

# Sync design
```

Only `id` matters to Fjord: it keeps a document's identity when you rename or
move it. Keys Fjord does not know are left as they are.

# Journal

A [Fjord](https://github.com/sovereignfs/fjord) repository of the **journal**
kind (`"kind": "journal"` in `fjord.json`): a timeline of dated entries, kept as
plain files in a Git repository you control, in an
[open format](https://github.com/sovereignfs/fjord/blob/main/docs/specs/Fjord.spec.md).
Nothing here belongs to the Fjord app.

## Layout

```
.
├── README.md          this file
├── fjord.json         "kind": "journal", and how it is encrypted
├── .gitattributes
├── .gitignore
└── 2026-11-27/        a folder for each day
```

Each entry is a Markdown file with a frontmatter block. Its `date` says when the
entry is about, with the writer's local offset, so an entry written after
midnight belongs to the day it was written on:

```markdown
---
id: 01jagc4k7pt8y3wqnmzv5xrb9c
title: Morning run
date: 2026-11-02T08:14:00+05:30
tags: [health, running]
---

Five kilometres before the rain.
```

Fjord files a new entry at `YYYY-MM-DD/hh-mm.md`: a folder for each day, and a
file named by the time it was made. That is a convention, not a rule: move an
entry anywhere and its `date` still places it. Tags are compared without regard
to case, and `/` nests them: `project/fjord` is under `project`.

{{encryption}}

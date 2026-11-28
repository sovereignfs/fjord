# Site

A [Fjord](https://github.com/sovereignfs/fjord) repository of the **ssg** kind
(`"kind": "ssg"` in `fjord.json`): a static site built with {{engine}}, whose
posts are plain Markdown in `content/`. The site builds with its own tools, with
Fjord or without it.

## Layout

`content/` is the site's content (`"content": "content"` in `fjord.json`), and
the engine reads its posts from it. Everything else (configuration, layouts,
packages) is the engine's. A site is published, so it is never encrypted.

Each post is Markdown with a frontmatter block. Fjord's `id` gives it an
identity that survives a rename; the engine ignores it. `date` is the post's
date, and `tags` its tags.

Building and publishing the site is the job of your Git host or your own
machine. Fjord edits the content and never deploys.

{{build}}

The repository format is specified at
<https://github.com/sovereignfs/fjord/blob/main/docs/specs/Fjord.spec.md>.

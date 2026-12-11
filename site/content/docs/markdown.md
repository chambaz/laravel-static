---
title: Markdown
description: The Markdown that Laravel Static supports, code highlighting, and what it does for safety.
---

Laravel Static uses [pulldown-cmark](https://github.com/pulldown-cmark/pulldown-cmark), which follows CommonMark. It also supports tables, strikethrough, task lists, footnotes and GitHub alerts.

## Alerts

```markdown
> [!NOTE]
> Text of the note.
```

The types are `NOTE`, `TIP`, `IMPORTANT`, `WARNING` and `CAUTION`. An alert becomes `<blockquote class="markdown-alert-note">`, which your CSS can style. To give it a title, start it with a bold line.

## Code blocks

Turn on highlighting with the themes of VS Code, from [Giallo](https://github.com/getzola/giallo):

```rust
use laravel_static::Highlighting;

config
    .section_mut::<StaticSiteConfig>()
    .syntax_highlighting(Highlighting::light_dark("github-light", "github-dark"));
```

The colors are inline styles, so no style sheet is needed. `light_dark` uses the CSS function `light-dark()`, which follows the `color-scheme` of the page. Set `color-scheme` on the root element for a theme switch. `Highlighting::theme("github-dark")` uses one theme.

A fence can have a title, such as `` ```rust title="src/lib.rs" ``. The code block is then a `<figure class="code-block">` with the title in a `<figcaption>`. A code block has `tabindex="0"`, so a keyboard can scroll it.

## Headings

Each heading gets an `id`, as GitHub makes it: `## Getting started` gets `id="getting-started"`. A second heading with the same text gets `-1`. To set the `id`, write `## Getting started {#start}`. Other heading attributes are dropped.

The headings of an entry are in `page.toc`, for a table of contents. An entry also has `page.word_count` and `page.reading_time` in minutes.

## Typography

`smart_punctuation(true)` writes typographic quotes, dashes and ellipses: `'` becomes `’`, `"a"` becomes `“a”`, `--` becomes `–` and `...` becomes `…`.

## Safety

Raw HTML in Markdown is escaped, so `<script>` shows as text. For files that you trust, keep raw HTML:

```rust
MarkdownCollection::new("blog").raw_html(true)
```

Links and images with `javascript:` or `vbscript:` point to `#`. So do `data:` links. A `data:image/` URL is allowed in an image.

## The markdown filter

Any view can convert text to HTML with the `markdown` filter, with the same rules:

```html
{{ project.description | markdown }}
{{ "Made with **care**" | markdown(inline=true) }}
```

With `inline=true`, a single paragraph has no `<p>` around it.

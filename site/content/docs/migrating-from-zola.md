---
title: Migrating from Zola
label: From Zola
description: Move a Zola site to Laravel Static, and keep its URLs.
---

A Zola site maps well onto Laravel Static. Your Markdown and its TOML front matter stay as they are. The templates move from Tera to MiniJinja, which is close. The site settings move from `config.toml` to Rust.

## What maps to what

| Zola | Laravel Static |
|---|---|
| `config.toml` | `with_config` in `src/app.rs`, and `.env` for `APP_URL`. |
| A section, such as `content/blog/` | A [collection](/docs/collections/) with `.index()`. |
| `sort_by`, `paginate_by` | Entries are newest first. `.paginate()`. |
| `generate_feeds` | `.feed(Feed::atom("/blog/atom.xml"))`, and `.feed(Feed::atom("/atom.xml"))` for the site feed. |
| `static/` | `public/` |
| `templates/` | `resources/views/` |
| `templates/404.html` | A `/404.html` route. |
| Page bundles | Page bundles. |
| `draft = true` | `draft = true` |
| `aliases` | Redirect routes, such as `route.permanent_redirect("/old", "/new/")`. |
| `load_data()` | Read the file in a handler, and pass it to the view. |
| `get_url(path=...)` | Write the path, such as `/about/`. The build adds the prefix. |
| `@/blog/post.md` links | Site paths, such as `/blog/post/`. The build checks them. |
| `smart_punctuation` | `smart_punctuation(true)` |
| `highlight_theme` | `syntax_highlighting(Highlighting::light_dark(..))` |

## Templates

MiniJinja is close to Tera. The main differences:

- `{% extends "base.html" %}` becomes `{% extends "base" %}`, and `{% include "partials/nav.html" %}` becomes `{% include "partials.nav" %}`.
- `{{ date | date(format="%Y") }}` becomes `{{ date | date("%Y") }}`.
- `{% for i in range(end=3) %}` becomes `{% for i in range(3) %}`.
- `{{ page.content | safe }}` becomes `{{ content }}`.
- A variable that a view did not receive is an error. Test it with `is defined`.

## Keep your URLs

1. Build the Zola site, and keep the output.
2. Build the new site.
3. Compare every URL: the status, the redirect target and the content type.

Serve both outputs behind your production web server, so its redirect rules apply, and request each URL without following redirects. Feed URLs matter most: a feed reader that loses a feed loses its subscribers.

## Differences to plan for

- An entry with a future date is published only by a build on or after that date. Zola publishes it at once.
- Taxonomies, shortcodes and search are not built in. A handler, a view macro or a build task can do each.

---
title: Configuration
description: Every setting of Laravel Static, with its default.
---

Change the settings in `with_config`, after you register `StaticSiteServiceProvider`. All paths are relative to the base folder of the application.

```rust
config
    .section_mut::<StaticSiteConfig>()
    .export_routes(true)
    .output_dir("_site");
```

## StaticSiteConfig

| Method | Default | What it does |
|---|---|---|
| `export_routes(bool)` | `false` | Publishes every `GET` route and redirect route without parameters. |
| `route(path)` | | Publishes one path, such as `/about`. |
| `routes_from(pattern, values)` | | Publishes one path for each value, such as `/projects/{slug}`. |
| `route_provider(provider)` | | Publishes the paths that a provider returns. |
| `crawl(bool)` | `false` | Publishes each page that a published page links to. |
| `collection(collection)` | | Adds a Markdown collection. |
| `output_dir(path)` | `_site` | The output folder. A build with drafts uses the same name with `-drafts`. |
| `asset_dir(path)` | `public` | Adds a folder whose files are copied to the output. |
| `syntax_highlighting(highlighting)` | None | Highlights fenced code blocks. |
| `smart_punctuation(bool)` | `false` | Writes typographic quotes, dashes and ellipses. |
| `fail_on_broken_links(bool)` | `false` | Makes `site:build` fail on a broken link. |
| `serve_drafts(bool)` | `SITE_DRAFTS` | Shows drafts in the server. |
| `build_task(task)` | | Adds a build task. |

The fields `sitemap` (default `true`), `timeout` (default 30 seconds) and `max_body` (default 16 MiB) are public, so you can set them directly.

## MarkdownCollection

| Method | Default | What it does |
|---|---|---|
| `new(name)` | | A collection with a name, such as `blog`. |
| `directory(path)` | `content/<name>` | The folder of the Markdown files. |
| `permalink(pattern)` | `/<name>/{slug}/` | The URL of an entry, with `{slug}` or `{path}`. |
| `template(view)` | `static::post` | The view of an entry. |
| `index(path, view)` | None | A listing page. |
| `paginate(per_page)` | None | Splits the listing into pages. |
| `feed(feed)` | None | Adds an RSS or Atom feed. |
| `front_matter::<T>()` | A map | The type of the extra front matter fields. |
| `raw_html(bool)` | `false` | Keeps raw HTML in Markdown. |

## Feed and Highlighting

| Method | What it does |
|---|---|
| `Feed::rss(path)`, `Feed::atom(path)` | A feed at a path that ends in `.xml`. A plain path is an RSS feed. |
| `Feed::title(text)` | The title. The default is `APP_NAME`. |
| `Feed::description(text)` | The description. The default is the title. |
| `Feed::author(name)` | The author of an Atom feed. The default is `APP_NAME`. |
| `Highlighting::theme(name)` | One theme for all code. |
| `Highlighting::light_dark(light, dark)` | One theme for each color scheme. |

## Environment

| Variable | What it does |
|---|---|
| `APP_URL` | The public URL of the site. See [Links and URLs](/docs/links/#the-site-url). |
| `APP_DEBUG` | In the server, turns on content reload and live reload. |
| `SITE_DRAFTS` | In the server, shows drafts. |

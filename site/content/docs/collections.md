---
title: Markdown collections
label: Collections
description: Publish a folder of Markdown files as pages, with listings, feeds and typed front matter.
---

A collection is a folder of Markdown files that Russet publishes as pages. It registers a route for each page, so the pages work with `laravel serve` and in a build.

```rust
use russet::{Feed, MarkdownCollection};

config.section_mut::<RussetConfig>().collection(
    MarkdownCollection::new("blog")
        .directory("content/blog")       // the default is content/<name>
        .permalink("/blog/{slug}/")      // the default is /<name>/{slug}/
        .template("blog.post")           // the default is russet::post
        .index("/blog/", "blog.index")   // a listing page with the view blog.index
        .paginate(10)                    // 10 entries on each listing page
        .feed(Feed::atom("/blog/atom.xml").title("My blog")),
);
```

## Files

Each file starts with TOML (`+++`) or YAML (`---`) front matter:

```markdown title="content/blog/hello-world.md"
+++
title = "Hello, world"
description = "The first post."
date = 2026-12-10
tags = ["rust"]
+++

The body is **Markdown**.
```

Files named `_index.md` are ignored. Two files with the same slug fail the build.

## URLs

With `{slug}` in the permalink, the slug is the file name: `hello-world.md` is `/blog/hello-world/`. Folders organize the files, but do not change the URL. Set `slug` in the front matter to change it.

With `{path}`, the URL follows the folders, which suits documentation:

```rust
MarkdownCollection::new("docs").permalink("/docs/{path}/")
// content/docs/guides/install.md  ->  /docs/guides/install/
```

`{path}` must be the last segment of the permalink. An `index.md` at the root of the collection is the page at `/docs/`.

## Page bundles

A file named `index.md` is a page bundle. Its slug is the name of its folder, and the other files in the folder are published next to the page:

```text
content/blog/my-trip/
├── index.md       ->  /blog/my-trip/
└── map.png        ->  /blog/my-trip/map.png
```

In `index.md`, refer to the file by its name: `![The route](map.png)`. A file name can have spaces and other characters, such as `My Photo@2x.png`, and it needs no extension, such as `Makefile`. The root `index.md` of a `{path}` collection is a page bundle too.

## Front matter

Russet reads these fields:

| Field | Type | Use |
|---|---|---|
| `title` | string | Required. |
| `description` | string | Listings, feeds and the meta description. |
| `date` | date, such as `2026-12-10` | Sort order, feeds and the sitemap. A date-time is also accepted. |
| `updated` | date | The sitemap and Atom feeds. |
| `slug` | string | The URL segment, or the path for `{path}`. |
| `draft` | boolean | Leaves the entry out of a build. |
| `tags` | list of strings | `ContentRepository::tagged`. |
| `template` | string | The view for this entry. |

All other fields are the data of the entry. By default, the data is a map. To check it at build time, give the collection a type:

```rust
#[derive(serde::Deserialize, serde::Serialize)]
struct Post {
    author: String,
    #[serde(default)]
    featured: bool,
}

MarkdownCollection::new("blog").front_matter::<Post>()
```

A file that does not match `Post` fails the build, with the file name and the field. In a handler, read the value with `entry.data::<Post>()`. In a view, use `page.data.author`.

## Drafts

An entry with `draft = true`, or with a date in the future, is not published. It is left out of listings, feeds and the sitemap. `russet:build --drafts` includes drafts, and writes to `_site-drafts/`. While you work, `RUSSET_DRAFTS=true` shows them in the server. See [Development](/docs/development/#drafts).

## Listings

`.index(path, view)` adds a listing page. Its view receives the entries, newest first. Entries without a date come last.

With `.paginate(10)`, each listing page has 10 entries. Page 1 is the listing, such as `/blog/`. Page 2 is `/blog/page/2/`, and `/blog/page/1/` redirects to `/blog/`. See [Templates](/docs/templates/#listing-pages) for the variables.

## Taxonomies

A taxonomy groups the entries by the values of a front matter field, such as `tags`. It publishes a list of the terms, and one page for each term:

```rust
MarkdownCollection::new("blog")
    .index("/blog/", "blog.index")
    .paginate(10)
    .taxonomy("tags")
```

| Page | Path | View |
|---|---|---|
| The list of terms | `/tags/` | `russet::taxonomy` |
| The entries with a term, newest first | `/tags/rust/` | `russet::term` |

The field must be a list of strings, such as `tags = ["Rust", "Laravel Rust"]`. A file with another value fails the build. Any field can be a taxonomy, so a collection can also have `categories`. Set the path and the views with `Taxonomy`:

```rust
use russet::Taxonomy;

MarkdownCollection::new("blog")
    .taxonomy("tags")
    .taxonomy(Taxonomy::new("categories").path("/topics/").views("blog.topics", "blog.topic"))
```

The URL of a term is its name in lowercase, with `-` for spaces: `Laravel Rust` is `/tags/laravel-rust/`. Two spellings with the same URL, such as `Rust` and `rust`, fail the build; use one spelling.

Term pages have pages of the size that `.paginate()` sets: page 2 of `rust` is `/tags/rust/page/2/`. Drafts add no terms. See [Templates](/docs/templates/#taxonomy-pages) for the variables.

## Feeds

`.feed("/rss.xml")` adds an RSS 2.0 feed. `.feed(Feed::atom("/atom.xml"))` adds an Atom feed. Call `.feed()` again for more feeds of the same entries, such as a feed for the site and one for the section.

A feed has the 20 newest entries with a date, and their full content. Links in the content are absolute. Set the title with `.title()` and the description with `.description()`; the default title is `APP_NAME`. The `id` of an Atom feed is its URL, and its author is `APP_NAME`, or the value of `.author()`.

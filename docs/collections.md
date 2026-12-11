# Collections and templates

A Markdown collection is a directory of Markdown files that is published as a set of pages. Laravel Static registers a route for each page, so the pages work with `laravel serve` and in the static build.

```rust
MarkdownCollection::new("blog")
    .directory("content/blog")        // the default is content/<name>
    .permalink("/blog/{slug}/")       // the default is /<name>/{slug}/
    .template("post")                 // the default is static::post
    .index("/blog/", "blog")          // a listing page with the view "blog"
    .paginate(10)                     // 10 entries on each listing page
    .feed(Feed::atom("/blog/atom.xml").title("My blog"))
```

## Files

Each file starts with TOML (`+++`) or YAML (`---`) front matter. With `{slug}` in the permalink, the slug is the file name, such as `hello-world` for `hello-world.md`, and nested directories organize files but do not change URLs. With `{path}`, the URL follows the directories, which suits documentation:

```rust
MarkdownCollection::new("docs").permalink("/docs/{path}/")
// content/docs/cli/install.md  ->  /docs/cli/install/
```

`{path}` must be the last segment of the permalink. An `index.md` at the root of the collection is the page at the start of the collection, such as `/docs/`. Set `slug` in the front matter to change the slug or the path. Two files with the same slug fail the build. Files named `_index.md` are ignored.

A file named `index.md` is a page bundle. Its slug is the name of its directory, and the other files in the directory are published next to the page:

```text
content/blog/my-trip/
├── index.md       ->  /blog/my-trip/
└── map.png        ->  /blog/my-trip/map.png
```

In `index.md`, refer to the file by its name: `![The route](map.png)`.

Entries with `draft = true` or a date in the future are not published. `site:build --drafts` includes them.

## Front matter

Laravel Static reads these fields:

| Field | Type | Use |
|---|---|---|
| `title` | string | Required. |
| `description` | string | The summary in listings and feeds. |
| `date` | date, such as `2026-12-10` | The sort order, feeds and the sitemap. |
| `updated` | date | The sitemap and Atom feeds. |
| `slug` | string | The URL segment of the entry. |
| `draft` | boolean | Leaves the entry out of a normal build. |
| `tags` | list of strings | `ContentRepository::tagged`. |
| `template` | string | The view for this entry. |

All other fields are the data of the entry. By default, the data is a `Metadata` map. To check the data at build time, give the collection a type:

```rust
#[derive(Deserialize, Serialize)]
struct Post {
    author: String,
    #[serde(default)]
    featured: bool,
}

MarkdownCollection::new("blog").front_matter::<Post>()
```

A file that does not match `Post` fails the build with the file name and the field. In a handler, read the value with `entry.data::<Post>()`. It returns `None` if `Post` is not the type of the collection.

## Markdown

Markdown supports tables, strikethrough, task lists, footnotes and GitHub alerts, such as `> [!NOTE]`. An alert becomes `<blockquote class="markdown-alert-note">`. `StaticSiteConfig::smart_punctuation(true)` writes typographic quotes, dashes and ellipses. Raw HTML is escaped. Use `.raw_html(true)` only for files that you trust.

Each heading gets an `id` from its text, as GitHub makes it: `## Getting started` gets `id="getting-started"`. To set the `id`, write `## Getting started {#start}`. The headings are also in `page.toc`.

To highlight fenced code blocks, select themes. The colors are inline styles, so no style sheet is needed:

```rust
config.section_mut::<StaticSiteConfig>()
    .syntax_highlighting(Highlighting::light_dark("github-light", "github-dark"));
```

A fence with a title, such as ```` ```rust title="src/lib.rs" ````, becomes a `<figure class="code-block">` with the title in a `<figcaption>`.

`light_dark` uses the CSS function `light-dark()`, which follows the `color-scheme` of the page. Set it with `<meta name="color-scheme" content="light dark">` to follow the system, or with the CSS property `color-scheme` for a theme switch. Without a `color-scheme`, the light theme is used. Use `Highlighting::theme("github-dark")` for one theme. The theme names are the names of the [Shiki themes](https://shiki.style/themes).

## Templates

An entry view receives:

| Variable | Value |
|---|---|
| `page` | The entry: `slug`, `title`, `description`, `permalink`, `date`, `updated`, `draft`, `tags`, `data`, `toc`, `word_count` and `reading_time` (minutes). |
| `content` | The HTML of the body. |
| `collection` | The name of the collection. |
| `site` | `url` and `name`. `url` is the origin of `APP_URL`, such as `https://example.com`, without the deployment prefix. The build adds the prefix to links. |

A listing view receives `posts` (the entries of the page, newest first), `pagination`, `collection` and `site`. `pagination` has `page`, `pages`, `per_page`, `total`, and the paths `previous` and `next`:

```html
{% for post in posts %}
  <a href="{{ post.permalink }}">{{ post.title }}</a>
{% endfor %}
{% if pagination.next %}<a href="{{ pagination.next }}">Older posts</a>{% endif %}
```

Page 1 is the listing page, such as `/blog/`. Page 2 is `/blog/page/2/`. `/blog/page/1/` redirects to `/blog/`.

The filter `markdown` converts text to HTML in any view: `{{ text | markdown }}`. With `inline=true`, a single paragraph has no `<p>` around it.

Without your own views, the package views `static::post` and `static::collection` are used. To change them, put a file at `resources/views/vendor/static/post.html`.

## Feeds

`.feed("/rss.xml")` adds an RSS feed. `.feed(Feed::atom("/atom.xml"))` adds an Atom feed. Call `.feed()` again for more feeds of the same entries. Set the title with `.title(..)` and the description with `.description(..)`. The default title is `APP_NAME`.

A feed has the 20 newest entries that have a date, with their full content. Links in the content are absolute URLs.

## Queries

Use `Inject<ContentRepository>` in a handler to query `entries`, `find`, `tagged` or `all`. During a build, the handler receives the content of the build, with drafts if requested. Outside a build, the content is read on first use and kept until the process stops.

`entry.markdown` is the Markdown source of the body, for example to publish each page as Markdown for AI agents.

The `permalink` of an entry is its path in the application, such as `/blog/hello/`. The build adds the deployment prefix when it rewrites links.

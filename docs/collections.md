# Collections and templates

```rust
MarkdownCollection::new("blog")
    .directory("content/blog")
    .permalink("/blog/{slug}/")
    .template("static::post")
    .index("/blog/", "static::collection")
    .feed("/rss.xml")
```

Files must begin with TOML (`+++`) or YAML (`---`) front matter. Title is required. Date and updated accept YYYY-MM-DD. Slugs are unique within a collection; nested directories organize files but do not change URLs. Draft and future-dated posts are omitted in production, including RSS and sitemap.

## Typed front matter

Laravel Static reads `title` (required), `description`, `date`, `updated`, `slug`, `draft`, `tags` and `template`. All other fields are the data of the entry. By default, the data is a `Metadata` map. To check the data at build time, give the collection a type:

```rust
#[derive(Deserialize, Serialize)]
struct Post {
    author: String,
    #[serde(default)]
    featured: bool,
}

MarkdownCollection::new("blog").front_matter::<Post>()
```

A file that does not match `Post` fails the build with the file name and the field. In a handler, read the value with `entry.data::<Post>()`. It returns `None` if `Post` is not the type of the collection. Templates receive the value as `page.data`, for example `{{ page.data.author }}`.

## Queries

Use `Inject<ContentRepository>` in a custom Laravel handler to query `entries`, `find`, `tagged`, or `all`. The export receives the same immutable content snapshot, including drafts when requested. Dynamic mode caches the published snapshot until restart.

The `permalink` of an entry is its path in the application, such as `/blog/hello/`. The build adds the deployment prefix when it rewrites links.

Entry templates receive `page`, `collection`, `site` and the trusted rendered `content` HTML; listing templates get `posts`, `collection` and `site`. Use normal Laravel MiniJinja template inheritance and package overrides. Markdown raw HTML is escaped by default; opt in via `.raw_html(true)` only for trusted files.

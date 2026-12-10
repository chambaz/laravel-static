# Laravel Static

**Build with Laravel Rust. Publish anywhere.**

An independent, route-first static publishing library for Laravel Rust. Combine ordinary application routes and Markdown collections, then prerender them through the same HTTP router into a static directory.

> Development preview: the framework dependency is pinned to the verified crates.io release 0.3.0. This crate is not published to crates.io yet.

## Install locally

Add the library as a path dependency (the consuming application must use Laravel Rust 0.3.0).

```toml
laravel-static = { path = "../laravel-static" }
```

Register the provider in your application's configuration:

```rust
use laravel_static::{StaticSiteConfig, StaticSiteServiceProvider, MarkdownCollection};

Application::configure()
    .with_providers(|p| { p.add(StaticSiteServiceProvider); })
    .with_config(|config, _| {
        config.section_mut::<StaticSiteConfig>()
            .route("/")
            .route("/about")
            .collection(MarkdownCollection::new("blog")
                .index("/blog/", "static::collection")
                .feed("/rss.xml"));
    })
```

Ordinary Laravel routes and handlers are unchanged. Add Markdown at `content/blog/hello.md`:

```markdown
+++
title = "Hello"
date = 2020-01-01
+++

Hello from **Markdown**.
```

YAML front matter is also supported. The package supplies default namespaced templates; use `.template("blog.post")` and `.index("/blog/", "blog.index")` to select your own views.

## Run the example

Rust 1.99 or later is required.

```sh
cd examples/personal-site
cp .env.example .env
cargo run -- site:check
cargo run -- site:list
cargo run -- site:build
cargo run -- site:serve --port 3000
```

Preview defaults to localhost; explicitly use `--host 0.0.0.0` only when you want network access. With the Laravel CLI installed, the same commands are available as `laravel site:build` etc. Running the application without a command uses the normal Laravel server.

Deploy only the contents of `_site/` to any static host with directory indexes. No Rust runtime is required there.

## Behavior and configuration

- Explicit public GET paths only; 200 HTML responses required. No automatic crawl or redirect following.
- Clean URLs: `/about` exports to `about/index.html`; explicit `.html` paths remain files.
- APP_URL supplies the origin and optional deployment prefix; package-generated links preserve the prefix.
- Paths are relative to the application's base directory. Assets are copied from `public/` by default. Run any Vite build before export.
- `site:build --drafts` writes a separate `_site-drafts/` directory. Preview it with `site:serve --drafts`.
- Content metadata: title (required), description, date, updated, slug, draft, tags, template, extra and other fields.
- Content is sorted newest first. Future and draft entries are excluded from production.
- Raw HTML in Markdown is escaped by default. Enable it only for trusted repository content.
- Builds stage all files before replacing the previous managed output; unmanaged nonempty directories are refused.
- Route providers enumerate programmatic paths; build tasks run at BeforeRender, AfterRender or BeforePublish.
- The build runs handlers and middleware as anonymous requests: choose only public, read-only, deterministic routes. Do not export private or session-specific pages.
- Dynamic mode uses a lazily initialized repository. Restart the process to load changed content; file watching is deferred.

## From Zola

Keep TOML front matter and Markdown, configure a collection for your blog, move static assets to `public/`, and adapt Tera templates to Laravel's MiniJinja views. Configure native routes for custom pages; preserve existing paths. Section files, Zola-specific template functions, taxonomy pages and automatic shortcode migration are deferred.

## Development

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

See [CONTRIBUTING.md](CONTRIBUTING.md). MIT licensed.

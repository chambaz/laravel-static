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

YAML front matter is also supported. The package supplies default namespaced templates; use `.template("blog.post")` and `.index("/blog/", "blog.index")` to select your own views. Collections also support typed front matter, page bundles, pagination, syntax highlighting, and RSS and Atom feeds. See [docs/collections.md](docs/collections.md).

## Run the example

Rust 1.99 or later is required.

```sh
cd examples/personal-site
cp .env.example .env
cargo run -- site:check   # render every page, change nothing
cargo run -- site:list    # list the pages of a build
cargo run -- site:build
cargo run -- site:serve --port 3000
```

Preview defaults to localhost; explicitly use `--host 0.0.0.0` only when you want network access. With the Laravel CLI installed, the same commands are available as `laravel site:build` etc. Running the application without a command uses the normal Laravel server.

Deploy only the contents of `_site/` to any static host with directory indexes. No Rust runtime is required there.

## Behavior and configuration

- Only the paths that you configure are exported. With `export_routes(true)`, every `GET` route and redirect route without parameters is exported too, so you declare it once. Each path is requested with `GET` and must return status 200.
- Clean URLs: `/about` exports to `about/index.html`. A path with a file extension, such as `/robots.txt` or `/feed.json`, exports to that file with any content type.
- A route that redirects exports a redirect page. `/404.html` can return status 404.
- `APP_URL` supplies the origin and an optional deployment prefix, such as `https://example.com/docs`.
- Links to the site in exported HTML are rewritten to the published URL: `/about` becomes `/docs/about/`. This applies to the attributes `href`, `src`, `srcset`, `poster` and `action`, and to absolute site URLs in `<meta content>`. URLs in CSS, JavaScript and non-HTML files are not rewritten.
- A build reports each link to a site path that is not in the output, and each link to a heading or other `id` that the page does not have. `site:check` fails on them; `fail_on_broken_links(true)` makes `site:build` fail too.
- `crawl(true)` also exports every page that an exported page links to with `<a href>`. A link that the application cannot render fails the build. Enable it only if all linked pages are public.
- Paths are relative to the application's base directory. Assets are copied from `public/` by default. Run any Vite build before export.
- `site:build --drafts` writes a separate `_site-drafts/` directory. Preview it with `site:serve --drafts`.
- Front matter: Laravel Static reads `title` (required), `description`, `date`, `updated`, `slug`, `draft`, `tags` and `template`. All other fields are the data of the entry. Use `.front_matter::<T>()` to read them into your own type; a file that does not match `T` fails the build.
- Content is sorted newest first. Future and draft entries are excluded from production.
- Raw HTML in Markdown is escaped by default. Enable it only for trusted repository content.
- Builds stage all files before replacing the previous managed output; unmanaged nonempty directories are refused.
- Route providers enumerate programmatic paths; build tasks run at BeforeRender, AfterRender or BeforePublish.
- The build runs handlers and middleware as anonymous requests: choose only public, read-only, deterministic routes. Do not export private or session-specific pages.
- In server mode with `APP_DEBUG=true`, a change to content is read on the next request, and open pages reload when a file of the project changes. `SITE_DRAFTS=true` shows drafts in server mode. See [docs/development.md](docs/development.md).

## From Zola

Keep TOML front matter and Markdown, configure a collection for your blog, move static assets to `public/`, and adapt Tera templates to Laravel's MiniJinja views. Configure native routes for custom pages; preserve existing paths. Section files, Zola-specific template functions, taxonomy pages and automatic shortcode migration are deferred.

## Website

`site/` is the website and documentation of Laravel Static, built with Laravel Static. It uses Tailwind CSS and the components of shadcn/ui, written as MiniJinja macros.

```sh
cd site
npm install
npm run check     # build the CSS, render every page and check every link
npm run preview   # build the site, and serve it on http://127.0.0.1:4400
```

## Development

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

See [CONTRIBUTING.md](CONTRIBUTING.md). MIT licensed.

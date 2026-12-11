<img src="site/public/russet.svg" alt="" width="96" height="80">

# Russet

**Static publishing for Laravel Rust.**

Russet publishes a [Laravel Rust](https://laravel.com/rust) application as a static website. It renders your routes and Markdown collections through the application router, and writes HTML that any static host can serve.

**Documentation: [laravel-static.up.railway.app](https://laravel-static.up.railway.app)**

> [!NOTE]
> Russet is a preview. It works with Laravel Rust 0.3.0 and is not on crates.io yet. It is an independent project, not an official Laravel package.

## Quick start

Add the package to a Laravel Rust application:

```sh
cargo add russet --git https://github.com/chambaz/laravel-static
```

Register the service provider, and publish every route without parameters:

```rust
use russet::{StaticSiteConfig, StaticSiteServiceProvider};

Application::configure()
    .with_providers(|providers| {
        providers.add(StaticSiteServiceProvider);
    })
    .with_config(|config, _| {
        config.section_mut::<StaticSiteConfig>().export_routes(true);
    })
```

Build the site with the [Laravel CLI](https://laravel.com/rust/docs/installation#installing-the-laravel-cli):

```sh
laravel russet:build   # write the site to _site/
laravel russet:serve   # preview it on http://127.0.0.1:8080
```

Upload `_site/` to any static host. Read the [installation guide](https://laravel-static.up.railway.app/docs/installation/) for the next steps.

## Features

- [Route export](https://laravel-static.up.railway.app/docs/routes/): routes, redirects and files, with route providers for pages with parameters, and opt-in crawling.
- [Markdown collections](https://laravel-static.up.railway.app/docs/collections/): typed front matter, page bundles, pagination, and RSS and Atom feeds.
- [Markdown](https://laravel-static.up.railway.app/docs/markdown/): syntax highlighting, heading anchors, GitHub alerts and safe defaults.
- [Links](https://laravel-static.up.railway.app/docs/links/): deployment prefixes, trailing slashes, and a check of every link and anchor.
- [Development](https://laravel-static.up.railway.app/docs/development/): content reload, live reload and drafts in the application server.
- [Deployment](https://laravel-static.up.railway.app/docs/deployment/): staged builds that replace the output only when every page succeeds.

## Repository

| Folder | Contents |
|---|---|
| `src/` | The crate. |
| `site/` | The website and documentation, built with Russet. Railway deploys it from `main`. |
| `examples/personal-site/` | A small example application. |

Run the checks of the crate:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Work on the website:

```sh
cd site
npm install
laravel dev       # the application server, with Tailwind CSS in watch mode
npm run check     # build the CSS, render every page and check every link
```

See [CONTRIBUTING.md](CONTRIBUTING.md). MIT licensed.

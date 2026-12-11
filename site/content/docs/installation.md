---
title: Installation
description: Add Laravel Static to a Laravel Rust application, and publish your first page.
---

## Requirements

- A Laravel Rust 0.3.0 application. To make one, follow the [Laravel Rust installation guide](https://laravel.com/rust/docs/installation).
- Rust 1.99 or later.
- The [Laravel CLI](https://laravel.com/rust/docs/installation#installing-the-laravel-cli), which runs the commands of your application. Without it, run each command with Cargo: `cargo run -- site:build` instead of `laravel site:build`.

Laravel Static does not need Node.js, a database or Redis. If your application uses Vite, Node.js builds the assets, as it does without Laravel Static.

## Add the package

Laravel Static is not on crates.io yet. Add it from Git:

```shell
cargo add laravel-static --git https://github.com/chambaz/laravel-static
```

## Register the service provider

Add `StaticSiteServiceProvider` to your application in `src/app.rs`. Then turn on `export_routes`, which publishes every route without parameters:

```rust title="src/app.rs"
use laravel_static::{StaticSiteConfig, StaticSiteServiceProvider};

Application::configure()
    .with_providers(|providers| {
        providers.add(StaticSiteServiceProvider);
    })
    .with_config(|config, _| {
        config.section_mut::<StaticSiteConfig>().export_routes(true);
    })
```

The provider adds the `site:*` commands, the collection routes and the content repository. It does not change your routes or handlers.

## Set the site URL

Laravel Static uses `APP_URL` for absolute links, the sitemap and feeds. Set it to the public URL of the site:

```ini title=".env"
APP_URL=https://example.com
```

If the site is below a path, such as `https://example.com/docs`, include the path. See [Links and URLs](/docs/links/#the-site-url).

## Build the site

```shell
laravel site:build
```

Laravel Static renders each page and writes the site to `_site/`. Add `_site/` to `.gitignore`.

## Preview the build

```shell
laravel site:serve
```

This serves `_site/` on `http://127.0.0.1:8080`. To work on the site, run the application as a server instead, with `laravel serve`. See [Development](/docs/development/).

## Next steps

- [Export routes](/docs/routes/) with parameters, such as one page for each product.
- Add a [Markdown collection](/docs/collections/), such as a blog.
- [Deploy](/docs/deployment/) the site.

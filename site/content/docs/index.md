---
title: Introduction
description: Laravel Static publishes a Laravel Rust application as a static website.
---

Laravel Static is a package for [Laravel Rust](https://laravel.com/rust). It renders the pages of your application through the application router, and writes them as static files. Any static host can serve the result. The server needs no Rust, no database and no application process.

You build the site as an ordinary Laravel Rust application: routes, handlers, middleware, MiniJinja views and services. While you work, the application runs as a server. When you publish, `cargo run -- site:build` writes each page to `_site/`.

> [!NOTE]
> Laravel Static is a preview. It works with Laravel Rust 0.3.0 and is not on crates.io yet. It is an independent project, not an official Laravel package.

## What it does

- **Exports routes.** Each page is a route of your application. Laravel Static sends each route an anonymous `GET` request in the same process, and saves the response. See [Export routes](/docs/routes/).
- **Publishes Markdown.** A collection is a folder of Markdown files with front matter. Laravel Static gives each file a route, a page and a place in feeds and the sitemap. See [Markdown collections](/docs/collections/).
- **Fixes links.** Links in each page get the URL that the published site uses. The build reports every link to a page, a file or a heading that does not exist. See [Links and URLs](/docs/links/).
- **Builds safely.** A build writes to a staging folder. It replaces the output only if every page succeeds. See [Deployment](/docs/deployment/).

## When to use it

Laravel Static suits a site whose pages are the same for every reader: a personal site, a blog, documentation, a product site or a portfolio. Because each page is a route, a handler can read a database or an API at build time, and the published page has the result.

It does not suit pages that change for each reader, such as an account page, or pages that take form input. A static host cannot run handlers. You can keep those routes in the same application and serve them from a Laravel Rust server.

## Next steps

1. [Install Laravel Static](/docs/installation/) in a Laravel Rust application.
2. Read [how a build works](/docs/how-it-works/).
3. [Export routes](/docs/routes/) and add [Markdown collections](/docs/collections/).

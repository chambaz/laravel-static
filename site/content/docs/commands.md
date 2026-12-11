---
title: Commands
description: The site commands, their options and their exit codes.
---

Russet adds four commands to your application. Run them with the [Laravel CLI](https://laravel.com/rust/docs/installation#installing-the-laravel-cli) from any folder of the application, such as `laravel russet:build`. Without the CLI, run them with Cargo, such as `cargo run -- russet:build`.

## russet:build

Builds the site and replaces the output folder.

```shell
laravel russet:build [--drafts]
```

- `--drafts` includes drafts and future-dated entries, and writes to `_site-drafts/`.

It prints a warning for each broken link. It fails, and changes nothing, if a page fails to render, or if it finds a broken link and `fail_on_broken_links` is on.

## russet:check

Renders every page in a temporary folder, and changes nothing.

```shell
laravel russet:check [--drafts]
```

It fails if a page fails to render, or if a page has a broken link. Run it in CI.

## russet:list

Lists the pages that a build publishes, with their source and their output file.

```shell
laravel russet:list [--drafts]
```

```text
/            registered      index.html
/blog/       collection:blog blog/index.html
/blog/hello/ markdown:blog   blog/hello/index.html
/old/        registered      old/index.html  -> /new/
```

It renders every page, so it also shows redirects and pages that a crawl finds.

## russet:serve

Serves the output folder, to preview a build.

```shell
laravel russet:serve [--port 8080] [--host 127.0.0.1] [--drafts]
```

It serves `404.html` for a missing page. It listens on `127.0.0.1` by default; use `--host 0.0.0.0` only to preview from another device. To work on the site, run the application server instead. See [Development](/docs/development/).

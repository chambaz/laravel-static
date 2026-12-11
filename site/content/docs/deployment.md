---
title: Deployment
description: Build the site and serve it from any static host.
---

## Build

1. If your application uses Vite, build the assets first: `npm run build`.
2. Set `APP_URL` to the public URL of the site.
3. Run `cargo run -- site:build`.
4. Upload the contents of `_site/` to the host.

The host needs no Rust, no database and no application process. It must serve `about/index.html` for `/about/`, which every common static host does.

## The output

| File | What it is |
|---|---|
| `index.html`, `about/index.html`, ... | The pages. |
| `404.html` | The page for a missing URL, if you export `/404.html`. |
| `sitemap.xml` | Every page, without drafts, redirect pages, pages marked `noindex` and `/404.html`. |
| Feeds, such as `blog/atom.xml` | The feeds of your collections. |
| The files of `public/` | Copied as they are. |
| `.laravel-static-manifest.json` | The list of pages. It marks the folder as output of Laravel Static. |

Laravel Static refuses to replace a folder that has files but no manifest, so it never deletes a folder that it did not make. Do not add files to `_site/` by hand. Hide the manifest from visitors.

## Redirects

A route that redirects is published as a redirect page, so redirects work on any host. A host with redirect rules can answer old URLs with a real `301` first. A build task can write those rules from your routes. See [Extending](/docs/extending/#build-tasks).

## Caddy

```text title="Caddyfile"
:80 {
	root * /srv
	encode zstd gzip
	file_server {
		hide .laravel-static-manifest.json
	}
	handle_errors 404 {
		rewrite * /404.html
		file_server
	}
}
```

## A container

This `Dockerfile` builds the site in one stage, and serves it with Caddy in the next:

```dockerfile title="Dockerfile"
FROM rust:1-bookworm AS build
WORKDIR /app
COPY . .
RUN cp .env.example .env && cargo run --release --locked -- site:build

FROM caddy:2-alpine
COPY Caddyfile /etc/caddy/Caddyfile
COPY --from=build /app/_site /srv
```

## In CI

Run `cargo run -- site:check` on each pull request. It fails on a page that does not render, and on a broken link.

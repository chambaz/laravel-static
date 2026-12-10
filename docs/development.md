# Development

Run the application as a server while you work on the site:

```sh
cargo run -- serve
```

Each page is rendered on request, through the same routes, handlers and views that the build uses. Run `site:build` and `site:serve` only to check the static output.

## Debug mode

With `APP_DEBUG=true` in `.env`, the server helps you while you edit:

- **Content reload.** When a file of a collection changes, the next request reads the content again. You do not need to restart the server. A file with an error shows the error page until you fix it.
- **Live reload.** Each HTML page gets a small script. Once a second, it asks the server for the version of the project, and it reloads the page when the version changes. The version changes when a file of the project changes, such as content, a view, a file in `data/` or a file in `public/`. It also changes when the server restarts. Changes in `src/`, `target/`, `node_modules/`, `storage/`, hidden directories and the output directories are ignored.

Templates are read from disk on each request in debug mode, so a view change also shows after the reload. A change to Rust code needs a new build of the application: use `laravel dev`, or restart `cargo run -- serve`. The open pages reload when the server is back.

The script is never in a build, even with `APP_DEBUG=true`. Without debug mode, the server reads the content once and adds no script.

The script is an inline `<script>`. If your application sends a Content Security Policy that blocks inline scripts, live reload does not work in debug mode.

## Drafts

Set `SITE_DRAFTS=true` to show drafts and future-dated entries in the server. A build includes them only with `site:build --drafts`.

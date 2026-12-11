# Configuration

Register `StaticSiteServiceProvider`, then mutate `StaticSiteConfig` in `with_config`. Defaults are `_site`, `public`, sitemap enabled, 30-second route timeout and 16 MiB maximum response body. Set `APP_URL` to your production URL (including a deployment prefix, if applicable). All source/output paths are relative to the application base.

`export_routes(true)` exports every `GET` route and redirect route of the application that has no parameters. Routes with parameters still need `route`, `routes_from` or a route provider. `route(path)` adds a concrete URL, such as `/about`, `/robots.txt` or `/404.html`. `crawl(true)` also exports the pages that exported pages link to. `routes_from("/projects/{slug}", ["a","b"])` expands a single placeholder. `collection` adds a Markdown collection; `asset_dir` appends an explicit public directory. `assets` may be replaced for customized asset roots. `route_provider` registers an async provider that yields concrete public paths. `build_task` registers an ordered, synchronous extension stage.

Builds reject duplicated output paths, overlapping source/output directories and unmanaged nonempty output. Do not place credentials or private files in explicitly configured public asset directories.

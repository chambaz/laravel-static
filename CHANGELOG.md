# Changelog

## 0.1.0 (unreleased)

- Native Laravel Rust service provider and commands.
- In-process application route publishing, Markdown collections, static assets, RSS and sitemap.
- Staged output, collision validation, build extensions and static preview.
- Export of non-HTML routes, redirect pages and `/404.html`.
- Link rewriting for the deployment prefix and trailing slashes, a broken link report, and opt-in crawling.
- `site:check` renders every page without a change to the output.
- Typed front matter: `MarkdownCollection::front_matter::<T>()` and `ContentEntry::data::<T>()`. `ContentEntry::metadata` is replaced by `data`.
- Page bundles: `index.md` takes its slug from its directory, and its other files are published next to it.
- Heading ids, `page.toc`, `page.word_count` and `page.reading_time`.
- Syntax highlighting with `StaticSiteConfig::syntax_highlighting`.
- Pagination with `MarkdownCollection::paginate`.
- Atom feeds, feed titles and descriptions, and the full content in feed items. Feeds are routes, so they also work without a build.
- The template filter `markdown`.
- `StaticSiteConfig::smart_punctuation`.
- In debug mode, the server reads changed content again and reloads open pages when a file changes. `SITE_DRAFTS=true` shows drafts in the server.
- Relative links resolve from the published URL of a page, such as `/blog/post/`.
- The build summary uses the singular form for one page, collection or asset.
- `{path}` permalinks: the URL of an entry follows its directories, such as `/docs/cli/install/`.
- Code blocks have `tabindex="0"`, so a keyboard can scroll them. Code fence titles, GitHub alerts, GitHub-style heading ids, and `ContentEntry::markdown`.
- The broken link report includes links to fragments that a page does not have.
- Heading attributes other than the id and classes are dropped, so Markdown cannot add attributes such as `onclick`.
- Links resolve as a browser resolves them: links to files without an extension, such as `/LICENSE`, keep their path; `<base href>` is followed; a relative redirect resolves from the requested URL; percent-encoded paths are checked.
- Bundle files can have any safe name, such as `My Photo@2x.png`. Markdown keeps links such as `tel:` and `sms:`, and `data:image/` images.
- A `{path}` collection can have an `index.md` at its root. Front matter dates can be date-times.
- `site.url` in collection views is the origin, without the deployment prefix.
- The build lock is in the temporary directory of the system, not in the project.
- `site:check` fails on broken links.
- `BuildContext` has `base`, the base directory of the application, and `publishing`, which is false in `site:check` and `site:list`. `fail_on_broken_links(true)` makes `site:build` fail too, without a change to the output.
- The `id` of an Atom feed is the URL of the feed. A collection can have several feeds: `feed()` adds one.
- `/blog/page/1/` of a paginated collection redirects to `/blog/`.
- `export_routes(true)` exports every `GET` route and redirect route without parameters, so a route needs no second declaration with `route()`.
- Redirect pages keep the query and the fragment of the old URL. The sitemap leaves out pages marked `noindex`.
- `site:serve` serves `404.html` for a missing page. `site:build` warns if `APP_URL` is a local address.

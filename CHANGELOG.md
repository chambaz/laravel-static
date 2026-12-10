# Changelog

## 0.1.0 (unreleased)

- Native Laravel Rust service provider and commands.
- In-process application route publishing, Markdown collections, static assets, RSS and sitemap.
- Staged output, collision validation, build extensions and static preview.
- Export of non-HTML routes, redirect pages and `/404.html`.
- Link rewriting for the deployment prefix and trailing slashes, a broken link report, and opt-in crawling.
- `site:check` renders every page without a change to the output.
- Typed front matter: `MarkdownCollection::front_matter::<T>()` and `ContentEntry::data::<T>()`. `ContentEntry::metadata` is replaced by `data`.
- `site:serve` serves `404.html` for a missing page. `site:build` warns if `APP_URL` is a local address.

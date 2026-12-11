---
title: Links and URLs
description: The site URL, how the build rewrites links, and how it checks them.
---

## The site URL

`APP_URL` is the public URL of the site. The build uses it for the sitemap, feeds, absolute links and canonical links. It must be an absolute `http` or `https` URL, without a query or credentials.

A site can be below a path, such as `https://example.com/docs`. The path is the deployment prefix. Write links in your application without it; the build adds it.

`russet:build` warns if `APP_URL` is a local address, such as `http://localhost:3000`.

## Rewritten links

Each link of a published page to the site is rewritten to the URL that the published site uses:

| In the application | Published, with `APP_URL=https://example.com/docs` |
|---|---|
| `/about` | `/docs/about/` |
| `/about?tab=2#team` | `/docs/about/?tab=2#team` |
| `https://example.com/about` | `https://example.com/docs/about/` |
| `/css/site.css` | `/docs/css/site.css` |
| `/LICENSE`, a file in `public/` | `/docs/LICENSE` |
| `https://laravel.com` | Not changed |

A path that ends in a segment with a dot is a file. A path to a file of the output keeps its form, even without an extension. Every other path is a page, and gets a trailing slash.

These attributes are rewritten: `href`, `src`, `srcset`, `poster` and `action`. So is the `content` of a `<meta>` element that is an absolute URL of the site, such as `og:url`. A relative link resolves from the published URL of its page, or from `<base href>`, as a browser resolves it. URLs in CSS, JavaScript and other files are not rewritten.

## Broken links

The build records each link of each page, and each `id` of each page. After it writes all files, it reports:

- each link to a path that is not in the output, such as `/about/team/`;
- each link to an `id` that its page does not have, such as `/about/#team`.

`#top` needs no `id`. A link with a percent-encoded path, such as `/files/My%20Photo.png`, is checked by its decoded name.

`russet:build` reports broken links as warnings. `russet:check` fails on them. To make the build fail too, without a change to the output:

```rust
config.section_mut::<StaticSiteConfig>().fail_on_broken_links(true);
```

This site turns it on, so each link in this documentation is checked.

---
title: How a build works
label: How it works
description: The steps of site:build, from the export plan to the published output.
---

`cargo run -- site:build` runs in five steps. If any step fails, the build stops and the previous output does not change.

## 1. Plan

Laravel Static boots the application and reads the configuration. It then makes the export plan: the list of pages and files to publish, and the output file of each one.

The plan has:

- the routes that [`export_routes`](/docs/routes/#export-every-route) finds, and the paths from `route`, `routes_from` and route providers;
- the listing pages, entries, bundle files and feeds of each [collection](/docs/collections/);
- the files of `public/`.

Laravel Static checks the plan before it renders a page. Two sources that write the same file are an error. So is a file with the same path as a directory, such as `blog` and `blog/index.html`. Paths are compared without letter case, because some file systems ignore it.

## 2. Render

For each page, Laravel Static sends an anonymous `GET` request to the application router, in the same process. No network listener is used. The request goes through your middleware, handlers and views, as a request from a browser does.

A page must return status `200` with the content type `text/html`. A path with a file extension, such as `/feed.json`, can return any content type. A route that redirects is published as a redirect page. Any other status fails the build. See [Export routes](/docs/routes/#what-a-route-can-return).

## 3. Rewrite links

Laravel Static rewrites the links of each HTML page for the published site. `/about` becomes `/about/`, and a site below `/docs` gets the prefix: `/docs/about/`. It also records each link, and each `id` of the page. See [Links and URLs](/docs/links/).

## 4. Add files

Laravel Static copies the files of `public/`, and writes `sitemap.xml`. Build tasks can add more files. See [Extending](/docs/extending/#build-tasks).

## 5. Publish

Laravel Static checks every recorded link against the output. It reports each link to a path that is not in the output, and each link to a heading that the page does not have.

The build writes all files to a staging folder next to the output. When every step succeeds, the staging folder replaces `_site/`. Pages that you removed from the site disappear from the output.

Two builds of the same output cannot run at the same time: the second fails. A lock file in the temporary folder of the system prevents it.

## A check

`cargo run -- site:check` runs the same steps in a temporary folder, and does not change the output. It fails if a page has a broken link, so you can run it in CI. See [Commands](/docs/commands/#sitecheck).

---
title: Templates
description: The views of collection pages, their variables, and how handlers query content.
---

Laravel Static renders collection pages with the MiniJinja views of your application. Pages from your own routes use your own handlers and views, as usual.

## Entry pages

The view of an entry is the `template` of the collection, or the `template` field of the entry. It receives:

| Variable | Value |
|---|---|
| `page` | The entry: `slug`, `title`, `description`, `permalink`, `date`, `updated`, `draft`, `tags`, `data`, `toc`, `word_count` and `reading_time`. |
| `content` | The HTML of the body. |
| `collection` | The name of the collection. |
| `site` | `url`, the origin of `APP_URL`, and `name`, from `APP_NAME`. |

```html title="resources/views/blog/post.html"
{% extends "layouts.base" %}
{% block content %}
<article>
  <h1>{{ page.title }}</h1>
  {% if page.date %}<time datetime="{{ page.date }}">{{ page.date | date("%d %B %Y") }}</time>{% endif %}
  {{ content }}
</article>
{% endblock %}
```

`page.permalink` is the path of the page in the application, such as `/blog/hello-world/`. Write links with it; the build adds the deployment prefix. See [Links and URLs](/docs/links/).

## Listing pages

The view of a listing receives `posts`, the entries of the page, and `pagination`, `collection` and `site`:

```html title="resources/views/blog/index.html"
{% for post in posts %}
  <a href="{{ post.permalink }}">{{ post.title }}</a>
{% endfor %}
{% if pagination.next %}<a href="{{ pagination.next }}">Older posts</a>{% endif %}
```

`pagination` has `page`, `pages`, `per_page`, `total`, and the paths `previous` and `next`.

## Default views

Without your own views, the collection uses `static::post` and `static::collection`. These are plain pages without styles. To change one, add your own view at `resources/views/vendor/static/post.html`, or set `.template()` and `.index()` to your own views.

## Variables in a view

A view fails if it uses a variable that it did not receive. In a layout that collection pages and your own pages share, test the variable first:

```html
{% if page is defined %}<title>{{ page.title }}</title>{% endif %}
```

## Query content in a handler

The content repository has every entry of every collection. Inject it into a handler:

```rust
use laravel::{container::Inject, prelude::*, view::View};
use laravel_static::ContentRepository;

pub async fn home(content: Inject<ContentRepository>) -> View {
    let posts: Vec<_> = content.entries("blog").into_iter().take(3).collect();
    view("home", data! { posts })
}
```

| Method | Returns |
|---|---|
| `entries(collection)` | The entries of a collection, newest first. |
| `find(collection, slug)` | One entry. |
| `tagged(collection, tag)` | The entries with a tag, newest first. |
| `all()` | The entries of all collections. |
| `collections()` | The names of the collections. |

During a build, every request receives the same content, with drafts if the build includes them. In the server, the content reloads when a file changes in debug mode. See [Development](/docs/development/).

`entry.markdown` is the Markdown source of the body, for example to publish each page as Markdown for AI agents.

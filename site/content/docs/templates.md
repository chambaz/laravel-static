---
title: Templates
description: The views of collection pages, their variables, and how handlers query content.
---

Russet renders collection pages with the MiniJinja views of your application. Pages from your own routes use your own handlers and views, as usual.

## Entry pages

The view of an entry is the `template` of the collection, or the `template` field of the entry. It receives:

| Variable | Value |
|---|---|
| `page` | The entry: `slug`, `title`, `description`, `permalink`, `date`, `updated`, `draft`, `tags`, `terms`, `data`, `toc`, `word_count` and `reading_time`. |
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

## Taxonomy pages

The view of the list of terms receives `terms`, `taxonomy`, `collection` and `site`. Each term has `name`, `slug`, `permalink` and `count`, the number of entries with the term:

```html title="resources/views/blog/topics.html"
{% for term in terms %}
  <a href="{{ term.permalink }}">{{ term.name }}</a> ({{ term.count }})
{% endfor %}
```

Each entry has its terms in `page.terms`, by taxonomy, with the same `name`, `slug` and `permalink`. Link the tags of a post to their pages:

```html
{% for tag in page.terms.tags %}
  <a href="{{ tag.permalink }}">{{ tag.name }}</a>
{% endfor %}
```

The view of a term page receives `term`, `posts`, `pagination`, `taxonomy`, `collection` and `site`, as a listing page does:

```html title="resources/views/blog/topic.html"
<h1>{{ term.name }}</h1>
{% for post in posts %}
  <a href="{{ post.permalink }}">{{ post.title }}</a>
{% endfor %}
```

## Default views

Without your own views, the collection uses `russet::post` and `russet::collection`, and a taxonomy uses `russet::taxonomy` and `russet::term`. These are plain pages without styles. To change one, add your own view at `resources/views/vendor/russet/post.html`, or set `.template()` and `.index()` to your own views.

## Variables in a view

A view fails if it uses a variable that it did not receive. In a layout that collection pages and your own pages share, test the variable first:

```html
{% if page is defined %}<title>{{ page.title }}</title>{% endif %}
```

## Query content in a handler

The content repository has every entry of every collection. Inject it into a handler:

```rust
use laravel::{container::Inject, prelude::*, view::View};
use russet::ContentRepository;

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
| `terms(collection, taxonomy)` | The terms of a taxonomy, sorted by name, such as for a tag cloud. |
| `term_entries(collection, taxonomy, slug)` | The entries with a term, newest first. |
| `all()` | The entries of all collections. |
| `collections()` | The names of the collections. |

During a build, every request receives the same content, with drafts if the build includes them. In the server, the content reloads when a file changes in debug mode. See [Development](/docs/development/).

`entry.markdown` is the Markdown source of the body, for example to publish each page as Markdown for AI agents.

---
title: Extending
description: Route providers, build tasks and builds from code.
---

## Route providers

A route provider returns the paths of pages that are known only at build time, such as one page for each row of a table. See [Export routes](/docs/routes/#routes-with-parameters).

```rust
#[async_trait::async_trait]
pub trait RouteProvider: Send + Sync {
    async fn paths(&self, app: &Application) -> Result<Vec<String>>;
}
```

A provider runs in the application, so it can resolve services and read the content repository.

## Build tasks

A build task adds a step to the build, such as a search index or redirect rules for a host.

```rust
use laravel_static::{BuildContext, BuildStage, BuildTask, Result};

pub struct Robots;

impl BuildTask for Robots {
    fn name(&self) -> &str {
        "robots"
    }

    fn stage(&self) -> BuildStage {
        BuildStage::BeforePublish
    }

    fn run(&self, context: &BuildContext<'_>) -> Result<()> {
        std::fs::write(context.staging.join("robots.txt"), "User-agent: *\n")?;
        Ok(())
    }
}

config.section_mut::<StaticSiteConfig>().build_task(Robots);
```

| Stage | When it runs |
|---|---|
| `BeforeRender` | Before the first page. The staging folder is empty. |
| `AfterRender` | After all pages and feeds, before the files of `public/` and the sitemap. |
| `BeforePublish` | After all files, before the output is replaced. |

`BuildContext` has:

| Field | Value |
|---|---|
| `config` | The `StaticSiteConfig`. |
| `content` | The content repository of the build. |
| `plan` | The export targets. |
| `staging` | The folder that becomes the output. Write files here. |
| `base` | The base folder of the application. Resolve your paths from it. |
| `publishing` | `true` for `site:build`, `false` for `site:check` and `site:list`. |

A task that returns an error fails the build, and the output does not change. Use `publishing` to skip slow work, such as a search index, in a check.

## Builds from code

`BuildService` runs a build or a check from Rust, for example in a test:

```rust
use laravel_static::{BuildOptions, BuildService};

let report = BuildService.check(&app, &BuildOptions::default()).await?;
assert!(report.broken_links.is_empty());
```

`build` publishes and `check` does not. Both return a `BuildReport` with the pages, the number of assets, the broken links and the time.

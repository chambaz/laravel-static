use crate::{BuildTask, RouteProvider};
use std::{path::PathBuf, sync::Arc, time::Duration};

#[derive(Clone)]
pub struct StaticSiteConfig {
    pub output: PathBuf,
    pub assets: Vec<PathBuf>,
    pub routes: Vec<String>,
    pub collections: Vec<MarkdownCollection>,
    pub sitemap: bool,
    pub timeout: Duration,
    pub max_body: usize,
    pub providers: Vec<Arc<dyn RouteProvider>>,
    pub tasks: Vec<Arc<dyn BuildTask>>,
    pub(crate) invalid_expansion: bool,
}
impl Default for StaticSiteConfig {
    fn default() -> Self {
        Self {
            output: "_site".into(),
            assets: vec!["public".into()],
            routes: vec![],
            collections: vec![],
            sitemap: true,
            timeout: Duration::from_secs(30),
            max_body: 16 * 1024 * 1024,
            providers: vec![],
            tasks: vec![],
            invalid_expansion: false,
        }
    }
}
impl StaticSiteConfig {
    pub fn output_dir(&mut self, path: impl Into<PathBuf>) -> &mut Self {
        self.output = path.into();
        self
    }
    pub fn route(&mut self, path: impl Into<String>) -> &mut Self {
        self.routes.push(path.into());
        self
    }
    pub fn routes_from(
        &mut self,
        pattern: &str,
        values: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> &mut Self {
        if pattern.matches("{slug}").count() != 1 {
            self.invalid_expansion = true;
        }
        for value in values {
            if !crate::content::valid_slug(value.as_ref()) {
                self.invalid_expansion = true;
            }
            self.routes.push(pattern.replace("{slug}", value.as_ref()));
        }
        self
    }
    pub fn collection(&mut self, collection: MarkdownCollection) -> &mut Self {
        self.collections.push(collection);
        self
    }
    pub fn asset_dir(&mut self, path: impl Into<PathBuf>) -> &mut Self {
        self.assets.push(path.into());
        self
    }
    pub fn route_provider(&mut self, provider: impl RouteProvider + 'static) -> &mut Self {
        self.providers.push(Arc::new(provider));
        self
    }
    pub fn build_task(&mut self, task: impl BuildTask + 'static) -> &mut Self {
        self.tasks.push(Arc::new(task));
        self
    }
}
#[derive(Debug, Clone)]
pub struct MarkdownCollection {
    pub name: String,
    pub directory: PathBuf,
    pub permalink: String,
    pub template: String,
    pub index: Option<(String, String)>,
    pub feed: Option<String>,
    pub raw_html: bool,
}
impl MarkdownCollection {
    pub fn new(name: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            directory: PathBuf::from("content").join(&name),
            permalink: format!("/{name}/{{slug}}/"),
            name,
            template: "static::post".into(),
            index: None,
            feed: None,
            raw_html: false,
        }
    }
    pub fn directory(mut self, path: impl Into<PathBuf>) -> Self {
        self.directory = path.into();
        self
    }
    pub fn permalink(mut self, path: impl Into<String>) -> Self {
        self.permalink = path.into();
        self
    }
    pub fn template(mut self, name: impl Into<String>) -> Self {
        self.template = name.into();
        self
    }
    pub fn index(mut self, path: impl Into<String>, template: impl Into<String>) -> Self {
        self.index = Some((path.into(), template.into()));
        self
    }
    pub fn feed(mut self, path: impl Into<String>) -> Self {
        self.feed = Some(path.into());
        self
    }
    pub fn raw_html(mut self, enabled: bool) -> Self {
        self.raw_html = enabled;
        self
    }
}

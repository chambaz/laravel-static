//! The public URL of the published site.
use crate::{BuildError, Result};
use url::Url;

/// The site URL from `APP_URL`: an origin and an optional deployment prefix.
#[derive(Debug, Clone)]
pub(crate) struct SiteUrl(Url);

impl SiteUrl {
    pub(crate) fn parse(value: &str) -> Result<Self> {
        let mut url =
            Url::parse(value).map_err(|e| BuildError::config(format!("invalid APP_URL: {e}")))?;
        if !matches!(url.scheme(), "http" | "https")
            || url.host_str().is_none()
            || url.query().is_some()
            || url.fragment().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err(BuildError::config(
                "APP_URL must be an absolute HTTP(S) URL without credentials, query or fragment",
            ));
        }
        let path = format!("{}/", url.path().trim_end_matches('/'));
        url.set_path(&path);
        Ok(Self(url))
    }

    /// The deployment prefix without a trailing slash. Empty for a site at the domain root.
    pub(crate) fn prefix(&self) -> &str {
        self.0.path().trim_end_matches('/')
    }

    /// The scheme, host and port, such as `https://example.com`.
    pub(crate) fn origin(&self) -> String {
        self.0.origin().ascii_serialization()
    }

    /// The host and port, for the `Host` request header.
    pub(crate) fn authority(&self) -> &str {
        &self.0[url::Position::BeforeHost..url::Position::AfterPort]
    }

    /// The absolute URL of a site path, with the deployment prefix.
    pub(crate) fn absolute(&self, path: &str) -> String {
        format!("{}{}", self.0, path.trim_start_matches('/'))
    }

    /// Returns true if the host is `localhost` or a loopback address.
    pub(crate) fn is_local(&self) -> bool {
        match self.0.host() {
            Some(url::Host::Domain(domain)) => domain == "localhost",
            Some(url::Host::Ipv4(address)) => address.is_loopback(),
            Some(url::Host::Ipv6(address)) => address.is_loopback(),
            None => false,
        }
    }

    pub(crate) fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_site_has_no_prefix() {
        for value in ["https://example.com", "https://example.com/"] {
            let site = SiteUrl::parse(value).unwrap();
            assert_eq!(site.prefix(), "");
            assert_eq!(site.origin(), "https://example.com");
            assert_eq!(site.as_str(), "https://example.com/");
            assert_eq!(site.absolute("/blog/"), "https://example.com/blog/");
        }
    }

    #[test]
    fn prefixed_site_keeps_the_prefix() {
        for value in ["http://localhost:3000/docs", "http://localhost:3000/docs/"] {
            let site = SiteUrl::parse(value).unwrap();
            assert_eq!(site.prefix(), "/docs");
            assert_eq!(site.authority(), "localhost:3000");
            assert_eq!(site.absolute("/"), "http://localhost:3000/docs/");
            assert_eq!(site.absolute("/a/"), "http://localhost:3000/docs/a/");
        }
    }

    #[test]
    fn detects_local_hosts() {
        for value in [
            "http://localhost:3000",
            "http://127.0.0.1",
            "http://[::1]:8080",
        ] {
            assert!(SiteUrl::parse(value).unwrap().is_local(), "{value}");
        }
        assert!(!SiteUrl::parse("https://example.com").unwrap().is_local());
    }

    #[test]
    fn rejects_urls_that_are_not_plain_site_urls() {
        for value in [
            "example.com",
            "ftp://example.com",
            "https://user:pass@example.com",
            "https://example.com/?a=1",
            "https://example.com/#top",
        ] {
            assert!(SiteUrl::parse(value).is_err(), "{value}");
        }
    }
}

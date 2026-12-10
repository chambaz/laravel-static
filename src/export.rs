//! Renders one route through the application router, without a network listener.
use crate::{ExportTarget, RenderFailure, StaticSiteConfig, paths::is_page, site::SiteUrl};
use axum::{
    body::{Body, to_bytes},
    extract::ConnectInfo,
    http::{HeaderName, Request, StatusCode, header},
    response::Response,
};
use laravel::Application;
use std::net::SocketAddr;
use tower::ServiceExt;

/// The path of the page that static hosts serve for a missing URL.
pub(crate) const NOT_FOUND_PAGE: &str = "/404.html";

/// The response of the application for one export target.
pub(crate) enum Rendered {
    /// An HTML page.
    Page(String),
    /// A file of another type, such as `feed.json`.
    File(Vec<u8>),
    /// A redirect to the location.
    Redirect(String),
}

/// Sends an anonymous `GET` request for the target and reads the response.
///
/// A page must have status 200 and the content type `text/html`, or be a redirect. Any other
/// file must have status 200. The page at `/404.html` can have status 404.
pub(crate) async fn render(
    app: &Application,
    site: &SiteUrl,
    target: &ExportTarget,
    config: &StaticSiteConfig,
) -> Result<Rendered, RenderFailure> {
    let path = target.request_path.as_str();
    let page = is_page(&target.output_path);
    let request = Request::builder()
        .method("GET")
        .uri(format!("{}{path}", site.origin()))
        .header(header::ACCEPT, if page { "text/html" } else { "*/*" })
        .header(header::HOST, site.authority())
        .extension(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 0))))
        .body(Body::empty())
        .map_err(|e| RenderFailure::Body(e.to_string()))?;
    let response = async {
        let response = app
            .clone()
            .into_router()
            .oneshot(request)
            .await
            .unwrap_or_else(|never| match never {});
        let status = response.status();
        let location = header_value(&response, header::LOCATION);
        let content_type = header_value(&response, header::CONTENT_TYPE).unwrap_or_default();
        if page
            && status.is_redirection()
            && let Some(location) = location
        {
            return Ok(Rendered::Redirect(location));
        }
        if status != StatusCode::OK && !(status == StatusCode::NOT_FOUND && path == NOT_FOUND_PAGE)
        {
            return Err(RenderFailure::Status(status));
        }
        let media_type = content_type.split(';').next().unwrap_or("").trim();
        if page && !media_type.eq_ignore_ascii_case("text/html") {
            return Err(RenderFailure::ContentType(content_type));
        }
        let body = to_bytes(response.into_body(), config.max_body)
            .await
            .map_err(|e| RenderFailure::Body(e.to_string()))?
            .into();
        if page {
            String::from_utf8(body)
                .map(Rendered::Page)
                .map_err(|_| RenderFailure::InvalidUtf8)
        } else {
            Ok(Rendered::File(body))
        }
    };
    tokio::time::timeout(config.timeout, response)
        .await
        .unwrap_or(Err(RenderFailure::Timeout(config.timeout)))
}

fn header_value(response: &Response, name: HeaderName) -> Option<String> {
    Some(response.headers().get(name)?.to_str().ok()?.to_owned())
}

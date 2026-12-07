use std::time::Duration;

use topcoat::{
    Result,
    context::Cx,
    cookie::CookieLayer,
    router::{
        Body, HeaderName, HeaderValue, Layer, LayerFuture, Next, Path, Router,
        RouterBuilderDiscoverExt, StatusCode,
        error::{internal_server_error, not_found},
        header::{
            CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, REFERRER_POLICY,
            STRICT_TRANSPORT_SECURITY, X_CONTENT_TYPE_OPTIONS, X_FRAME_OPTIONS,
        },
        response::{Response, response_headers},
        route,
    },
    session::SessionLifetime,
};

use crate::{auth, http::json_response, state::AppState};

const SESSION_LIFETIME: Duration = Duration::from_secs(60 * 60 * 24 * 30);

const CONTENT_SECURITY_POLICY_VALUE: &str = concat!(
    "default-src 'self'; ",
    "base-uri 'none'; ",
    "object-src 'none'; ",
    "frame-ancestors 'none'; ",
    "form-action 'self'; ",
    "img-src 'self' data:; ",
    "script-src 'self'; ",
    "style-src 'self'; ",
    "style-src-attr 'unsafe-inline'; ",
    "connect-src 'self'; ",
    "manifest-src 'self'"
);

pub fn router(state: AppState) -> Router {
    let secure_cookies = state.config.secure_cookies;
    Router::builder()
        .discover()
        .layer(CookieLayer::new())
        .layer(SecurityHeaders {
            hsts: secure_cookies,
        })
        .with(state)
        .with(auth::session_token_store(secure_cookies))
        .with(SessionLifetime(SESSION_LIFETIME))
        .build()
}

struct SecurityHeaders {
    hsts: bool,
}

impl Layer for SecurityHeaders {
    fn path(&self) -> Option<&Path> {
        None
    }

    fn handle<'a>(&'a self, cx: &'a Cx, body: Body, next: Next<'a>) -> LayerFuture<'a> {
        Box::pin(async move {
            let headers = response_headers(cx);
            headers.append(
                CONTENT_SECURITY_POLICY,
                HeaderValue::from_static(CONTENT_SECURITY_POLICY_VALUE),
            );
            headers.append(
                X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            );
            headers.append(X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
            headers.append(
                REFERRER_POLICY,
                HeaderValue::from_static("strict-origin-when-cross-origin"),
            );
            headers.append(
                HeaderName::from_static("permissions-policy"),
                HeaderValue::from_static("camera=(), microphone=(), geolocation=(), payment=()"),
            );
            headers.append(
                HeaderName::from_static("cross-origin-opener-policy"),
                HeaderValue::from_static("same-origin"),
            );
            if self.hsts {
                headers.append(
                    STRICT_TRANSPORT_SECURITY,
                    HeaderValue::from_static("max-age=31536000; includeSubDomains"),
                );
            }
            next.run(cx, body).await
        })
    }
}

#[route(GET "/healthz")]
async fn health(cx: &Cx) -> Result<Response> {
    let state = crate::state::state(cx);
    match sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(&state.db)
        .await
    {
        Ok(_) => json_response(StatusCode::OK, serde_json::json!({ "status": "ok" })),
        Err(error) => {
            tracing::error!(%error, "database health check failed");
            json_response(
                StatusCode::SERVICE_UNAVAILABLE,
                serde_json::json!({ "status": "unavailable" }),
            )
        }
    }
}

#[route(GET "/app.css")]
async fn app_css(cx: &Cx) -> Result<Response> {
    public_file(cx, "app.css", "text/css; charset=utf-8").await
}

#[route(GET "/favicon.svg")]
async fn favicon(cx: &Cx) -> Result<Response> {
    public_file(cx, "favicon.svg", "image/svg+xml").await
}

#[route(GET "/editor.js")]
async fn editor_js(cx: &Cx) -> Result<Response> {
    public_file(cx, "editor.js", "text/javascript; charset=utf-8").await
}

async fn public_file(cx: &Cx, name: &'static str, content_type: &'static str) -> Result<Response> {
    let path = std::path::Path::new("public").join(name);
    let bytes = match tokio::fs::read(&path).await {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            tracing::error!(path = %path.display(), "a bundled public file is missing");
            return Err(not_found().into());
        }
        Err(error) => {
            tracing::error!(path = %path.display(), %error, "could not read a public file");
            return Err(internal_server_error(error).into());
        }
    };

    let mut response = Response::new(Body::from(bytes));
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
    response.headers_mut().insert(
        CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=300"),
    );
    let _ = cx;
    Ok(response)
}

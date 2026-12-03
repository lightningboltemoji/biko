//! The embedded web build, served with strict security headers (PLAN §10.1),
//! or, when the web app is deployed elsewhere (.agents/docs/deploy.md), CORS
//! for it and nothing but the API.

use crate::state::State;
use axum::body::Body;
use axum::http::{HeaderValue, Method, Response, StatusCode, Uri, header};
use axum::response::IntoResponse;
use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::Duration;
use tower_http::cors::{AllowOrigin, CorsLayer};

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/assets.rs"));
}

static ASSETS: LazyLock<HashMap<&'static str, &'static [u8]>> =
    LazyLock::new(|| embedded::ASSETS.iter().copied().collect());

/// The embedded web build's hash (spec/reproducible-builds.md).
pub const WEB_BUILD: &str = embedded::WEB_BUILD;

fn asset(path: &str) -> Option<&'static [u8]> {
    ASSETS.get(path).copied()
}

/// A fresh nonce per page, for the style element CodeMirror injects for its
/// themes (it uses constructable stylesheets only inside shadow roots).
fn nonce() -> String {
    use rand::RngCore;
    let mut b = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut b);
    biko_core::ids::b64(&b)
}

/// The policy for the embedded web app. web/scripts/pages.mjs writes the same
/// for a separate deployment, with the API's origin in `connect-src` and inline
/// style elements allowed instead of a nonce (a static host can't make one per
/// page).
pub fn csp(nonce: &str) -> String {
    [
        "default-src 'self'".to_string(),
        "script-src 'self' 'wasm-unsafe-eval'".into(),
        format!("style-src 'self' 'nonce-{nonce}'"),
        // Style attributes only (CodeMirror sets some); style elements still
        // need the nonce, and img-src/connect-src stop CSS from sending data out.
        "style-src-attr 'unsafe-inline'".into(),
        // Decrypted attachments are shown from blob: URLs.
        "img-src 'self' blob: data:".into(),
        "media-src 'self' blob:".into(),
        "connect-src 'self'".into(),
        "worker-src 'self'".into(),
        "font-src 'self'".into(),
        "frame-src 'none'".into(),
        "object-src 'none'".into(),
        "base-uri 'none'".into(),
        "form-action 'self'".into(),
        "frame-ancestors 'none'".into(),
    ]
    .join("; ")
}

fn secure(mut res: Response<Body>, nonce: &str) -> Response<Body> {
    let h = res.headers_mut();
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_str(&csp(nonce)).unwrap());
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    h.insert("cross-origin-opener-policy", HeaderValue::from_static("same-origin"));
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    res
}

fn index(nonce: &str) -> Response<Body> {
    let Some(file) = asset("index.html") else {
        return (StatusCode::NOT_FOUND, "The web app isn't built into this server.")
            .into_response();
    };
    let html = String::from_utf8_lossy(file).replace("__CSP_NONCE__", nonce);
    let mut res = Response::new(Body::from(html));
    res.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    res
}

/// Serves a built file, or `index.html` for app routes like `/<space>/<note>`.
pub async fn serve(uri: Uri) -> Response<Body> {
    let n = nonce();
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("v1/") {
        return secure((StatusCode::NOT_FOUND, "Not found.").into_response(), &n);
    }
    let res = match asset(path).filter(|_| !path.is_empty() && path != "index.html") {
        Some(file) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            let mut res = Response::new(Body::from(file));
            let h = res.headers_mut();
            h.insert(header::CONTENT_TYPE, HeaderValue::from_str(mime.as_ref()).unwrap());
            // Vite puts content hashes in everything under assets/.
            let cache = if path.starts_with("assets/") {
                "public, max-age=31536000, immutable"
            } else {
                "no-cache"
            };
            h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
            res
        }
        None if path.contains('.') && !path.ends_with(".html") => {
            (StatusCode::NOT_FOUND, "Not found.").into_response()
        }
        None => index(&n),
    };
    secure(res, &n)
}

/// A `--web-origin` value as browsers send it in `Origin`: scheme and host
/// (and port), lowercase, no path.
pub fn parse_origin(s: &str) -> anyhow::Result<String> {
    let o = s.trim().trim_end_matches('/').to_ascii_lowercase();
    let host = o.strip_prefix("https://").or_else(|| o.strip_prefix("http://"));
    match host {
        Some(h) if !h.is_empty() && !h.contains(['/', '?', '#', '@', ' ']) => {
            HeaderValue::from_str(&o)?;
            Ok(o)
        }
        _ => anyhow::bail!(
            "--web-origin takes an origin like https://biko.example.com, without a path: {s:?}"
        ),
    }
}

/// CORS for a separately deployed web app. Sessions travel in the
/// `Authorization` header, never in cookies, so a browser holds no credential
/// another site could borrow; CORS only has to let the web app through.
pub fn cors(origins: &[String]) -> Option<CorsLayer> {
    if origins.is_empty() {
        return None;
    }
    let list = origins.iter().map(|o| HeaderValue::from_str(o).unwrap());
    Some(
        CorsLayer::new()
            .allow_origin(AllowOrigin::list(list))
            .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
            .allow_headers([header::AUTHORIZATION, header::CONTENT_TYPE])
            .max_age(Duration::from_secs(24 * 3600)),
    )
}

/// Everything but the API, when the web app lives elsewhere. This server never
/// serves a page then, so a sign-in page at its address is never genuine.
pub async fn api_only(axum::extract::State(st): axum::extract::State<State>) -> Response<Body> {
    let msg = format!(
        "Not found. This server answers bikō's API only; the web app is at {}.",
        st.cfg.web_origins.join(" or ")
    );
    let mut res = (StatusCode::NOT_FOUND, msg).into_response();
    let h = res.headers_mut();
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static("default-src 'none'"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    res
}

#[cfg(test)]
mod tests {
    use super::parse_origin;

    #[test]
    fn origins() {
        assert_eq!(parse_origin("https://Biko.Example.com/").unwrap(), "https://biko.example.com");
        assert_eq!(parse_origin("http://127.0.0.1:8098").unwrap(), "http://127.0.0.1:8098");
        for bad in [
            "biko.example.com",
            "https://",
            "https://biko.example.com/app",
            "ftp://x",
            "https://a b",
        ] {
            assert!(parse_origin(bad).is_err(), "{bad}");
        }
    }
}

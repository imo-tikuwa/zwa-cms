//! Local preview server for built sites. Started on first use and kept
//! running; each build swaps the served directory and bumps the build id so
//! open pages reload themselves.
//!
//! Like the published site, it follows `_redirects` and serves `404.html`
//! for missing pages.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::Router;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use tokio::sync::{Mutex, RwLock};
use tower::ServiceExt;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;

use crate::error::Result;

/// Called for every page or file served (not for the reload polling).
pub type Activity = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
pub struct Preview {
    server: Mutex<Option<Server>>,
    /// The viewer's light/dark and brightness as JSON, which preview pages
    /// follow (`/__zwa/appearance`, see the default theme's base.html).
    appearance: Arc<std::sync::RwLock<String>>,
    activity: Option<Activity>,
}

struct Server {
    addr: SocketAddr,
    dir: Arc<RwLock<PathBuf>>,
    build_id: Arc<AtomicU64>,
}

impl Preview {
    /// A preview that reports each page or file it serves, e.g. to keep a
    /// server that stops when idle running while someone looks at it.
    pub fn with_activity(activity: Activity) -> Self {
        Self {
            activity: Some(activity),
            ..Default::default()
        }
    }

    /// Serves `dir` (starting the server the first time) and returns the
    /// preview's URL.
    pub async fn serve(&self, dir: PathBuf) -> Result<String> {
        let mut server = self.server.lock().await;
        match server.as_ref() {
            Some(s) => {
                *s.dir.write().await = dir;
                s.build_id.fetch_add(1, Ordering::SeqCst);
            }
            None => *server = Some(start(dir, self.appearance.clone(), self.activity.clone()).await?),
        }
        Ok(format!("http://{}/", server.as_ref().unwrap().addr))
    }

    /// URL of the running preview, if any.
    pub async fn url(&self) -> Option<String> {
        self.server
            .lock()
            .await
            .as_ref()
            .map(|s| format!("http://{}/", s.addr))
    }

    pub fn set_appearance(&self, json: String) {
        *self.appearance.write().unwrap() = json;
    }
}

/// Added to every preview page: reloads it after a rebuild or when the
/// appearance changes (so custom themes get it too).
const RELOAD_SCRIPT: &str = r#"<script>
(() => {
  const poll = async (url, last) => {
    try {
      const now = await (await fetch(url, { cache: "no-store" })).text();
      if (last[0] !== null && now !== last[0]) location.reload();
      last[0] = now;
    } catch {}
  };
  const build = [null], appearance = [null];
  setInterval(() => { poll("/__zwa/build", build); poll("/__zwa/appearance", appearance); }, 500);
})();
</script>"#;

/// Puts `RELOAD_SCRIPT` into an HTML response (before `</body>`, or at the end).
async fn with_reload_script(res: Response) -> Response {
    let is_html = res
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("text/html"));
    if !is_html {
        return res;
    }
    let (mut parts, body) = res.into_parts();
    let Ok(bytes) = axum::body::to_bytes(body, usize::MAX).await else {
        return Response::from_parts(parts, axum::body::Body::empty());
    };
    let html = String::from_utf8_lossy(&bytes);
    let html = match html.rfind("</body>") {
        Some(i) => format!("{}{RELOAD_SCRIPT}{}", &html[..i], &html[i..]),
        None => format!("{html}{RELOAD_SCRIPT}"),
    };
    parts.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(parts, axum::body::Body::from(html))
}

/// The rule in `_redirects` for `path`: target and status. Rules are
/// `from to [status]`, one per line, matched on the path only, as Workers
/// Static Assets does for the rules the build writes.
fn find_redirect(rules: &str, path: &str) -> Option<(String, StatusCode)> {
    rules.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let from = parts.next().filter(|f| !f.starts_with('#'))?;
        let to = parts.next()?;
        if from != path {
            return None;
        }
        let status = parts
            .next()
            .and_then(|s| s.parse::<u16>().ok())
            .and_then(|s| StatusCode::from_u16(s).ok())
            .filter(StatusCode::is_redirection)
            .unwrap_or(StatusCode::FOUND);
        Some((to.to_string(), status))
    })
}

fn redirect(dir: &Path, path: &str) -> Option<Response> {
    let rules = std::fs::read_to_string(dir.join("_redirects")).ok()?;
    let (to, status) = find_redirect(&rules, path)?;
    let location = HeaderValue::from_str(&to).ok()?;
    Some((status, [(header::LOCATION, location)]).into_response())
}

/// Files without an extension (`_redirects`, `_headers`) are text; shown in
/// the browser rather than downloaded.
fn text_if_no_extension(path: &str, res: &mut Response) {
    let name = path.rsplit('/').next().unwrap_or(path);
    let binary = res
        .headers()
        .get(header::CONTENT_TYPE)
        .is_some_and(|v| v == "application/octet-stream");
    if !name.is_empty() && !name.contains('.') && binary {
        res.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; charset=utf-8"),
        );
    }
}

/// Whether the request was made to this server by its own address. A page
/// elsewhere can point its host name at 127.0.0.1 (DNS rebinding) and would
/// then be allowed to read the drafts; its requests carry its own name.
fn is_own_host(host: Option<&HeaderValue>, port: u16) -> bool {
    let host = host.and_then(|h| h.to_str().ok()).unwrap_or_default();
    host.rsplit_once(':')
        .is_some_and(|(name, p)| p == port.to_string() && (name == "127.0.0.1" || name.eq_ignore_ascii_case("localhost")))
}

async fn start(
    dir: PathBuf,
    appearance: Arc<std::sync::RwLock<String>>,
    activity: Option<Activity>,
) -> Result<Server> {
    let dir = Arc::new(RwLock::new(dir));
    let build_id = Arc::new(AtomicU64::new(1));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;

    let id = build_id.clone();
    let serve_dir = dir.clone();
    let app = Router::new()
        .route(
            "/__zwa/build",
            get(move || async move { id.load(Ordering::SeqCst).to_string() }),
        )
        .route(
            "/__zwa/appearance",
            get(move || async move {
                let json = appearance.read().unwrap().clone();
                (
                    [
                        (header::CONTENT_TYPE, "application/json"),
                        (header::CACHE_CONTROL, "no-store"),
                    ],
                    if json.is_empty() { "{}".to_string() } else { json },
                )
            }),
        )
        .fallback(move |req: axum::extract::Request| {
            let dir = serve_dir.clone();
            if let Some(f) = &activity {
                f();
            }
            async move {
                let dir = dir.read().await.clone();
                let path = req.uri().path().to_string();
                if let Some(res) = redirect(&dir, &path) {
                    return res;
                }
                let res = match ServeDir::new(&dir)
                    .not_found_service(ServeFile::new(dir.join("404.html")))
                    .oneshot(req)
                    .await
                {
                    Ok(res) => res,
                    Err(never) => match never {},
                };
                let mut res = res.map(axum::body::Body::new);
                text_if_no_extension(&path, &mut res);
                with_reload_script(res).await
            }
        })
        // Pages, CSS and JS change with every rebuild; never reuse an old copy.
        .layer(SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ))
        .layer(axum::middleware::from_fn(
            move |req: axum::extract::Request, next: axum::middleware::Next| async move {
                if is_own_host(req.headers().get(header::HOST), addr.port()) {
                    next.run(req).await
                } else {
                    (StatusCode::FORBIDDEN, "127.0.0.1 で開いてください").into_response()
                }
            },
        ));
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app).await {
            log::error!("preview server stopped: {e}");
        }
    });
    Ok(Server {
        addr,
        dir,
        build_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: &str = "/old/kyoto/ /posts/kyoto-autumn/ 301\n# note\n/a/ https://example.com/ 302\n/b/ /c/\n";

    #[test]
    fn redirects() {
        assert_eq!(
            find_redirect(RULES, "/old/kyoto/"),
            Some(("/posts/kyoto-autumn/".into(), StatusCode::MOVED_PERMANENTLY))
        );
        assert_eq!(
            find_redirect(RULES, "/a/"),
            Some(("https://example.com/".into(), StatusCode::FOUND))
        );
        assert_eq!(find_redirect(RULES, "/b/").map(|r| r.1), Some(StatusCode::FOUND));
        assert_eq!(find_redirect(RULES, "/old/kyoto"), None);
        assert_eq!(find_redirect(RULES, "#"), None);
    }

    #[test]
    fn only_its_own_address() {
        let ok = |h: &str| is_own_host(Some(&HeaderValue::from_str(h).unwrap()), 4100);
        assert!(ok("127.0.0.1:4100") && ok("localhost:4100"));
        for bad in ["attacker.example", "attacker.example:4100", "127.0.0.1", "127.0.0.1:4101", "127.0.0.1.attacker.example:4100"] {
            assert!(!ok(bad), "{bad}");
        }
        assert!(!is_own_host(None, 4100));
    }

    #[test]
    fn extensionless_files_are_text() {
        let mut res = ([(header::CONTENT_TYPE, "application/octet-stream")], "x").into_response();
        text_if_no_extension("/_redirects", &mut res);
        assert_eq!(res.headers()[header::CONTENT_TYPE], "text/plain; charset=utf-8");

        let mut res = ([(header::CONTENT_TYPE, "application/octet-stream")], "x").into_response();
        text_if_no_extension("/media/file.bin", &mut res);
        assert_eq!(res.headers()[header::CONTENT_TYPE], "application/octet-stream");
    }
}

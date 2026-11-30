//! The server inside the Mac app (decisions/embedded.md): the same state,
//! router and WebSocket loop as `biko-server serve`, reached without a socket.
//! An HTTP request goes straight to the router as a tower service, so routing,
//! auth, error codes and body limits are the server's own. The WebSocket is a
//! pair of in-memory channels into the same hub, carrying the same postcard
//! frames, so the engine can't tell the difference.
//!
//! The data folder is an ordinary biko-server data folder: copy it to a
//! machine, run `biko-server serve --data` there, and every account, session
//! and sequence number stays valid.

use crate::hub::Out;
use crate::ratelimit::Limits;
use crate::state::{ApiError, Config, State};
use crate::ws::Incoming;
use axum::Router;
use axum::body::Body;
use axum::http::{Request, header};
use biko_core::engine::{HttpBody, Method};
use futures_util::Stream;
use std::fs::{File, TryLockError};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tokio::runtime::{Handle, Runtime};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tower::ServiceExt;

/// How long `shutdown` waits for connections to finish what they were sent.
const DRAIN: Duration = Duration::from_secs(3);

#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    /// Another process (or another `Embedded` in this one) has the folder.
    #[error("another copy of bikō is using {}", .0.display())]
    Locked(PathBuf),
    #[error(transparent)]
    Failed(#[from] anyhow::Error),
}

/// What the client's end of a connection receives.
#[derive(Debug)]
pub enum Event {
    /// A postcard `ServerMsg`.
    Frame(Vec<u8>),
    /// The server closed the connection with this code (4001: the session
    /// ended). The channel ends after it.
    Close(u16),
}

/// The client's end of an in-memory connection. Dropping `tx` closes it, as a
/// client closing its socket would; `rx` ends once the server has closed it.
pub struct Connection {
    pub tx: mpsc::UnboundedSender<Vec<u8>>,
    pub rx: mpsc::UnboundedReceiver<Event>,
}

/// A biko-server running in this process, on a runtime of its own.
///
/// Every method runs on any executor (Swift's, through UniFFI, or another
/// tokio runtime): work is spawned onto the server's runtime and its handle
/// awaited. Dropping it without [`Embedded::shutdown`] stops it as a crash
/// would, which is safe: the engine's outbox sends again.
pub struct Embedded {
    rt: Option<Runtime>,
    handle: Handle,
    st: State,
    app: Router,
    closing: watch::Sender<bool>,
    conns: Mutex<Vec<JoinHandle<()>>>,
    /// Held for as long as this value lives: one process per folder.
    _lock: File,
}

impl Embedded {
    /// Opens (or creates) a data folder. Signup is open, there's no quota,
    /// rate limits are relaxed and sessions never expire: the only client is
    /// the app that hosts it.
    pub async fn open(dir: impl AsRef<Path>) -> Result<Embedded, OpenError> {
        let dir = dir.as_ref().to_path_buf();
        std::fs::create_dir_all(&dir).map_err(anyhow::Error::from)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("server.lock"))
            .map_err(anyhow::Error::from)?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(OpenError::Locked(dir)),
            Err(TryLockError::Error(e)) => return Err(anyhow::Error::from(e).into()),
        }
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("biko-server")
            .enable_all()
            .build()
            .map_err(anyhow::Error::from)?;
        let cfg = Config {
            data: dir,
            open_signup: true,
            default_quota: None,
            trust_proxy: false,
            web_origins: Vec::new(),
            expire_sessions: false,
        };
        let st = match rt.spawn(crate::build_state(cfg, Limits::relaxed())).await {
            Ok(Ok(st)) => st,
            other => {
                // Dropping a runtime on an async executor panics; this doesn't.
                rt.shutdown_background();
                return Err(match other {
                    Ok(Err(e)) => e.into(),
                    Err(e) => anyhow::Error::from(e).into(),
                    Ok(Ok(_)) => unreachable!(),
                });
            }
        };
        rt.spawn(crate::cleanup(st.clone()));
        let app = crate::api().fallback(not_found).with_state(st.clone());
        Ok(Embedded {
            handle: rt.handle().clone(),
            rt: Some(rt),
            st,
            app,
            closing: watch::channel(false).0,
            conns: Mutex::new(Vec::new()),
            _lock: lock,
        })
    }

    /// The data folder.
    pub fn data(&self) -> &Path {
        &self.st.cfg.data
    }

    /// The server's runtime, for a host's own glue (forwarding a
    /// connection's frames to callbacks, say).
    pub fn handle(&self) -> &Handle {
        &self.handle
    }

    /// One API request, answered as if it had come over the network. `None`
    /// if the server stopped before answering, as a dropped connection would.
    /// The request starts now; the future only waits for its answer.
    pub fn request(
        &self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: HttpBody,
    ) -> impl Future<Output = Option<(u16, Vec<u8>)>> + Send + use<> {
        let method = match method {
            Method::Get => axum::http::Method::GET,
            Method::Post => axum::http::Method::POST,
            Method::Put => axum::http::Method::PUT,
            Method::Delete => axum::http::Method::DELETE,
        };
        let mut req = Request::builder().method(method).uri(path);
        if let Some(t) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        let req = match body {
            HttpBody::Empty => req.body(Body::empty()),
            HttpBody::Json(j) => {
                req.header(header::CONTENT_TYPE, "application/json").body(j.into())
            }
            HttpBody::Bytes(b) => {
                req.header(header::CONTENT_TYPE, "application/octet-stream").body(b.into())
            }
        };
        let app = self.app.clone();
        let task = self.handle.spawn(async move {
            let res = app.oneshot(req.ok()?).await.ok()?;
            let status = res.status().as_u16();
            let body = axum::body::to_bytes(res.into_body(), usize::MAX).await.ok()?;
            Some((status, body.to_vec()))
        });
        async move { task.await.ok().flatten() }
    }

    /// Opens a connection into the hub. The server's side runs the same loop
    /// as a WebSocket ([`crate::ws::serve`]): Hello and its token first.
    pub fn connect(&self) -> Connection {
        let (tx, from_client) = mpsc::unbounded_channel::<Vec<u8>>();
        let (to_client, rx) = mpsc::unbounded_channel::<Event>();
        let incoming = draining(from_client, self.closing.subscribe());
        let outgoing = futures_util::sink::unfold(to_client, |tx, out: Out| async move {
            let ev = match out {
                Out::Msg(m) => Event::Frame(m.encode()),
                Out::Close(code) => Event::Close(code),
            };
            tx.send(ev).map(|()| tx)
        });
        let task = self.handle.spawn(crate::ws::serve(self.st.clone(), incoming, outgoing));
        let mut conns = self.conns.lock().unwrap();
        conns.retain(|c| !c.is_finished());
        conns.push(task);
        Connection { tx, rx }
    }

    /// Copies the data folder to `dest`, a new folder, as `biko-server
    /// backup` does: a consistent copy any biko-server can serve.
    pub fn backup(&self, dest: &Path) -> impl Future<Output = anyhow::Result<()>> + Send + use<> {
        let (st, dest) = (self.st.clone(), dest.to_path_buf());
        let task = self
            .handle
            .spawn(async move { crate::admin::backup_from(&st.db, &st.cfg.data, &dest).await });
        async move { task.await? }
    }

    /// Stops cleanly: each connection handles the frames it was already sent,
    /// then the pool closes, which checkpoints the WAL, and the folder is
    /// unlocked. Tidiness rather than durability: whatever doesn't make it is
    /// still in the engine's outbox.
    pub async fn shutdown(self) {
        self.closing.send_replace(true);
        let conns = std::mem::take(&mut *self.conns.lock().unwrap());
        let st = self.st.clone();
        let task = self.handle.spawn(async move {
            let _ = tokio::time::timeout(DRAIN, futures_util::future::join_all(conns)).await;
            let _w = st.write.lock().await;
            st.db.close().await;
        });
        let _ = task.await;
    }
}

impl Drop for Embedded {
    fn drop(&mut self) {
        if let Some(rt) = self.rt.take() {
            rt.shutdown_background();
        }
    }
}

async fn not_found() -> ApiError {
    ApiError::not_found()
}

/// A client's frames until it closes. Once the server starts shutting down,
/// it takes no more but still yields those already sent.
fn draining(
    rx: mpsc::UnboundedReceiver<Vec<u8>>,
    closing: watch::Receiver<bool>,
) -> impl Stream<Item = Incoming> + Send {
    futures_util::stream::unfold((rx, closing), |(mut rx, mut closing)| async move {
        if !*closing.borrow_and_update() {
            tokio::select! {
                f = rx.recv() => return f.map(|f| (Incoming::Binary(f.into()), (rx, closing))),
                _ = closing.changed() => {}
            }
        }
        rx.close();
        rx.recv().await.map(|f| (Incoming::Binary(f.into()), (rx, closing)))
    })
}

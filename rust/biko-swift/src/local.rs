use crate::{R, fail};
use biko_core::engine::{HttpBody, Method};
use biko_server::embedded::{Embedded, Event, OpenError};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc::UnboundedSender;

#[derive(Debug, uniffi::Record)]
pub struct HttpAnswer {
    pub status: u16,
    pub body: Vec<u8>,
}

/// Called in order on a server thread: hop to one FIFO (the main queue) before
/// handing frames to the engine, or they can arrive out of order.
#[uniffi::export(callback_interface)]
pub trait SocketListener: Send + Sync {
    fn frame(&self, bytes: Vec<u8>);
    /// The last call for a connection; `code` is the server's close code, if it
    /// sent one.
    fn closed(&self, code: Option<u16>);
}

#[derive(uniffi::Object)]
pub struct LocalSocket {
    tx: Mutex<Option<UnboundedSender<Vec<u8>>>>,
}

#[uniffi::export]
impl LocalSocket {
    pub fn send(&self, frame: Vec<u8>) {
        if let Some(tx) = &*self.tx.lock().unwrap() {
            let _ = tx.send(frame);
        }
    }

    /// The listener hears `closed` once the server has finished with it.
    pub fn close(&self) {
        self.tx.lock().unwrap().take();
    }
}

#[derive(uniffi::Object)]
pub struct LocalServer {
    inner: Mutex<Option<Embedded>>,
}

impl LocalServer {
    fn with<T>(&self, f: impl FnOnce(&Embedded) -> T) -> R<T> {
        self.inner.lock().unwrap().as_ref().map(f).ok_or_else(|| fail("The local server stopped."))
    }
}

#[uniffi::export]
impl LocalServer {
    #[uniffi::constructor]
    pub async fn open(data_dir: String) -> R<Arc<Self>> {
        let e = Embedded::open(&data_dir).await.map_err(|e| match e {
            OpenError::Locked(_) => fail("Another copy of bikō has this Mac's notes open."),
            OpenError::Failed(e) => fail(format!("Couldn't open this Mac's notes: {e:#}")),
        })?;
        Ok(Arc::new(LocalServer { inner: Mutex::new(Some(e)) }))
    }

    /// An error means no answer came: report it as the engine's `http_failed`.
    pub async fn request(
        &self,
        method: String,
        path: String,
        token: Option<String>,
        json: Option<String>,
        bytes: Option<Vec<u8>>,
    ) -> R<HttpAnswer> {
        let method = match method.as_str() {
            "GET" => Method::Get,
            "POST" => Method::Post,
            "PUT" => Method::Put,
            "DELETE" => Method::Delete,
            other => return Err(fail(format!("unknown method {other}"))),
        };
        let body = match (json, bytes) {
            (Some(j), _) => HttpBody::Json(j),
            (None, Some(b)) => HttpBody::Bytes(b),
            (None, None) => HttpBody::Empty,
        };
        let answer = self.with(|e| e.request(method, &path, token.as_deref(), body))?;
        let (status, body) = answer.await.ok_or_else(|| fail("The local server stopped."))?;
        Ok(HttpAnswer { status, body })
    }

    pub fn connect(&self, listener: Box<dyn SocketListener>) -> R<Arc<LocalSocket>> {
        let (conn, handle) = self.with(|e| (e.connect(), e.handle().clone()))?;
        let mut rx = conn.rx;
        handle.spawn(async move {
            let mut code = None;
            while let Some(ev) = rx.recv().await {
                match ev {
                    Event::Frame(f) => listener.frame(f),
                    Event::Close(c) => code = Some(c),
                }
            }
            listener.closed(code);
        });
        Ok(Arc::new(LocalSocket { tx: Mutex::new(Some(conn.tx)) }))
    }

    pub async fn backup(&self, dest: String) -> R<()> {
        let task = self.with(|e| e.backup(std::path::Path::new(&dest)))?;
        task.await.map_err(|e| fail(format!("{e:#}")))
    }

    /// Later calls fail as if the server were unreachable.
    pub async fn shutdown(&self) {
        let e = self.inner.lock().unwrap().take();
        if let Some(e) = e {
            e.shutdown().await;
        }
    }
}

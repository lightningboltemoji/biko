//! A native host for the sans-IO engine, and a killable server: on a port, or
//! in process the way the Mac app hosts it (decisions/embedded.md).
#![allow(dead_code)]

use biko_core::engine::{
    AuthState, Config, Effect, Engine, Event, HttpBody, Method, OpId, OpResult, run_compute,
};
use biko_core::ids::{LogId, SpaceId};
use biko_server::embedded::{self, Embedded};
use futures_util::{SinkExt, StreamExt};
use std::collections::BTreeMap;
use std::future::IntoFuture;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

// ------------------------------------------------------------ server

/// How devices reach the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// HTTP and a WebSocket on a port, as every client does today.
    Network,
    /// In this process, without a socket, as the Mac app hosts it.
    InProcess,
}

/// The in-process server, while it runs. Devices look it up for each request,
/// so killing it (taking it out) is like a crash for them.
pub type Local = Arc<Mutex<Option<Embedded>>>;

pub struct TestServer {
    pub dir: tempfile::TempDir,
    pub port: u16,
    pub kind: Kind,
    running: Option<(std::thread::JoinHandle<()>, std::sync::mpsc::Sender<()>)>,
    pub local: Local,
    pub open_signup: bool,
    pub quota: Option<u64>,
    pub web_origins: Vec<String>,
}

/// Runs a future on a fresh runtime on its own thread, so a synchronous
/// helper can call async code from inside a test's runtime.
pub fn block_on_thread<T: Send + 'static>(
    f: impl std::future::Future<Output = T> + Send + 'static,
) -> T {
    std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(f)
    })
    .join()
    .unwrap()
}

impl TestServer {
    pub fn new(open_signup: bool) -> TestServer {
        TestServer::with_quota(open_signup, None)
    }

    /// An open-signup server of either kind.
    pub fn of(kind: Kind) -> TestServer {
        match kind {
            Kind::Network => TestServer::new(true),
            Kind::InProcess => TestServer::in_process(),
        }
    }

    /// The server inside the Mac app: open signup, no quota, sessions that
    /// never expire.
    pub fn in_process() -> TestServer {
        let mut s = TestServer {
            dir: tempfile::tempdir().unwrap(),
            port: 0,
            kind: Kind::InProcess,
            running: None,
            local: Arc::new(Mutex::new(None)),
            open_signup: true,
            quota: None,
            web_origins: Vec::new(),
        };
        s.start();
        s
    }

    pub fn with_quota(open_signup: bool, quota: Option<u64>) -> TestServer {
        TestServer::with_config(open_signup, quota, Vec::new())
    }

    /// A server for a web app deployed elsewhere (`--web-origin`).
    pub fn api_only(web_origin: &str) -> TestServer {
        TestServer::with_config(false, None, vec![web_origin.to_string()])
    }

    fn with_config(open_signup: bool, quota: Option<u64>, web_origins: Vec<String>) -> TestServer {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let mut s = TestServer {
            dir: tempfile::tempdir().unwrap(),
            port,
            kind: Kind::Network,
            running: None,
            local: Arc::new(Mutex::new(None)),
            open_signup,
            quota,
            web_origins,
        };
        s.start();
        s
    }

    pub fn data(&self) -> PathBuf {
        self.dir.path().to_path_buf()
    }

    pub fn base(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    /// Runs the server on a thread with its own runtime, or opens the folder
    /// in process.
    pub fn start(&mut self) {
        if self.kind == Kind::InProcess {
            let data = self.data();
            let e = block_on_thread(async move { Embedded::open(&data).await.unwrap() });
            *self.local.lock().unwrap() = Some(e);
            return;
        }
        let cfg = biko_server::state::Config {
            data: self.data(),
            open_signup: self.open_signup,
            default_quota: self.quota,
            trust_proxy: false,
            web_origins: self.web_origins.clone(),
            expire_sessions: true,
        };
        let port = self.port;
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (stop_tx, stop_rx) = std::sync::mpsc::channel::<()>();
        let handle = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap();
            let (stop_async_tx, stop_async_rx) = tokio::sync::oneshot::channel::<()>();
            std::thread::spawn(move || {
                let _ = stop_rx.recv();
                let _ = stop_async_tx.send(());
            });
            rt.block_on(async move {
                let st = biko_server::build_state(cfg, biko_server::ratelimit::Limits::relaxed())
                    .await
                    .unwrap();
                let listener = loop {
                    match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
                        Ok(l) => break l,
                        Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
                    }
                };
                ready_tx.send(()).unwrap();
                let serve = axum::serve(
                    listener,
                    biko_server::router(st)
                        .into_make_service_with_connect_info::<std::net::SocketAddr>(),
                );
                tokio::select! {
                    _ = serve.into_future() => {}
                    _ = stop_async_rx => {}
                }
            });
            // Drops every connection task mid-flight, like a crash.
            rt.shutdown_timeout(Duration::from_millis(100));
        });
        ready_rx.recv_timeout(Duration::from_secs(10)).expect("server started");
        self.running = Some((handle, stop_tx));
    }

    /// Stops the server abruptly, as a crash would.
    pub fn kill(&mut self) {
        // In process: dropped without a shutdown, its tasks stop mid-flight.
        drop(self.local.lock().unwrap().take());
        if let Some((handle, stop)) = self.running.take() {
            let _ = stop.send(());
            let _ = handle.join();
        }
    }

    pub fn restart(&mut self) {
        self.kill();
        self.start();
    }

    /// Stops the in-process server cleanly, as the Mac app does when it quits.
    pub async fn shutdown(&mut self) {
        let e = self.local.lock().unwrap().take();
        if let Some(e) = e {
            e.shutdown().await;
        }
    }

    /// A GET with a token, outside any engine: its status.
    pub async fn get_status(&self, path: &str, token: &str) -> u16 {
        match self.kind {
            Kind::Network => reqwest::Client::new()
                .get(format!("http://{}{path}", self.base()))
                .bearer_auth(token)
                .send()
                .await
                .unwrap()
                .status()
                .as_u16(),
            Kind::InProcess => {
                let answer = self.local.lock().unwrap().as_ref().unwrap().request(
                    Method::Get,
                    path,
                    Some(token),
                    HttpBody::Empty,
                );
                answer.await.unwrap().0
            }
        }
    }

    pub fn invite(&self, uses: u32) -> String {
        let data = self.data();
        std::thread::spawn(move || {
            tokio::runtime::Runtime::new()
                .unwrap()
                .block_on(biko_server::admin::invite(&data, uses, None))
                .unwrap()
        })
        .join()
        .unwrap()
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.kill();
    }
}

// ------------------------------------------------------------ device

enum Incoming {
    Frame(Vec<u8>),
    Closed(Option<u16>),
}

type WsSink = futures_util::stream::SplitSink<
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    Message,
>;

/// A device's open socket: a WebSocket, or an in-memory connection.
enum Sink {
    Ws(WsSink),
    Local(mpsc::UnboundedSender<Vec<u8>>),
}

/// Where a device's requests go.
#[derive(Clone)]
enum Remote {
    Network(String),
    InProcess(Local),
}

/// A finished request: its ID and (status, body), or `None` if it failed.
type HttpDone = (u32, Option<(u16, Vec<u8>)>);

/// One device: an engine, its storage, and its network.
pub struct Device {
    pub name: String,
    pub engine: Engine,
    pub storage: BTreeMap<String, Vec<u8>>,
    pub clock: Arc<AtomicI64>,
    remote: Remote,
    pub online: bool,
    pub events: Vec<Event>,
    pub persisted: Option<(biko_core::ids::AccountId, String, String, Vec<u8>)>,
    http: reqwest::Client,
    sink: Option<Sink>,
    rx: Option<mpsc::UnboundedReceiver<Incoming>>,
    next_op: OpId,
    /// HTTP runs concurrently, like a browser's fetch: answers arrive in
    /// whatever order the network delivers them.
    http_tx: mpsc::UnboundedSender<HttpDone>,
    http_rx: mpsc::UnboundedReceiver<HttpDone>,
    inflight: usize,
    rng: u64,
}

pub fn wall_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}

impl Device {
    pub fn new(name: &str, server: &TestServer) -> Device {
        Device::with_storage(name, server, BTreeMap::new())
    }

    pub fn with_storage(
        name: &str,
        server: &TestServer,
        storage: BTreeMap<String, Vec<u8>>,
    ) -> Device {
        let clock = Arc::new(AtomicI64::new(wall_ms()));
        let c = clock.clone();
        let engine = Engine::new(
            Config { device_label: format!("{name} test device"), ..Config::default() },
            Box::new(move || c.load(Ordering::SeqCst)),
        );
        let (http_tx, http_rx) = mpsc::unbounded_channel();
        let seed = name.bytes().fold(0x9e37_79b9_7f4a_7c15u64, |h, b| h.rotate_left(5) ^ b as u64);
        Device {
            http_tx,
            http_rx,
            inflight: 0,
            rng: seed | 1,
            name: name.into(),
            engine,
            storage,
            clock,
            remote: match server.kind {
                Kind::Network => Remote::Network(server.base()),
                Kind::InProcess => Remote::InProcess(server.local.clone()),
            },
            online: true,
            events: Vec::new(),
            persisted: None,
            http: reqwest::Client::new(),
            sink: None,
            rx: None,
            next_op: 1000,
        }
    }

    pub fn now(&self) -> i64 {
        self.clock.load(Ordering::SeqCst)
    }

    pub fn advance(&self, ms: i64) {
        self.clock.fetch_add(ms, Ordering::SeqCst);
    }

    pub fn op(&mut self) -> OpId {
        self.next_op += 1;
        self.next_op
    }

    pub fn go_offline(&mut self) {
        self.online = false;
        self.sink = None;
        self.rx = None;
        self.engine.ws_closed();
    }

    pub fn go_online(&mut self) {
        self.online = true;
    }

    /// Requests still on the wire.
    pub fn inflight(&self) -> usize {
        self.inflight
    }

    fn jitter(&mut self) -> u64 {
        // xorshift: a few ms of varying latency so answers reorder.
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        self.rng % 12
    }

    /// Performs queued effects once. Returns whether anything happened.
    pub async fn step(&mut self) -> bool {
        let mut worked = false;
        let fx = self.engine.take_effects();
        for e in fx {
            worked = true;
            self.perform(e).await;
        }
        // Frames from the socket.
        let mut frames = Vec::new();
        let mut closed = None;
        if let Some(rx) = &mut self.rx {
            while let Ok(m) = rx.try_recv() {
                match m {
                    Incoming::Frame(f) => frames.push(f),
                    Incoming::Closed(code) => closed = Some(code),
                }
            }
        }
        for f in frames {
            worked = true;
            self.engine.ws_message(&f);
        }
        while let Ok((id, r)) = self.http_rx.try_recv() {
            worked = true;
            self.inflight -= 1;
            match r {
                Some((status, body)) => self.engine.http_response(id, status, body),
                None => self.engine.http_failed(id),
            }
        }
        if let Some(code) = closed {
            worked = true;
            self.sink = None;
            self.rx = None;
            match code {
                Some(c) => self.engine.ws_closed_code(c),
                None => self.engine.ws_closed(),
            }
        }
        if let Some(t) = self.engine.next_wakeup()
            && t <= self.now()
        {
            self.engine.tick();
        }
        worked
    }

    async fn perform(&mut self, e: Effect) {
        match e {
            Effect::Http(req) => {
                if !self.online {
                    return self.engine.http_failed(req.id);
                }
                if std::env::var("BIKO_TEST_TRACE").is_ok() {
                    eprintln!("[{}] {:?} {}", self.name, req.method, req.path);
                }
                let tx = self.http_tx.clone();
                let delay = self.jitter();
                let id = req.id;
                self.inflight += 1;
                match &self.remote {
                    Remote::Network(base) => {
                        let url = format!("http://{base}{}", req.path);
                        let mut b = match req.method {
                            Method::Get => self.http.get(&url),
                            Method::Post => self.http.post(&url),
                            Method::Put => self.http.put(&url),
                            Method::Delete => self.http.delete(&url),
                        };
                        if let Some(t) = &req.token {
                            b = b.bearer_auth(t);
                        }
                        b = match req.body {
                            HttpBody::Empty => b,
                            HttpBody::Json(j) => {
                                b.header("content-type", "application/json").body(j)
                            }
                            HttpBody::Bytes(v) => {
                                b.header("content-type", "application/octet-stream").body(v)
                            }
                        };
                        tokio::spawn(async move {
                            tokio::time::sleep(Duration::from_millis(delay)).await;
                            let r = match b.timeout(Duration::from_secs(10)).send().await {
                                Ok(r) => {
                                    let status = r.status().as_u16();
                                    let body =
                                        r.bytes().await.map(|b| b.to_vec()).unwrap_or_default();
                                    Some((status, body))
                                }
                                Err(_) => None,
                            };
                            let _ = tx.send((id, r));
                        });
                    }
                    Remote::InProcess(local) => {
                        let local = local.clone();
                        tokio::spawn(async move {
                            tokio::time::sleep(Duration::from_millis(delay)).await;
                            // A server that's down refuses, as a closed port would.
                            let answer = local.lock().unwrap().as_ref().map(|e| {
                                e.request(req.method, &req.path, req.token.as_deref(), req.body)
                            });
                            let r = match answer {
                                Some(a) => a.await,
                                None => None,
                            };
                            let _ = tx.send((id, r));
                        });
                    }
                }
            }
            Effect::WsOpen => {
                if !self.online {
                    return self.engine.ws_closed();
                }
                let (tx, rx) = mpsc::unbounded_channel();
                let sink = match &self.remote {
                    Remote::Network(base) => {
                        let url = format!("ws://{base}/v1/ws");
                        match tokio_tungstenite::connect_async(url).await {
                            Ok((ws, _)) => {
                                let (sink, mut stream) = ws.split();
                                tokio::spawn(async move {
                                    let mut code = None;
                                    while let Some(m) = stream.next().await {
                                        match m {
                                            Ok(Message::Binary(b)) => {
                                                let _ = tx.send(Incoming::Frame(b.to_vec()));
                                            }
                                            Ok(Message::Close(f)) => {
                                                code = f.map(|f| u16::from(f.code));
                                                break;
                                            }
                                            Err(_) => break,
                                            _ => {}
                                        }
                                    }
                                    let _ = tx.send(Incoming::Closed(code));
                                });
                                Some(Sink::Ws(sink))
                            }
                            Err(_) => None,
                        }
                    }
                    Remote::InProcess(local) => {
                        let conn = local.lock().unwrap().as_ref().map(Embedded::connect);
                        conn.map(|mut conn| {
                            tokio::spawn(async move {
                                let mut code = None;
                                while let Some(ev) = conn.rx.recv().await {
                                    match ev {
                                        embedded::Event::Frame(f) => {
                                            let _ = tx.send(Incoming::Frame(f));
                                        }
                                        embedded::Event::Close(c) => code = Some(c),
                                    }
                                }
                                let _ = tx.send(Incoming::Closed(code));
                            });
                            Sink::Local(conn.tx)
                        })
                    }
                };
                match sink {
                    Some(sink) => {
                        self.sink = Some(sink);
                        self.rx = Some(rx);
                        self.engine.ws_opened();
                    }
                    None => self.engine.ws_closed(),
                }
            }
            Effect::WsSend(f) => {
                let sent = match &mut self.sink {
                    Some(Sink::Ws(s)) => s.send(Message::Binary(f.into())).await.is_ok(),
                    Some(Sink::Local(tx)) => tx.send(f).is_ok(),
                    None => true,
                };
                if !sent {
                    self.sink = None;
                    self.rx = None;
                    self.engine.ws_closed();
                }
            }
            Effect::WsClose => {
                if let Some(Sink::Ws(mut s)) = self.sink.take() {
                    let _ = s.close().await;
                }
                self.rx = None;
            }
            Effect::Compute { id, job } => {
                let r = run_compute(&job);
                self.engine.computed(id, r);
            }
            Effect::Store { key, value } => {
                self.storage.insert(key, value);
            }
            Effect::Remove { key } => {
                self.storage.remove(&key);
            }
            Effect::RemovePrefix { prefix } => {
                self.storage.retain(|k, _| !k.starts_with(&prefix));
            }
            Effect::LoadAll { prefix } => {
                let recs = self
                    .storage
                    .iter()
                    .filter(|(k, _)| k.starts_with(&prefix))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                self.engine.records_loaded(recs);
            }
            Effect::Load { id, key } => {
                let v = self.storage.get(&key).cloned();
                self.engine.loaded(id, v);
            }
            Effect::Event(ev) => {
                if let Event::PersistSession { account_id, username, token, account_key } = &ev {
                    self.persisted =
                        Some((*account_id, username.clone(), token.clone(), account_key.clone()));
                }
                if let Event::ForgetSession = &ev {
                    self.persisted = None;
                }
                self.events.push(ev);
            }
        }
    }

    pub fn op_result(&self, op: OpId) -> Option<OpResult> {
        self.events.iter().find_map(|e| match e {
            Event::OpDone { op: o, result } if *o == op => Some(result.clone()),
            _ => None,
        })
    }

    pub fn unlocked(&self) -> bool {
        self.engine.is_unlocked()
    }

    pub fn auth(&self) -> Option<AuthState> {
        self.events.iter().rev().find_map(|e| match e {
            Event::Auth(a) => Some(a.clone()),
            _ => None,
        })
    }

    pub fn first_space(&self) -> SpaceId {
        self.engine.spaces().first().expect("a space").id
    }

    pub fn type_text(&mut self, space: &SpaceId, note: &LogId, at: usize, s: &str) {
        self.engine
            .apply_local(space, note, &[biko_core::doc::text::TextChange::insert(at, s)])
            .unwrap();
    }

    pub fn text(&self, space: &SpaceId, note: &LogId) -> String {
        self.engine.note_text(space, note).unwrap_or_default()
    }

    pub fn pending(&self) -> usize {
        self.engine.sync_status().pending
    }
}

/// Runs devices until nothing moves for a while (or `max_rounds` passes).
/// Each round lets real network traffic arrive and moves the fake clocks on.
pub async fn settle(devices: &mut [&mut Device]) {
    settle_for(devices, 3000).await
}

pub async fn settle_for(devices: &mut [&mut Device], max_rounds: usize) {
    let mut quiet = 0;
    for _ in 0..max_rounds {
        let mut worked = false;
        for d in devices.iter_mut() {
            while d.step().await {
                worked = true;
            }
        }
        let busy = devices.iter().any(|d| {
            let st = d.engine.sync_status();
            d.inflight() > 0
                || (d.online && d.unlocked() && (d.pending() > 0 || st.syncing > 0 || !st.online))
        });
        if worked || busy {
            quiet = 0;
        } else {
            quiet += 1;
        }
        if quiet >= 8 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(8)).await;
        for d in devices.iter_mut() {
            d.advance(100);
        }
    }
}

/// Runs until `op` completes on `d`.
pub async fn wait_op(d: &mut Device, op: OpId) -> OpResult {
    for _ in 0..8000 {
        if let Some(r) = d.op_result(op) {
            return r;
        }
        while d.step().await {}
        if let Some(r) = d.op_result(op) {
            return r;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
        d.advance(50);
    }
    panic!(
        "{}: op {op} never finished; events: {:?}",
        d.name,
        d.events.iter().rev().take(10).collect::<Vec<_>>()
    );
}

pub async fn sign_up(d: &mut Device, user: &str, pw: &str, invite: Option<String>) -> OpResult {
    sign_up_with(d, user, pw, None, invite).await
}

pub async fn sign_up_with(
    d: &mut Device,
    user: &str,
    pw: &str,
    secret: Option<&str>,
    invite: Option<String>,
) -> OpResult {
    let op = d.op();
    d.engine.sign_up(op, user, pw, secret, invite, false);
    let r = wait_op(d, op).await;
    settle(&mut [d]).await;
    r
}

pub async fn sign_in(d: &mut Device, user: &str, pw: &str) -> OpResult {
    sign_in_with(d, user, pw, None).await
}

pub async fn sign_in_with(d: &mut Device, user: &str, pw: &str, secret: Option<&str>) -> OpResult {
    let op = d.op();
    d.engine.sign_in(op, user, pw, secret, false);
    let r = wait_op(d, op).await;
    settle(&mut [d]).await;
    r
}

pub fn is_ok(r: &OpResult) -> bool {
    !matches!(r, OpResult::Error { .. })
}

/// Every file under a directory, recursively.
pub fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let e = e.unwrap();
            if e.file_type().unwrap().is_dir() {
                stack.push(e.path());
            } else {
                out.push(e.path());
            }
        }
    }
    out
}

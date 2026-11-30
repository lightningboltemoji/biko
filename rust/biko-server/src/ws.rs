//! The WebSocket relay (PLAN §11.2): binary postcard frames.

use crate::hub::{ConnId, Out};
use crate::spaces::role_in;
use crate::state::{Auth, State, session_for_token};
use axum::body::Bytes;
use axum::extract::State as S;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use biko_core::protocol::{CLOSE_BAD_TOKEN, ClientMsg, ServerMsg, limits};
use futures_util::{Sink, SinkExt, Stream, StreamExt};
use sqlx::Row;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
/// Drop a connection that's silent this long (clients ping every 30 s).
const IDLE_TIMEOUT: Duration = Duration::from_secs(90);
/// The largest frame a client may send: one sealed entry and its envelope.
pub const MAX_FRAME: usize = limits::MAX_ENTRY_SEALED + 4096;

/// What a connection receives, from a real WebSocket or the in-memory one
/// inside the Mac app ([`crate::embedded`]).
pub enum Incoming {
    /// A postcard frame.
    Binary(Bytes),
    /// The client closed, or the connection failed.
    Close,
    /// Anything else (text, pings): it counts as activity and nothing more.
    Other,
}

pub async fn upgrade(S(st): S<State>, ws: WebSocketUpgrade) -> Response {
    ws.max_message_size(MAX_FRAME).on_upgrade(move |socket| run(st, socket))
}

async fn run(st: State, socket: WebSocket) {
    let (sink, stream) = socket.split();
    let incoming = stream.map(|m| match m {
        Ok(Message::Binary(b)) => Incoming::Binary(b),
        Ok(Message::Close(_)) | Err(_) => Incoming::Close,
        Ok(_) => Incoming::Other,
    });
    let outgoing = sink.with(|out: Out| {
        futures_util::future::ready(Ok::<_, axum::Error>(match out {
            Out::Msg(m) => Message::Binary(m.encode().into()),
            Out::Close(code) => Message::Close(Some(CloseFrame { code, reason: "".into() })),
        }))
    });
    serve(st, incoming, outgoing).await
}

/// One connection, from Hello to close, over any frame stream and sink. The
/// server on a port and the one inside the Mac app share every check: the
/// Hello and its token, the frame size, the timeouts and the presence limit.
pub async fn serve<I, O>(st: State, incoming: I, outgoing: O)
where
    I: Stream<Item = Incoming> + Send,
    O: Sink<Out> + Send + 'static,
{
    let mut incoming = std::pin::pin!(incoming);
    let mut sink = Box::pin(outgoing);
    // The first frame must be Hello with a valid token.
    let hello = tokio::time::timeout(HELLO_TIMEOUT, incoming.next()).await;
    let token = match hello {
        Ok(Some(Incoming::Binary(b))) if b.len() <= MAX_FRAME => match ClientMsg::decode(&b) {
            Some(ClientMsg::Hello { token, .. }) => token,
            _ => return close(&mut sink, CLOSE_BAD_TOKEN).await,
        },
        _ => return close(&mut sink, CLOSE_BAD_TOKEN).await,
    };
    let Ok(auth) = session_for_token(&st, &token).await else {
        return close(&mut sink, CLOSE_BAD_TOKEN).await;
    };

    let (tx, mut rx) = mpsc::unbounded_channel::<Out>();
    let conn = st.hub.register(auth.account, auth.session, tx.clone());
    let welcome = ServerMsg::Welcome {
        account_id: auth.account,
        server_version: crate::state::SERVER_VERSION.into(),
    };
    let _ = tx.send(Out::Msg(welcome));

    let writer = tokio::spawn(async move {
        while let Some(out) = rx.recv().await {
            let last = matches!(out, Out::Close(_));
            if sink.send(out).await.is_err() || last {
                break;
            }
        }
    });

    let mut presence = (Instant::now(), 0u32);
    loop {
        let next = tokio::time::timeout(IDLE_TIMEOUT, incoming.next()).await;
        let msg = match next {
            Ok(Some(m)) => m,
            _ => break,
        };
        match msg {
            Incoming::Binary(b) => {
                if b.len() > MAX_FRAME {
                    break;
                }
                let Some(m) = ClientMsg::decode(&b) else { continue };
                if !handle(&st, &auth, conn, &tx, m, &mut presence).await {
                    break;
                }
            }
            Incoming::Close => break,
            Incoming::Other => {}
        }
        if writer.is_finished() {
            break;
        }
    }
    st.hub.unregister(conn);
    drop(tx);
    let _ = writer.await;
}

async fn close<O: Sink<Out>>(sink: &mut std::pin::Pin<Box<O>>, code: u16) {
    let _ = sink.send(Out::Close(code)).await;
}

/// Returns false to drop the connection.
async fn handle(
    st: &State,
    auth: &Auth,
    conn: ConnId,
    tx: &mpsc::UnboundedSender<Out>,
    m: ClientMsg,
    presence: &mut (Instant, u32),
) -> bool {
    match m {
        ClientMsg::Hello { .. } => {}
        ClientMsg::Subscribe { spaces } => {
            for (space, cursor) in spaces {
                if role_in(st, &space, &auth.account).await.is_err() {
                    continue;
                }
                st.hub.subscribe(conn, space);
                let current = sqlx::query("select cursor from spaces where id = ?")
                    .bind(space.0.to_vec())
                    .fetch_optional(&st.db)
                    .await
                    .ok()
                    .flatten()
                    .map(|r| r.get::<i64, _>("cursor") as u64);
                if let Some(c) = current
                    && c != cursor
                {
                    let _ = tx.send(Out::Msg(ServerMsg::Changed { space_id: space, cursor: c }));
                }
            }
        }
        ClientMsg::Append { space_id, log_id, client_id, sealed, sig } => {
            let r = crate::logs::append(
                st,
                &auth.account,
                &space_id,
                &log_id,
                &[crate::logs::Append { client_id, sealed, sig }],
                Some(conn),
            )
            .await;
            let reply = match r {
                Ok(seqs) => ServerMsg::Ack { client_id, seq: seqs[0] },
                Err(e) => ServerMsg::Nack { client_id, error: e.code.as_str().into() },
            };
            let _ = tx.send(Out::Msg(reply));
        }
        ClientMsg::Presence { space_id, log_id, sealed } => {
            let now = Instant::now();
            if now.duration_since(presence.0) >= Duration::from_secs(1) {
                *presence = (now, 0);
            }
            presence.1 += 1;
            if presence.1 > limits::PRESENCE_PER_SECOND
                || sealed.len() > 4096
                || !st.hub.is_subscribed(conn, &space_id)
            {
                return true;
            }
            let msg = ServerMsg::Presence { space_id, log_id, account_id: auth.account, sealed };
            st.hub.broadcast(&space_id, &msg, Some(conn));
        }
        ClientMsg::Ping => {
            let _ = tx.send(Out::Msg(ServerMsg::Pong));
        }
        ClientMsg::Pong => {}
    }
    true
}

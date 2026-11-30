//! The WebSocket relay (PLAN §11.2): binary postcard frames.

use crate::hub::{ConnId, Out};
use crate::spaces::role_in;
use crate::state::{Auth, State, session_for_token};
use axum::extract::State as S;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use biko_core::protocol::{CLOSE_BAD_TOKEN, ClientMsg, ServerMsg, limits};
use futures_util::{SinkExt, StreamExt};
use sqlx::Row;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
/// Drop a connection that's silent this long (clients ping every 30 s).
const IDLE_TIMEOUT: Duration = Duration::from_secs(90);

pub async fn upgrade(S(st): S<State>, ws: WebSocketUpgrade) -> Response {
    ws.max_message_size(limits::MAX_ENTRY_SEALED + 4096).on_upgrade(move |socket| run(st, socket))
}

async fn run(st: State, socket: WebSocket) {
    let (mut sink, mut stream) = socket.split();
    // The first frame must be Hello with a valid token.
    let hello = tokio::time::timeout(HELLO_TIMEOUT, stream.next()).await;
    let token = match hello {
        Ok(Some(Ok(Message::Binary(b)))) => match ClientMsg::decode(&b) {
            Some(ClientMsg::Hello { token, .. }) => token,
            _ => return close(&mut sink, CLOSE_BAD_TOKEN).await,
        },
        _ => return close(&mut sink, CLOSE_BAD_TOKEN).await,
    };
    let Ok(auth) = session_for_token(&st.db, &token).await else {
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
            match out {
                Out::Msg(m) => {
                    if sink.send(Message::Binary(m.encode().into())).await.is_err() {
                        break;
                    }
                }
                Out::Close(code) => {
                    let _ = sink
                        .send(Message::Close(Some(CloseFrame { code, reason: "".into() })))
                        .await;
                    break;
                }
            }
        }
    });

    let mut presence = (Instant::now(), 0u32);
    loop {
        let next = tokio::time::timeout(IDLE_TIMEOUT, stream.next()).await;
        let msg = match next {
            Ok(Some(Ok(m))) => m,
            _ => break,
        };
        match msg {
            Message::Binary(b) => {
                let Some(m) = ClientMsg::decode(&b) else { continue };
                if !handle(&st, &auth, conn, &tx, m, &mut presence).await {
                    break;
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
        if writer.is_finished() {
            break;
        }
    }
    st.hub.unregister(conn);
    drop(tx);
    let _ = writer.await;
}

async fn close<S2: SinkExt<Message> + Unpin>(sink: &mut S2, code: u16) {
    let _ = sink.send(Message::Close(Some(CloseFrame { code, reason: "".into() }))).await;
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

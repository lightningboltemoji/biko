//! In-memory fan-out of entries and presence to connected devices.

use biko_core::ids::{AccountId, SessionId, SpaceId};
use biko_core::protocol::ServerMsg;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use tokio::sync::mpsc::UnboundedSender;

pub type ConnId = u64;

/// What a connection's writer task sends.
#[derive(Debug, Clone)]
pub enum Out {
    Msg(ServerMsg),
    /// Close the socket with this code (the session ended).
    Close(u16),
}

struct Conn {
    account: AccountId,
    session: SessionId,
    tx: UnboundedSender<Out>,
    spaces: HashSet<SpaceId>,
}

#[derive(Default)]
struct Inner {
    next: ConnId,
    conns: HashMap<ConnId, Conn>,
    by_space: HashMap<SpaceId, HashSet<ConnId>>,
}

#[derive(Default)]
pub struct Hub {
    inner: Mutex<Inner>,
}

impl Hub {
    pub fn register(
        &self,
        account: AccountId,
        session: SessionId,
        tx: UnboundedSender<Out>,
    ) -> ConnId {
        let mut g = self.inner.lock().unwrap();
        g.next += 1;
        let id = g.next;
        g.conns.insert(id, Conn { account, session, tx, spaces: HashSet::new() });
        id
    }

    /// Closes the sockets of one session (signed out or revoked).
    pub fn close_session(&self, session: &SessionId) {
        let g = self.inner.lock().unwrap();
        for c in g.conns.values().filter(|c| c.session == *session) {
            let _ = c.tx.send(Out::Close(biko_core::protocol::CLOSE_BAD_TOKEN));
        }
    }

    /// Closes every socket of an account except one session's.
    pub fn close_other_sessions(&self, account: &AccountId, keep: &SessionId) {
        let g = self.inner.lock().unwrap();
        for c in g.conns.values().filter(|c| c.account == *account && c.session != *keep) {
            let _ = c.tx.send(Out::Close(biko_core::protocol::CLOSE_BAD_TOKEN));
        }
    }

    pub fn unregister(&self, id: ConnId) {
        let mut g = self.inner.lock().unwrap();
        if let Some(c) = g.conns.remove(&id) {
            for s in c.spaces {
                if let Some(set) = g.by_space.get_mut(&s) {
                    set.remove(&id);
                }
            }
        }
    }

    pub fn subscribe(&self, id: ConnId, space: SpaceId) {
        let mut g = self.inner.lock().unwrap();
        if let Some(c) = g.conns.get_mut(&id) {
            c.spaces.insert(space);
            g.by_space.entry(space).or_default().insert(id);
        }
    }

    pub fn is_subscribed(&self, id: ConnId, space: &SpaceId) -> bool {
        self.inner.lock().unwrap().conns.get(&id).is_some_and(|c| c.spaces.contains(space))
    }

    /// Sends to every connection subscribed to `space`, except `except`.
    pub fn broadcast(&self, space: &SpaceId, msg: &ServerMsg, except: Option<ConnId>) {
        let g = self.inner.lock().unwrap();
        if let Some(set) = g.by_space.get(space) {
            for id in set {
                if Some(*id) != except
                    && let Some(c) = g.conns.get(id)
                {
                    let _ = c.tx.send(Out::Msg(msg.clone()));
                }
            }
        }
    }

    /// Tells an account's devices to fetch `/spaces` again.
    pub fn spaces_changed(&self, account: &AccountId) {
        let g = self.inner.lock().unwrap();
        for c in g.conns.values().filter(|c| c.account == *account) {
            let _ = c.tx.send(Out::Msg(ServerMsg::SpacesChanged));
        }
    }

    /// Stops sending a space to an account (removed, or the space deleted).
    pub fn unsubscribe_account(&self, account: &AccountId, space: &SpaceId) {
        let mut g = self.inner.lock().unwrap();
        let ids: Vec<ConnId> =
            g.conns.iter().filter(|(_, c)| c.account == *account).map(|(id, _)| *id).collect();
        for id in ids {
            if let Some(c) = g.conns.get_mut(&id) {
                c.spaces.remove(space);
            }
            if let Some(set) = g.by_space.get_mut(space) {
                set.remove(&id);
            }
        }
    }

    pub fn drop_space(&self, space: &SpaceId) {
        let mut g = self.inner.lock().unwrap();
        if let Some(set) = g.by_space.remove(space) {
            for id in set {
                if let Some(c) = g.conns.get_mut(&id) {
                    c.spaces.remove(space);
                }
            }
        }
    }

    pub fn connections(&self) -> usize {
        self.inner.lock().unwrap().conns.len()
    }
}

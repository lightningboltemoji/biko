//! Signing up, signing in, unlocking, locking and changing the password.

use super::account::{Account, Unlocking};
use super::store::{self, AccountRecord};
use super::{
    AuthState, BannerKind, ComputeFor, ComputeJob, ComputeResult, Effect, Engine, Event, HttpBody,
    Io, LoginPurpose, Method, OpId, OpResult, Pending, Response,
};
use crate::crypto::Key32;
use crate::crypto::identity::{Identity, KeyBundle, wrap_account_key};
use crate::crypto::kdf::{self, AccountKeys};
use crate::crypto::secret_key::{self, password_input};
use crate::ids::AccountId;
use crate::opaque;
use crate::protocol::{
    LoginFinishReq, LoginFinishResp, LoginStartReq, LoginStartResp, Me, PasswordFinishReq,
    PasswordStartReq, PasswordStartResp, SignupFinishReq, SignupFinishResp, SignupStartReq,
    SignupStartResp, normalize_username,
};
use zeroize::Zeroizing;

impl Engine {
    /// `secret_key`, when given, is mixed into the password (spec/envelope.md
    /// §3.1); the host generates it with `SecretKey::generate` and keeps it.
    pub fn sign_up(
        &mut self,
        op: OpId,
        username: &str,
        password: &str,
        secret_key: Option<&str>,
        invite: Option<String>,
        stay: bool,
    ) {
        let Some(username) = normalize_username(username) else {
            return self.io.done(
                op,
                OpResult::err(
                    "invalid_username",
                    "Use 3–32 letters, digits, hyphens or underscores.",
                ),
            );
        };
        if password.is_empty() {
            return self.io.done(op, OpResult::err("bad_request", "Choose a password."));
        }
        let Ok(secret) = secret_key::parse_optional(secret_key) else {
            return self.io.done(op, bad_secret_key());
        };
        let input = password_input(password, secret.as_ref());
        let start = match opaque::registration_start(&input) {
            Ok(s) => s,
            Err(e) => return self.io.done(op, OpResult::err("crypto", e.to_string())),
        };
        let invite = invite.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let body = Io::json(&SignupStartReq {
            username: username.clone(),
            invite: invite.clone(),
            registration_request: start.request,
        });
        self.io.emit(Event::Auth(AuthState::Unlocking));
        self.io.http(
            Method::Post,
            "/v1/auth/signup/start".into(),
            None,
            body,
            Pending::SignupStart { op, username, input, invite, stay, state: start.state },
        );
    }

    pub fn sign_in(
        &mut self,
        op: OpId,
        username: &str,
        password: &str,
        secret_key: Option<&str>,
        stay: bool,
    ) {
        let Some(username) = normalize_username(username) else {
            return self.io.done(op, login_failed(secret_key.is_some()));
        };
        let Ok(secret) = secret_key::parse_optional(secret_key) else {
            return self.io.done(op, bad_secret_key());
        };
        self.io.emit(Event::Auth(AuthState::Unlocking));
        let input = password_input(password, secret.as_ref());
        let purpose = LoginPurpose::SignIn { with_secret: secret.is_some() };
        self.login_start(op, username, input, stay, purpose, None);
    }

    fn login_start(
        &mut self,
        op: OpId,
        username: String,
        input: Zeroizing<Vec<u8>>,
        stay: bool,
        purpose: LoginPurpose,
        token: Option<String>,
    ) {
        let start = match opaque::login_start(&input) {
            Ok(s) => s,
            Err(e) => return self.io.done(op, OpResult::err("crypto", e.to_string())),
        };
        let body = Io::json(&LoginStartReq {
            username: username.clone(),
            credential_request: start.request,
        });
        self.io.http(
            Method::Post,
            "/v1/auth/login/start".into(),
            token.as_deref(),
            body,
            Pending::LoginStart { op, username, input, stay, state: start.state, purpose },
        );
    }

    /// Unlocks with material kept by "Stay unlocked on this device".
    pub fn resume(
        &mut self,
        account_id: AccountId,
        username: &str,
        token: &str,
        account_key: &[u8],
    ) {
        let Some(account_key) = Key32::from_slice(account_key) else { return };
        self.begin_unlock(Unlocking {
            op: 0,
            account_id,
            username: username.into(),
            token: token.into(),
            session_id: None,
            account_key,
            key_bundle: None,
            stay: true,
            fresh_login: false,
            new_account: false,
        });
    }

    fn begin_unlock(&mut self, u: Unlocking) {
        let prefix = store::account_prefix(&u.account_id);
        self.unlocking = Some(Box::new(u));
        self.io.emit(Event::Auth(AuthState::Unlocking));
        self.io.fx.push(Effect::LoadAll { prefix });
    }

    pub(crate) fn finish_unlock(&mut self, records: Vec<(String, Vec<u8>)>) {
        let Some(mut u) = self.unlocking.take() else { return };
        let keys = AccountKeys::derive(&u.account_key);
        if u.key_bundle.is_none() {
            let key = store::account_key(&u.account_id);
            if let Some((_, v)) = records.iter().find(|(k, _)| *k == key)
                && let Ok(r) =
                    store::open_record::<AccountRecord>(&keys.cache, &u.account_id, &key, v)
            {
                u.key_bundle = KeyBundle::from_bytes(&r.key_bundle).ok();
                u.session_id = u.session_id.or(r.session_id);
                if u.username.is_empty() {
                    u.username = r.username;
                }
            }
        }
        let Some(kb) = u.key_bundle.clone() else {
            // Nothing cached: ask the server for the key bundle.
            let token = u.token.clone();
            self.unlocking = Some(u);
            self.pending_records = Some(records);
            self.io.http(
                Method::Get,
                "/v1/me".into(),
                Some(&token),
                HttpBody::Empty,
                Pending::Me { op: None, unlocking: true },
            );
            return;
        };
        let identity = match kb.open_identity(&u.account_id, &u.account_key) {
            Ok(i) => i,
            Err(_) => {
                self.io.emit(Event::ForgetSession);
                self.io
                    .emit(Event::Auth(AuthState::SignedOut { username: Some(u.username.clone()) }));
                return self.io.done(
                    u.op,
                    OpResult::err("crypto", "This device's keys don't match the account."),
                );
            }
        };
        let mut a = Account::build(&u, kb, identity);
        a.load_records(records);
        let now = self.now();
        if u.stay {
            self.io.emit(Event::PersistSession {
                account_id: a.id,
                username: a.username.clone(),
                token: a.token.clone(),
                account_key: u.account_key.expose().to_vec(),
            });
        }
        self.io.emit(Event::Auth(AuthState::Unlocked {
            account_id: a.id,
            username: a.username.clone(),
        }));
        self.io.emit(Event::SpacesChanged);
        a.start(&mut self.io, now, u.fresh_login, u.new_account);
        self.account = Some(Box::new(a));
        self.io.done(u.op, OpResult::Ok);
    }

    /// Wipes keys and the session from memory; the sealed cache stays.
    pub fn lock(&mut self) {
        let username = self.username();
        if let Some(mut a) = self.account.take() {
            let now = self.now();
            a.flush_all(&mut self.io, now, true);
            // End the server session too; if offline it expires on its own.
            let token = a.token.clone();
            self.io.reset();
            self.io.http(
                Method::Post,
                "/v1/auth/logout".into(),
                Some(&token),
                HttpBody::Empty,
                Pending::Logout { op: 0 },
            );
            self.io.pending.clear();
            self.io.fx.push(Effect::WsClose);
        }
        self.unlocking = None;
        self.io.emit(Event::ForgetSession);
        self.io.emit(Event::Auth(AuthState::SignedOut { username }));
    }

    /// Wipes keys from memory but keeps the server session and whatever the
    /// host keeps for `resume` (the Mac's Keychain item behind Touch ID).
    pub fn lock_keeping_session(&mut self) {
        let username = self.username();
        if let Some(mut a) = self.account.take() {
            let now = self.now();
            a.flush_all(&mut self.io, now, true);
            self.io.reset();
            self.io.fx.push(Effect::WsClose);
        }
        self.unlocking = None;
        self.io.emit(Event::Auth(AuthState::SignedOut { username }));
    }

    /// Ends the session and deletes this device's copy of everything.
    pub fn sign_out(&mut self, op: OpId) {
        if let Some(a) = self.account.take() {
            let token = a.token.clone();
            self.io.reset();
            self.io.http(
                Method::Post,
                "/v1/auth/logout".into(),
                Some(&token),
                HttpBody::Empty,
                Pending::Logout { op: 0 },
            );
            self.io.pending.clear();
            self.io.fx.push(Effect::WsClose);
            self.io.remove_prefix(store::account_prefix(&a.id));
            self.io.remove_prefix(store::blob_prefix(&a.id));
        }
        self.unlocking = None;
        self.io.emit(Event::ForgetSession);
        self.io.emit(Event::Auth(AuthState::SignedOut { username: None }));
        self.io.done(op, OpResult::Ok);
    }

    /// The server rejected our token: back to sign-in, keeping the cache.
    pub(crate) fn session_ended(&mut self) {
        let username = self.username();
        if let Some(mut a) = self.account.take() {
            let now = self.now();
            a.flush_all(&mut self.io, now, true);
        }
        self.io.reset();
        self.io.fx.push(Effect::WsClose);
        self.io.emit(Event::Banner { kind: BannerKind::SessionEnded, space: None, active: true });
        self.io.emit(Event::ForgetSession);
        self.io.emit(Event::Auth(AuthState::SignedOut { username }));
    }

    /// Changes the password, the Secret Key, or both: adding a key is a
    /// change to the same password with `new_secret` set, removing one the
    /// other way round.
    pub fn change_password(
        &mut self,
        op: OpId,
        current: &str,
        current_secret: Option<&str>,
        new: &str,
        new_secret: Option<&str>,
    ) {
        let Some((username, token)) =
            self.account.as_ref().map(|a| (a.username.clone(), a.token.clone()))
        else {
            return self.io.done(op, OpResult::err("locked", "Sign in first."));
        };
        if new.is_empty() {
            return self.io.done(op, OpResult::err("bad_request", "Choose a new password."));
        }
        let (Ok(current_secret), Ok(new_secret)) =
            (secret_key::parse_optional(current_secret), secret_key::parse_optional(new_secret))
        else {
            return self.io.done(op, bad_secret_key());
        };
        self.login_start(
            op,
            username,
            password_input(current, current_secret.as_ref()),
            false,
            LoginPurpose::PasswordCheck { new_input: password_input(new, new_secret.as_ref()) },
            Some(token),
        );
    }

    pub(crate) fn on_auth_response(&mut self, p: Pending, r: Response, now: i64) {
        let _ = now;
        match p {
            Pending::SignupStart { op, username, input, invite, stay, state } => {
                let Some(resp) = r.ok().then(|| r.parse::<SignupStartResp>()).flatten() else {
                    return self.auth_failed(op, r.op_error());
                };
                self.io.compute(
                    ComputeJob::RegistrationFinish {
                        state,
                        input: input.to_vec(),
                        response: resp.registration_response,
                    },
                    ComputeFor::Signup { op, username, invite, stay },
                );
            }
            Pending::SignupFinish { op, mut unlock } => {
                let Some(resp) = r.ok().then(|| r.parse::<SignupFinishResp>()).flatten() else {
                    return self.auth_failed(op, r.op_error());
                };
                unlock.token = resp.session_token;
                unlock.session_id = Some(resp.session_id);
                self.begin_unlock(*unlock);
            }
            Pending::LoginStart { op, username, input, stay, state, purpose } => {
                if !r.ok() {
                    return self.login_failed(op, &purpose, r.op_error());
                }
                let Some(resp) = r.parse::<LoginStartResp>() else {
                    return self.login_failed(op, &purpose, r.op_error());
                };
                self.io.compute(
                    ComputeJob::LoginFinish {
                        state,
                        input: input.to_vec(),
                        response: resp.credential_response,
                    },
                    ComputeFor::Login { op, username, stay, purpose, login_id: resp.login_id },
                );
            }
            Pending::LoginFinish { op, username, stay, export_key, with_secret } => {
                let Some(resp) = r.ok().then(|| r.parse::<LoginFinishResp>()).flatten() else {
                    let res =
                        if r.status == 401 { login_failed(with_secret) } else { r.op_error() };
                    return self.auth_failed(op, res);
                };
                let Ok(kb) = KeyBundle::from_bytes(&resp.key_bundle) else {
                    return self.auth_failed(
                        op,
                        OpResult::err("crypto", "The server sent an unreadable key bundle."),
                    );
                };
                let pw = kdf::password_wrap_key(&export_key);
                let Ok(account_key) = kb.unwrap_account_key(&resp.account_id, &pw) else {
                    return self.auth_failed(
                        op,
                        OpResult::err("crypto", "Couldn't unlock the account key."),
                    );
                };
                self.begin_unlock(Unlocking {
                    op,
                    account_id: resp.account_id,
                    username,
                    token: resp.session_token,
                    session_id: Some(resp.session_id),
                    account_key,
                    key_bundle: Some(kb),
                    stay,
                    fresh_login: true,
                    new_account: false,
                });
            }
            Pending::Reauth { op, new_input } => {
                if !r.ok() {
                    let res = if r.status == 401 {
                        OpResult::err(
                            "login_failed",
                            "The current password or Secret Key is wrong.",
                        )
                    } else {
                        r.op_error()
                    };
                    return self.io.done(op, res);
                }
                let Some(token) = self.account.as_ref().map(|a| a.token.clone()) else { return };
                let start = match opaque::registration_start(&new_input) {
                    Ok(s) => s,
                    Err(e) => return self.io.done(op, OpResult::err("crypto", e.to_string())),
                };
                let body = Io::json(&PasswordStartReq { registration_request: start.request });
                self.io.http(
                    Method::Post,
                    "/v1/auth/password/start".into(),
                    Some(&token),
                    body,
                    Pending::PasswordStart { op, new_input, state: start.state },
                );
            }
            Pending::PasswordStart { op, new_input, state } => {
                let Some(resp) = r.ok().then(|| r.parse::<PasswordStartResp>()).flatten() else {
                    return self.io.done(op, r.op_error());
                };
                self.io.compute(
                    ComputeJob::RegistrationFinish {
                        state,
                        input: new_input.to_vec(),
                        response: resp.registration_response,
                    },
                    ComputeFor::PasswordChange { op },
                );
            }
            Pending::PasswordFinish { op, key_bundle } => {
                if !r.ok() {
                    return self.io.done(op, r.op_error());
                }
                if let (Some(a), Ok(kb)) =
                    (self.account.as_mut(), KeyBundle::from_bytes(&key_bundle))
                {
                    a.key_bundle = kb;
                    a.account_dirty = true;
                    a.persist(&mut self.io);
                }
                self.io.done(op, OpResult::Ok);
            }
            Pending::Logout { op } => self.io.done(op, OpResult::Ok),
            Pending::Me { unlocking: true, .. } => {
                let records = self.pending_records.take().unwrap_or_default();
                let Some(mut u) = self.unlocking.take() else { return };
                if r.status == 401 {
                    self.io.emit(Event::ForgetSession);
                    self.io.emit(Event::Auth(AuthState::SignedOut {
                        username: Some(u.username.clone()),
                    }));
                    return;
                }
                match r
                    .parse::<Me>()
                    .and_then(|m| KeyBundle::from_bytes(&m.key_bundle).ok().map(|kb| (m, kb)))
                {
                    Some((me, kb)) => {
                        u.key_bundle = Some(kb);
                        u.username = me.username;
                        self.unlocking = Some(u);
                        self.finish_unlock(records);
                    }
                    None => {
                        // Offline with no cache: can't unlock yet.
                        let username = Some(u.username.clone());
                        self.io.emit(Event::Auth(AuthState::SignedOut { username }));
                        self.io.done(u.op, r.op_error());
                    }
                }
            }
            _ => {}
        }
    }

    fn auth_failed(&mut self, op: OpId, result: OpResult) {
        self.io.emit(Event::Auth(AuthState::SignedOut { username: None }));
        self.io.done(op, result);
    }

    fn login_failed(&mut self, op: OpId, purpose: &LoginPurpose, result: OpResult) {
        match purpose {
            LoginPurpose::SignIn { .. } => self.auth_failed(op, result),
            LoginPurpose::PasswordCheck { .. } => self.io.done(op, result),
        }
    }

    pub(crate) fn on_computed(&mut self, f: ComputeFor, result: ComputeResult) {
        match (f, result) {
            (
                ComputeFor::Signup { op, username, invite, stay },
                ComputeResult::Registration { ok, upload, export_key },
            ) => {
                if !ok {
                    return self.auth_failed(op, OpResult::err("crypto", "Registration failed."));
                }
                let mut rng = rand_core::OsRng;
                let account_id = AccountId::random(&mut rng);
                let account_key = Key32::random(&mut rng);
                let identity = Identity::generate(&mut rng);
                let pw = kdf::password_wrap_key(&export_key);
                let kb =
                    match KeyBundle::create(&account_id, &account_key, &pw, &identity, &mut rng) {
                        Ok(kb) => kb,
                        Err(e) => {
                            return self.auth_failed(op, OpResult::err("crypto", e.to_string()));
                        }
                    };
                let body = Io::json(&SignupFinishReq {
                    username: username.clone(),
                    invite,
                    account_id,
                    registration_upload: upload,
                    key_bundle: kb.to_bytes(),
                });
                let unlock = Unlocking {
                    op,
                    account_id,
                    username,
                    token: String::new(),
                    session_id: None,
                    account_key,
                    key_bundle: Some(kb),
                    stay,
                    fresh_login: true,
                    new_account: true,
                };
                self.io.http(
                    Method::Post,
                    "/v1/auth/signup/finish".into(),
                    None,
                    body,
                    Pending::SignupFinish { op, unlock: Box::new(unlock) },
                );
            }
            (
                ComputeFor::Login { op, username, stay, purpose, login_id },
                ComputeResult::Login { ok, finalization, export_key },
            ) => {
                if !ok {
                    let res = match &purpose {
                        LoginPurpose::SignIn { with_secret } => login_failed(*with_secret),
                        LoginPurpose::PasswordCheck { .. } => OpResult::err(
                            "login_failed",
                            "The current password or Secret Key is wrong.",
                        ),
                    };
                    return self.login_failed(op, &purpose, res);
                }
                match purpose {
                    LoginPurpose::SignIn { with_secret } => {
                        let body = Io::json(&LoginFinishReq {
                            login_id,
                            credential_finalization: finalization,
                        });
                        self.io.http(
                            Method::Post,
                            "/v1/auth/login/finish".into(),
                            None,
                            body,
                            Pending::LoginFinish { op, username, stay, export_key, with_secret },
                        );
                    }
                    LoginPurpose::PasswordCheck { new_input } => {
                        let Some(a) = self.account.as_ref() else { return };
                        let pw = kdf::password_wrap_key(&export_key);
                        if a.key_bundle.unwrap_account_key(&a.id, &pw).is_err() {
                            return self.io.done(
                                op,
                                OpResult::err(
                                    "login_failed",
                                    "The current password or Secret Key is wrong.",
                                ),
                            );
                        }
                        // The server wants the proof too before it lets the
                        // password change (a stolen token isn't enough).
                        let token = a.token.clone();
                        let body = Io::json(&LoginFinishReq {
                            login_id,
                            credential_finalization: finalization,
                        });
                        self.io.http(
                            Method::Post,
                            "/v1/auth/reauth".into(),
                            Some(&token),
                            body,
                            Pending::Reauth { op, new_input },
                        );
                    }
                }
            }
            (
                ComputeFor::PasswordChange { op },
                ComputeResult::Registration { ok, upload, export_key },
            ) => {
                let Some(a) = self.account.as_ref() else { return };
                if !ok {
                    return self
                        .io
                        .done(op, OpResult::err("crypto", "Couldn't register the new password."));
                }
                let pw = kdf::password_wrap_key(&export_key);
                let wrapped =
                    match wrap_account_key(&a.id, &a.account_key, &pw, &mut rand_core::OsRng) {
                        Ok(w) => w,
                        Err(e) => return self.io.done(op, OpResult::err("crypto", e.to_string())),
                    };
                let mut kb = a.key_bundle.clone();
                kb.wrapped_account_key = wrapped.clone();
                let token = a.token.clone();
                let body = Io::json(&PasswordFinishReq {
                    registration_upload: upload,
                    wrapped_account_key: wrapped,
                });
                self.io.http(
                    Method::Post,
                    "/v1/auth/password/finish".into(),
                    Some(&token),
                    body,
                    Pending::PasswordFinish { op, key_bundle: kb.to_bytes() },
                );
            }
            (f, _) => {
                let op = match f {
                    ComputeFor::Login { op, .. }
                    | ComputeFor::Signup { op, .. }
                    | ComputeFor::PasswordChange { op } => op,
                };
                self.io.done(op, OpResult::err("internal", "Unexpected compute result."));
            }
        }
    }
}

fn login_failed(with_secret: bool) -> OpResult {
    if with_secret {
        OpResult::err("login_failed", "Wrong username, password or Secret Key.")
    } else {
        OpResult::err("login_failed", "Wrong username or password.")
    }
}

fn bad_secret_key() -> OpResult {
    OpResult::err(
        "bad_secret_key",
        "That isn't a valid Secret Key. It starts with M1 and has 27 more letters and digits.",
    )
}

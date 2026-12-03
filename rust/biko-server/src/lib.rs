//! biko-server: one binary, one data folder. It stores sealed logs and blobs,
//! relays edits between devices, and serves the web app, unless the web app is
//! deployed on its own (`--web-origin`, .agents/docs/deploy.md). The Mac app
//! can also host it in its own process ([`embedded`], decisions/embedded.md).

pub mod admin;
pub mod auth;
pub mod blobs;
pub mod embedded;
pub mod hub;
pub mod logs;
pub mod ratelimit;
pub mod spaces;
pub mod state;
pub mod web;
pub mod ws;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post, put};
use state::{AppState, Config, State};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tower_http::compression::CompressionLayer;
use tower_http::trace::TraceLayer;

pub async fn build_state(cfg: Config, limits: ratelimit::Limits) -> anyhow::Result<State> {
    let db = state::open_db(&cfg.data).await?;
    let opaque = state::load_server_setup(&cfg.data)?;
    std::fs::create_dir_all(cfg.data.join("blobs"))?;
    Ok(Arc::new(AppState {
        db,
        write: Default::default(),
        cfg,
        opaque,
        hub: Default::default(),
        logins: Default::default(),
        limits,
    }))
}

/// Every API route, without state, CORS or the web app: what the server inside
/// the Mac app answers.
pub fn api() -> Router<State> {
    Router::new()
        .route("/v1/info", get(auth::info))
        .route("/v1/auth/signup/start", post(auth::signup_start))
        .route("/v1/auth/signup/finish", post(auth::signup_finish))
        .route("/v1/auth/login/start", post(auth::login_start))
        .route("/v1/auth/login/finish", post(auth::login_finish))
        .route("/v1/auth/reauth", post(auth::reauth))
        .route("/v1/auth/password/start", post(auth::password_start))
        .route("/v1/auth/password/finish", post(auth::password_finish))
        .route("/v1/auth/logout", post(auth::logout))
        .route("/v1/sessions", get(auth::sessions))
        .route("/v1/sessions/current", put(auth::put_session_label))
        .route("/v1/sessions/{id}", axum::routing::delete(auth::delete_session))
        .route("/v1/me", get(auth::me))
        .route("/v1/spaces", get(spaces::list).post(spaces::create))
        .route("/v1/spaces/{s}", axum::routing::delete(spaces::delete))
        .route("/v1/users/{username}/keys", get(spaces::user_keys))
        .route("/v1/spaces/{s}/members", get(spaces::members).post(spaces::add_member))
        .route(
            "/v1/spaces/{s}/members/{a}",
            axum::routing::delete(spaces::remove_member).put(spaces::set_role),
        )
        .route("/v1/spaces/{s}/keys", post(spaces::rotate_keys))
        .route("/v1/spaces/{s}/changes", get(logs::changes))
        .route(
            "/v1/spaces/{s}/logs/{l}/entries",
            get(logs::get_entries).post(logs::post_entries).layer(DefaultBodyLimit::max(16 << 20)),
        )
        .route("/v1/spaces/{s}/logs/{l}/checkpoint", put(logs::put_checkpoint))
        .route("/v1/spaces/{s}/logs/{l}", axum::routing::delete(logs::delete_log))
        .route("/v1/spaces/{s}/blobs/missing", post(blobs::missing))
        .route("/v1/spaces/{s}/blobs/{id}", get(blobs::get).put(blobs::put).delete(blobs::delete))
        .route("/v1/ws", get(ws::upgrade))
}

/// The API and the web app (or CORS for one deployed elsewhere).
pub fn router(st: State) -> Router {
    let cors = web::cors(&st.cfg.web_origins);
    let web = match cors {
        None => Router::new().fallback(web::serve).layer(CompressionLayer::new()),
        Some(_) => Router::new().fallback(web::api_only),
    };
    let app = api().merge(web).with_state(st);
    let app = match cors {
        Some(cors) => app.layer(cors),
        None => app,
    };
    app.layer(TraceLayer::new_for_http())
}

/// Expired logins, idle sessions and stale rate-limit buckets.
pub fn spawn_cleanup(st: State) {
    tokio::spawn(cleanup(st));
}

/// The loop behind [`spawn_cleanup`], once a minute, forever.
pub async fn cleanup(st: State) {
    let mut tick = tokio::time::interval(Duration::from_secs(60));
    loop {
        tick.tick().await;
        st.limits.cleanup();
        st.logins.lock().unwrap().retain(|_, p| p.expires > Instant::now());
        if !st.cfg.expire_sessions {
            continue;
        }
        let cutoff =
            state::now_ms() - biko_core::protocol::limits::SESSION_IDLE_DAYS * 24 * 3600 * 1000;
        let _w = st.write.lock().await;
        let _ = sqlx::query("delete from sessions where last_seen_at < ?")
            .bind(cutoff)
            .execute(&st.db)
            .await;
    }
}

pub async fn serve(cfg: Config, bind: SocketAddr) -> anyhow::Result<()> {
    let st = build_state(cfg, ratelimit::Limits::new()).await?;
    spawn_cleanup(st.clone());
    let listener = tokio::net::TcpListener::bind(bind).await?;
    tracing::info!(%bind, "biko-server listening");
    axum::serve(listener, router(st).into_make_service_with_connect_info::<SocketAddr>())
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}

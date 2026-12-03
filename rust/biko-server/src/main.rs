use biko_server::admin;
use biko_server::state::Config;
use clap::{Parser, Subcommand};
use std::net::SocketAddr;
use std::path::PathBuf;

/// bikō's server: sealed notes, a live relay, and the web app.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run the server.
    Serve {
        #[arg(long, default_value = "data")]
        data: PathBuf,
        #[arg(long, default_value = "127.0.0.1:8080")]
        bind: SocketAddr,
        /// Let anyone sign up without an invite code.
        #[arg(long)]
        open_signup: bool,
        /// Storage per account, in padded bytes; 0 = unlimited.
        #[arg(long, default_value = "5GiB")]
        quota: String,
        /// Read the client address from X-Forwarded-For (behind a reverse proxy).
        #[arg(long)]
        trust_proxy: bool,
        /// Where the web app is deployed, like https://biko.example.com, when
        /// it's hosted elsewhere (.agents/docs/deploy.md). Lets that origin
        /// call the API, and stops this server serving the web app itself.
        /// Repeatable.
        #[arg(long = "web-origin", value_name = "URL")]
        web_origins: Vec<String>,
    },
    /// Print a one-time invite code.
    Invite {
        #[arg(long, default_value = "data")]
        data: PathBuf,
        #[arg(long, default_value_t = 1)]
        uses: u32,
        /// How long it stays valid, like 7d or 12h.
        #[arg(long)]
        expires: Option<String>,
    },
    /// List or delete users.
    Users {
        #[command(subcommand)]
        cmd: UsersCmd,
    },
    /// Copy the database, blobs and server key to a new folder.
    Backup {
        #[arg(long, default_value = "data")]
        data: PathBuf,
        dest: PathBuf,
    },
}

#[derive(Subcommand)]
enum UsersCmd {
    List {
        #[arg(long, default_value = "data")]
        data: PathBuf,
    },
    /// Delete a user and every space they own.
    Delete {
        #[arg(long, default_value = "data")]
        data: PathBuf,
        username: String,
    },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "biko_server=info,tower_http=warn".into()),
        )
        .init();
    match Cli::parse().cmd {
        Cmd::Serve { data, bind, open_signup, quota, trust_proxy, web_origins } => {
            let q = admin::parse_size(&quota)?;
            let web_origins = web_origins
                .iter()
                .map(|o| biko_server::web::parse_origin(o))
                .collect::<anyhow::Result<_>>()?;
            let cfg = Config {
                data,
                open_signup,
                default_quota: (q > 0).then_some(q),
                trust_proxy,
                web_origins,
                expire_sessions: true,
            };
            biko_server::serve(cfg, bind).await
        }
        Cmd::Invite { data, uses, expires } => {
            println!("{}", admin::invite(&data, uses, expires.as_deref()).await?);
            Ok(())
        }
        Cmd::Users { cmd: UsersCmd::List { data } } => {
            let rows = admin::users(&data).await?;
            if rows.is_empty() {
                println!("No users.");
            }
            for u in rows {
                println!(
                    "{:<32} {:>10} used  {:>2} sessions  {:>3} spaces  joined {}",
                    u.username,
                    human_bytes(u.used_bytes as u64),
                    u.sessions,
                    u.spaces,
                    date(u.created_at)
                );
            }
            Ok(())
        }
        Cmd::Users { cmd: UsersCmd::Delete { data, username } } => {
            admin::delete_user(&data, &username).await?;
            println!("Deleted {username}.");
            Ok(())
        }
        Cmd::Backup { data, dest } => {
            admin::backup(&data, &dest).await?;
            println!("Backed up to {}.", dest.display());
            Ok(())
        }
    }
}

fn human_bytes(b: u64) -> String {
    let units = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{b} B") } else { format!("{v:.1} {}", units[i]) }
}

fn date(ms: i64) -> String {
    let days = ms / 86_400_000;
    // Days since 1970 to y-m-d (civil calendar).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

mod common;
use biko_core::engine::{Event, HttpBody, Method, OpResult};
use biko_server::embedded::{Embedded, OpenError};
use common::*;

/// Runs a scenario twice: against a server on a port, and against the one the
/// Mac app hosts in process. The tests are `<scenario>::network` and
/// `<scenario>::in_process`.
macro_rules! both {
    ($name:ident) => {
        mod $name {
            use super::Kind;
            #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
            async fn network() {
                super::$name(Kind::Network).await
            }
            #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
            async fn in_process() {
                super::$name(Kind::InProcess).await
            }
        }
    };
}

both!(signup_create_and_sync_to_second_device);
async fn signup_create_and_sync_to_second_device(kind: Kind) {
    let server = TestServer::of(kind);
    let mut a = Device::new("a", &server);
    let r = sign_up(&mut a, "alice", "correct horse battery", None).await;
    assert!(is_ok(&r), "{r:?}");
    assert!(a.unlocked());
    let spaces = a.engine.spaces();
    assert_eq!(spaces.len(), 1, "{spaces:?}");
    assert_eq!(spaces[0].name, "Notes");
    let space = spaces[0].id;

    let folder = a.engine.create_folder(&space, None, None, "Server").unwrap();
    let (_node, note) = a.engine.create_note(&space, Some(&folder), None).unwrap();
    a.engine.open_note(&space, &note).unwrap();
    a.type_text(&space, &note, 0, "# API sketch\n\nEverything sits under /v1.");
    settle(&mut [&mut a]).await;
    assert_eq!(a.pending(), 0);
    let tree = a.engine.tree(&space);
    assert_eq!(tree.len(), 2);
    assert_eq!(tree[1].title, "API sketch", "heading becomes the title");

    let mut b = Device::new("b", &server);
    let r = sign_in(&mut b, "alice", "correct horse battery").await;
    assert!(is_ok(&r), "{r:?}");
    settle(&mut [&mut a, &mut b]).await;
    let bs = b.engine.spaces();
    assert_eq!(bs.len(), 1);
    assert_eq!(bs[0].name, "Notes");
    let t: Vec<String> = b.engine.tree(&space).into_iter().map(|i| i.title).collect();
    assert_eq!(t, vec!["Server", "API sketch"]);
    assert_eq!(b.text(&space, &note), "# API sketch\n\nEverything sits under /v1.");

    b.engine.open_note(&space, &note).unwrap();
    let len = a.text(&space, &note).encode_utf16().count();
    a.type_text(&space, &note, len, " More.");
    settle(&mut [&mut a, &mut b]).await;
    assert!(b.text(&space, &note).ends_with(" More."));
    assert!(b.events.iter().any(|e| matches!(e, Event::NoteChanged { .. })), "b's editor was told");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn wrong_password_and_unknown_user_look_the_same() {
    let server = TestServer::new(true);
    let mut a = Device::new("a", &server);
    assert!(is_ok(&sign_up(&mut a, "alice", "pw-one-two-three", None).await));
    let mut b = Device::new("b", &server);
    let r1 = sign_in(&mut b, "alice", "wrong").await;
    let r2 = sign_in(&mut b, "nobody", "wrong").await;
    match (&r1, &r2) {
        (OpResult::Error { code: c1, .. }, OpResult::Error { code: c2, .. }) => {
            assert_eq!(c1, "login_failed");
            assert_eq!(c2, "login_failed");
        }
        _ => panic!("{r1:?} {r2:?}"),
    }
    assert!(!b.unlocked());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_web_app_deployed_elsewhere_gets_cors_and_no_pages() {
    const WEB: &str = "https://biko.example.com";
    let server = TestServer::api_only(WEB);
    let http = reqwest::Client::new();
    let url = |p: &str| format!("http://{}{p}", server.base());
    let preflight = |origin: &'static str| {
        http.request(reqwest::Method::OPTIONS, url("/v1/spaces"))
            .header("Origin", origin)
            .header("Access-Control-Request-Method", "POST")
            .header("Access-Control-Request-Headers", "authorization, content-type")
            .send()
    };

    let ok = preflight(WEB).await.unwrap();
    let h = ok.headers();
    assert_eq!(h["access-control-allow-origin"], WEB);
    let allowed = h["access-control-allow-headers"].to_str().unwrap().to_ascii_lowercase();
    assert!(allowed.contains("authorization") && allowed.contains("content-type"), "{allowed}");
    assert!(!h.contains_key("access-control-allow-credentials"), "no cookies, no credentials");

    let other = preflight("https://evil.example").await.unwrap();
    assert!(!other.headers().contains_key("access-control-allow-origin"));

    // No web app here: a sign-in page at this address is never genuine.
    for path in ["/", "/signin", "/index.html", "/assets/index.js"] {
        let res = http.get(url(path)).send().await.unwrap();
        assert_eq!(res.status(), 404, "{path}");
        assert!(!res.text().await.unwrap().contains("<html"), "{path}");
    }
    let info: serde_json::Value =
        http.get(url("/v1/info")).header("Origin", WEB).send().await.unwrap().json().await.unwrap();
    assert_eq!(info["web_build"], "", "the deployed app reports its own build");

    let mut a = Device::new("a", &server);
    let r = sign_up(&mut a, "alice", "pw", Some(server.invite(1))).await;
    assert!(is_ok(&r), "{r:?}");
    let space = a.engine.spaces()[0].id;
    let (_node, note) = a.engine.create_note(&space, None, None).unwrap();
    a.engine.open_note(&space, &note).unwrap();
    a.type_text(&space, &note, 0, "split");
    settle(&mut [&mut a]).await;
    assert_eq!(a.pending(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_embedded_web_app_needs_no_cors() {
    let server = TestServer::new(false);
    let res = reqwest::Client::new()
        .request(reqwest::Method::OPTIONS, format!("http://{}/v1/spaces", server.base()))
        .header("Origin", "https://biko.example.com")
        .header("Access-Control-Request-Method", "POST")
        .send()
        .await
        .unwrap();
    assert!(!res.headers().contains_key("access-control-allow-origin"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invite_required_unless_open() {
    let server = TestServer::new(false);
    let mut a = Device::new("a", &server);
    let r = sign_up(&mut a, "alice", "pw", None).await;
    assert!(matches!(&r, OpResult::Error { code, .. } if code == "invite_invalid"), "{r:?}");
    let code = server.invite(1);
    let r = sign_up(&mut a, "alice", "pw", Some(code.clone())).await;
    assert!(is_ok(&r), "{r:?}");
    let mut b = Device::new("b", &server);
    let r = sign_up(&mut b, "bob", "pw", Some(code)).await;
    assert!(
        matches!(&r, OpResult::Error { code, .. } if code == "invite_invalid"),
        "used up: {r:?}"
    );
}

both!(two_devices_edit_offline_and_converge);
async fn two_devices_edit_offline_and_converge(kind: Kind) {
    let server = TestServer::of(kind);
    let mut a = Device::new("a", &server);
    assert!(is_ok(&sign_up(&mut a, "alice", "pw", None).await));
    let space = a.first_space();
    let (_, note) = a.engine.create_note(&space, None, None).unwrap();
    a.type_text(&space, &note, 0, "shared line\n");
    settle(&mut [&mut a]).await;

    let mut b = Device::new("b", &server);
    assert!(is_ok(&sign_in(&mut b, "alice", "pw").await));
    settle(&mut [&mut a, &mut b]).await;
    assert_eq!(b.text(&space, &note), "shared line\n");

    a.go_offline();
    b.go_offline();
    a.type_text(&space, &note, 0, "from a\n");
    let end = b.text(&space, &note).encode_utf16().count();
    b.type_text(&space, &note, end, "from b\n");
    a.engine.create_folder(&space, None, None, "A folder").unwrap();
    b.engine.create_folder(&space, None, None, "B folder").unwrap();
    settle(&mut [&mut a, &mut b]).await;
    assert!(a.pending() > 0 && b.pending() > 0, "edits wait in the outbox");

    a.go_online();
    b.go_online();
    settle(&mut [&mut a, &mut b]).await;
    settle(&mut [&mut a, &mut b]).await;
    let ta = a.text(&space, &note);
    let tb = b.text(&space, &note);
    assert_eq!(ta, tb);
    assert!(
        ta.contains("from a\n") && ta.contains("from b\n") && ta.contains("shared line\n"),
        "{ta:?}"
    );
    let fa: Vec<String> = a.engine.tree(&space).into_iter().map(|i| i.title).collect();
    let fb: Vec<String> = b.engine.tree(&space).into_iter().map(|i| i.title).collect();
    assert_eq!(fa, fb);
    assert!(fa.contains(&"A folder".to_string()) && fa.contains(&"B folder".to_string()));
}

both!(killing_the_server_mid_edit_loses_nothing);
async fn killing_the_server_mid_edit_loses_nothing(kind: Kind) {
    let mut server = TestServer::of(kind);
    let mut a = Device::new("a", &server);
    assert!(is_ok(&sign_up(&mut a, "alice", "pw", None).await));
    let space = a.first_space();
    let (_, note) = a.engine.create_note(&space, None, None).unwrap();
    a.engine.open_note(&space, &note).unwrap();
    let mut expected = String::new();
    for i in 0..5 {
        let s = format!("line {i}\n");
        a.type_text(&space, &note, expected.encode_utf16().count(), &s);
        expected.push_str(&s);
    }
    // Some edits flushed, then the server dies before others are acknowledged.
    for _ in 0..3 {
        a.step().await;
    }
    server.kill();
    for i in 5..10 {
        let s = format!("line {i}\n");
        a.type_text(&space, &note, expected.encode_utf16().count(), &s);
        expected.push_str(&s);
        settle_for(&mut [&mut a], 30).await;
    }
    assert!(a.pending() > 0);
    server.start();
    settle(&mut [&mut a]).await;
    settle(&mut [&mut a]).await;
    assert_eq!(a.pending(), 0, "the outbox drained after the restart");

    let mut b = Device::new("b", &server);
    assert!(is_ok(&sign_in(&mut b, "alice", "pw").await));
    settle(&mut [&mut a, &mut b]).await;
    assert_eq!(b.text(&space, &note), expected);
}

const CANARY: &str = "Zq7canaryXv";

fn encodings(c: &str) -> Vec<(String, Vec<u8>)> {
    use base64::Engine as _;
    use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD};
    let mut out = vec![
        ("utf-8".to_string(), c.as_bytes().to_vec()),
        ("utf-16le".into(), c.encode_utf16().flat_map(|u| u.to_le_bytes()).collect()),
        ("utf-16be".into(), c.encode_utf16().flat_map(|u| u.to_be_bytes()).collect()),
        ("hex".into(), c.bytes().map(|b| format!("{b:02x}")).collect::<String>().into_bytes()),
    ];
    // base64 of the canary at each alignment; drop the edge characters, which
    // depend on neighbouring bytes.
    for pad in 0..3 {
        let mut b = vec![b'x'; pad];
        b.extend_from_slice(c.as_bytes());
        for (name, enc) in
            [("base64", STANDARD_NO_PAD.encode(&b)), ("base64url", URL_SAFE_NO_PAD.encode(&b))]
        {
            let skip = (pad * 4).div_ceil(3) + 1;
            let core = &enc[skip..enc.len() - 2];
            out.push((format!("{name}+{pad}"), core.as_bytes().to_vec()));
        }
    }
    out
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

both!(plaintext_canary_never_reaches_the_server);
async fn plaintext_canary_never_reaches_the_server(kind: Kind) {
    let mut server = TestServer::of(kind);
    let mut a = Device::new(&format!("{CANARY} device"), &server);
    assert!(is_ok(&sign_up(&mut a, "alice", "pw", None).await));
    let space = a.first_space();
    a.engine.rename_space(&space, &format!("Space {CANARY}")).unwrap();
    let op = a.op();
    a.engine.create_space(op, &format!("Second {CANARY}"));
    let folder = a.engine.create_folder(&space, None, None, &format!("Folder {CANARY}")).unwrap();
    let (_, note) = a.engine.create_note(&space, Some(&folder), None).unwrap();
    a.engine.open_note(&space, &note).unwrap();
    a.type_text(&space, &note, 0, &format!("# Title {CANARY}\n\nBody {CANARY} and more.\n"));
    let (node2, _) = a.engine.create_note(&space, None, None).unwrap();
    a.engine.rename_node(&space, &node2, &format!("Named {CANARY}")).unwrap();
    let att = a
        .engine
        .add_attachment(
            &space,
            &format!("{CANARY}.txt"),
            "text/plain",
            CANARY.repeat(50).as_bytes(),
            None,
        )
        .unwrap();
    a.type_text(&space, &note, 0, &format!("![{CANARY}](attachment:{att})\n"));
    // Enough flushes to force a snapshot of the note too.
    for i in 0..520 {
        let len = a.text(&space, &note).encode_utf16().count();
        a.type_text(&space, &note, len, &format!("{CANARY} {i}\n"));
        a.advance(400);
        a.engine.tick();
        if i % 50 == 0 {
            settle_for(&mut [&mut a], 40).await;
        }
    }
    settle(&mut [&mut a]).await;
    settle(&mut [&mut a]).await;
    assert_eq!(a.pending(), 0);
    let checkpoints = count_checkpoints(&server.data()).await;
    assert!(checkpoints > 0, "a snapshot was written");
    server.kill();

    // Let the killed server's connections finish closing.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let files = files_under(&server.data());
    assert!(files.iter().any(|f| f.ends_with("biko.db")));
    assert!(files.iter().any(|f| f.to_string_lossy().contains("blobs")), "blobs were stored");
    let mut scanned = 0;
    let mut saw_username = false;
    for f in &files {
        let Ok(bytes) = std::fs::read(f) else { continue }; // vanished (a closing WAL)
        scanned += bytes.len();
        saw_username |= contains(&bytes, b"alice");
        for (name, enc) in encodings(CANARY) {
            assert!(!contains(&bytes, &enc), "{} contains the canary as {name}", f.display());
        }
    }
    // The scan itself works: the username is stored in the clear by design.
    assert!(saw_username, "positive control");
    assert!(scanned > 100_000, "scanned {scanned} bytes");
}

async fn count_checkpoints(data: &std::path::Path) -> i64 {
    let db = biko_server::state::open_db(data).await.unwrap();
    let n: (i64,) = sqlx::query_as("select count(*) from logs where checkpoint_seq is not null")
        .fetch_one(&db)
        .await
        .unwrap();
    db.close().await;
    n.0
}

fn restore_db(server: &TestServer, from: &std::path::Path) {
    for f in ["biko.db", "biko.db-wal", "biko.db-shm"] {
        let _ = std::fs::remove_file(server.data().join(f));
    }
    std::fs::copy(from.join("biko.db"), server.data().join("biko.db")).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn server_rollback_is_detected_and_recovers() {
    let mut server = TestServer::new(true);
    let mut a = Device::new("a", &server);
    assert!(is_ok(&sign_up(&mut a, "alice", "pw", None).await));
    let space = a.first_space();
    let (_, note) = a.engine.create_note(&space, None, None).unwrap();
    a.type_text(&space, &note, 0, "v1\n");
    settle(&mut [&mut a]).await;
    let backups = tempfile::tempdir().unwrap();
    let old = backups.path().join("old");
    biko_server::admin::backup(&server.data(), &old).await.unwrap();
    a.type_text(&space, &note, 3, "v2\n");
    settle(&mut [&mut a]).await;
    assert_eq!(a.pending(), 0);
    let new = backups.path().join("new");
    biko_server::admin::backup(&server.data(), &new).await.unwrap();

    server.kill();
    restore_db(&server, &old);
    server.start();
    settle_for(&mut [&mut a], 200).await;
    let warned = a.events.iter().any(|e| {
        matches!(
            e,
            Event::Banner {
                kind: biko_core::engine::BannerKind::RollbackDetected,
                active: true,
                ..
            }
        )
    });
    assert!(warned, "rollback banner");
    assert!(a.engine.spaces().iter().find(|s| s.id == space).unwrap().rollback);
    assert_eq!(a.text(&space, &note), "v1\nv2\n", "local state kept");
    a.type_text(&space, &note, 0, "x");
    settle_for(&mut [&mut a], 200).await;
    assert!(a.pending() > 0);

    server.kill();
    restore_db(&server, &new);
    server.start();
    settle_for(&mut [&mut a], 1500).await;
    assert!(!a.engine.spaces().iter().find(|s| s.id == space).unwrap().rollback, "recovered");
    assert_eq!(a.pending(), 0);
    let mut b = Device::new("b", &server);
    assert!(is_ok(&sign_in(&mut b, "alice", "pw").await));
    assert_eq!(b.text(&space, &note), "xv1\nv2\n");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_listing_older_than_our_own_edits_is_not_a_rollback() {
    let server = TestServer::new(true);
    let mut a = Device::new("a", &server);
    let op = a.op();
    a.engine.sign_up(op, "alice", "pw", None, None, true);
    assert!(is_ok(&wait_op(&mut a, op).await));
    settle(&mut [&mut a]).await;
    let space = a.first_space();
    let (_, old) = a.engine.create_note(&space, None, None).unwrap();
    a.type_text(&space, &old, 0, "old");
    settle(&mut [&mut a]).await;
    a.engine.flush_now();
    while a.step().await {}
    let (account, username, token, key) = a.persisted.clone().expect("persisted");
    let storage = a.storage.clone();
    drop(a);

    // The new session's full listing is answered now, but arrives only after
    // this device's next edits, to an old log and a new one, are acknowledged.
    let mut a = Device::with_storage("a2", &server, storage);
    a.hold = Some("changes?cursor=0".into());
    a.engine.resume(account, &username, &token, &key);
    settle_for(&mut [&mut a], 50).await;
    assert!(a.held() > 0);
    a.type_text(&space, &old, 3, ", edited");
    let (_, new) = a.engine.create_note(&space, None, None).unwrap();
    a.type_text(&space, &new, 0, "new");
    settle_for(&mut [&mut a], 50).await;
    assert_eq!(a.pending(), 0);

    a.release();
    settle(&mut [&mut a]).await;
    assert!(!a.engine.spaces().iter().find(|s| s.id == space).unwrap().rollback);
    assert_eq!(a.pending(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sharing_roles_and_rotation() {
    let server = TestServer::new(true);
    let mut a = Device::new("a", &server);
    let mut b = Device::new("b", &server);
    assert!(is_ok(&sign_up(&mut a, "alice", "pw", None).await));
    assert!(is_ok(&sign_up(&mut b, "bob", "pw", None).await));
    let op = a.op();
    let space = a.engine.create_space(op, "Shared").unwrap();
    wait_op(&mut a, op).await;
    let (_, note) = a.engine.create_note(&space, None, None).unwrap();
    a.type_text(&space, &note, 0, "# Plan\nfrom alice\n");
    settle(&mut [&mut a, &mut b]).await;

    let op = a.op();
    a.engine.add_member(op, &space, "bob", biko_core::protocol::Role::Editor);
    let r = wait_op(&mut a, op).await;
    let OpResult::Members(members) = r else { panic!("{r:?}") };
    assert_eq!(members.len(), 2);
    let a_code = members.iter().find(|m| !m.is_me).unwrap().safety_code.clone();
    settle(&mut [&mut a, &mut b]).await;
    assert!(
        b.engine.spaces().iter().any(|s| s.id == space && s.name == "Shared"),
        "{:?}",
        b.engine.spaces()
    );
    assert_eq!(b.text(&space, &note), "# Plan\nfrom alice\n");
    let op = b.op();
    b.engine.members(op, &space);
    let OpResult::Members(bm) = wait_op(&mut b, op).await else { panic!() };
    assert_eq!(
        bm.iter().find(|m| !m.is_me).unwrap().safety_code,
        a_code,
        "both see the same safety code"
    );

    b.type_text(&space, &note, b.text(&space, &note).encode_utf16().count(), "from bob\n");
    settle(&mut [&mut a, &mut b]).await;
    assert!(a.text(&space, &note).contains("from bob"));

    // Remove bob: the key rotates, and new writes use the new epoch.
    let bob = b.engine.account_id().unwrap();
    let op = a.op();
    a.engine.remove_member(op, &space, &bob);
    let r = wait_op(&mut a, op).await;
    assert!(is_ok(&r), "{r:?}");
    settle(&mut [&mut a, &mut b]).await;
    assert!(!b.engine.spaces().iter().any(|s| s.id == space), "bob lost the space");
    a.type_text(&space, &note, 0, "after removal\n");
    settle(&mut [&mut a]).await;
    let db = biko_server::state::open_db(&server.data()).await.unwrap();
    let epochs: Vec<(i64,)> =
        sqlx::query_as("select epoch from keyring where space_id = ? order by epoch")
            .bind(space.0.to_vec())
            .fetch_all(&db)
            .await
            .unwrap();
    assert_eq!(epochs, vec![(0,), (1,)], "alice holds epochs 0 and 1; bob holds none");
    let last: (Vec<u8>,) = sqlx::query_as(
        "select sealed from entries where space_id = ? and log_id = ? order by seq desc limit 1",
    )
    .bind(space.0.to_vec())
    .bind(note.0.to_vec())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(biko_core::crypto::sealed_epoch(&last.0).unwrap(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn viewers_cannot_write() {
    let server = TestServer::new(true);
    let mut a = Device::new("a", &server);
    let mut c = Device::new("c", &server);
    assert!(is_ok(&sign_up(&mut a, "alice", "pw", None).await));
    assert!(is_ok(&sign_up(&mut c, "carol", "pw", None).await));
    let space = a.first_space();
    let (_, note) = a.engine.create_note(&space, None, None).unwrap();
    a.type_text(&space, &note, 0, "read me");
    let op = a.op();
    a.engine.add_member(op, &space, "carol", biko_core::protocol::Role::Viewer);
    wait_op(&mut a, op).await;
    settle(&mut [&mut a, &mut c]).await;
    assert_eq!(c.text(&space, &note), "read me");
    let info = c.engine.note_info(&space, &note).unwrap();
    assert!(!info.can_write);
    assert!(
        c.engine
            .apply_local(&space, &note, &[biko_core::doc::text::TextChange::insert(0, "x")])
            .is_err()
    );
    assert!(c.engine.create_note(&space, None, None).is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn attachments_roundtrip_across_devices() {
    let server = TestServer::new(true);
    let mut a = Device::new("a", &server);
    assert!(is_ok(&sign_up(&mut a, "alice", "pw", None).await));
    let space = a.first_space();
    let (_, note) = a.engine.create_note(&space, None, None).unwrap();
    let data: Vec<u8> =
        (0..2_500_000u32).map(|i| (i.wrapping_mul(2654435761) >> 24) as u8).collect();
    let att = a
        .engine
        .add_attachment(&space, "big.bin", "application/octet-stream", &data, None)
        .unwrap();
    a.type_text(&space, &note, 0, &format!("[big.bin](attachment:{att})"));
    // Readable here immediately, while uploading.
    let op = a.op();
    a.engine.get_attachment(op, &space, &att);
    let OpResult::Bytes(local) = wait_op(&mut a, op).await else { panic!() };
    assert_eq!(local, data);
    settle(&mut [&mut a]).await;
    assert!(!a.engine.attachment_info(&space, &att).unwrap().uploading);

    let mut b = Device::new("b", &server);
    assert!(is_ok(&sign_in(&mut b, "alice", "pw").await));
    settle(&mut [&mut b]).await;
    let info = b.engine.attachment_info(&space, &att).unwrap();
    assert_eq!((info.name.as_str(), info.size), ("big.bin", data.len() as u64));
    let op = b.op();
    b.engine.get_attachment(op, &space, &att);
    let OpResult::Bytes(got) = wait_op(&mut b, op).await else { panic!() };
    assert_eq!(got, data);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn new_device_loads_from_a_checkpoint_and_sees_history() {
    let server = TestServer::new(true);
    let mut a = Device::new("a", &server);
    assert!(is_ok(&sign_up(&mut a, "alice", "pw", None).await));
    let space = a.first_space();
    let (_, note) = a.engine.create_note(&space, None, None).unwrap();
    a.engine.open_note(&space, &note).unwrap();
    for i in 0..530 {
        let len = a.text(&space, &note).encode_utf16().count();
        a.type_text(&space, &note, len, &format!("{i} "));
        a.advance(400);
        a.engine.tick();
        if i % 60 == 0 {
            settle_for(&mut [&mut a], 40).await;
        }
    }
    settle(&mut [&mut a]).await;
    settle(&mut [&mut a]).await;
    assert!(count_checkpoints(&server.data()).await >= 1);
    let expected = a.text(&space, &note);

    let mut c = Device::new("c", &server);
    assert!(is_ok(&sign_in(&mut c, "alice", "pw").await));
    settle(&mut [&mut c]).await;
    assert_eq!(c.text(&space, &note), expected);
    let op = c.op();
    c.engine.history(op, &space, Some(note));
    let OpResult::History(sessions) = wait_op(&mut c, op).await else { panic!() };
    assert!(!sessions.is_empty());
    let total: usize = sessions.iter().map(|s| s.entries).sum();
    assert!(total >= 500, "older entries were fetched for the timeline: {total}");
    let first = sessions.last().unwrap();
    let p = c.engine.history_preview(&space, &note, first.seq, 0).unwrap();
    assert!(expected.starts_with(&p.text), "{:?}", &p.text[..p.text.len().min(40)]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn password_change_signs_out_other_devices() {
    let server = TestServer::new(true);
    let mut a = Device::new("a", &server);
    let mut b = Device::new("b", &server);
    assert!(is_ok(&sign_up(&mut a, "alice", "old-pw", None).await));
    assert!(is_ok(&sign_in(&mut b, "alice", "old-pw").await));
    settle(&mut [&mut a, &mut b]).await;
    let op = a.op();
    a.engine.change_password(op, "wrong", None, "new-pw", None);
    assert!(!is_ok(&wait_op(&mut a, op).await), "the current password is checked");
    let op = a.op();
    a.engine.change_password(op, "old-pw", None, "new-pw", None);
    let r = wait_op(&mut a, op).await;
    assert!(is_ok(&r), "{r:?}");
    settle(&mut [&mut a, &mut b]).await;
    assert!(a.unlocked());
    assert!(!b.unlocked(), "b was signed out");
    let mut d = Device::new("d", &server);
    assert!(!is_ok(&sign_in(&mut d, "alice", "old-pw").await));
    assert!(is_ok(&sign_in(&mut d, "alice", "new-pw").await));
    settle(&mut [&mut d]).await;
    assert_eq!(d.engine.spaces().len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn secret_key_is_needed_to_sign_in_and_can_change() {
    use biko_core::crypto::secret_key::SecretKey;
    let server = TestServer::new(true);
    let key = SecretKey::new_random().display().to_string();
    let other = SecretKey::new_random().display().to_string();
    let mut a = Device::new("a", &server);
    assert!(is_ok(&sign_up_with(&mut a, "alice", "weak", Some(&key), None).await));
    let space = a.first_space();
    let (_, note) = a.engine.create_note(&space, None, None).unwrap();
    a.engine.open_note(&space, &note).unwrap();
    a.type_text(&space, &note, 0, "# Kept\nbody");
    settle(&mut [&mut a]).await;

    let mut b = Device::new("b", &server);
    let r = sign_in(&mut b, "alice", "weak").await;
    assert!(matches!(&r, OpResult::Error { code, .. } if code == "login_failed"), "{r:?}");
    let r = sign_in_with(&mut b, "alice", "weak", Some(&other)).await;
    assert!(
        matches!(&r, OpResult::Error { code, message } if code == "login_failed" && message.contains("Secret Key")),
        "{r:?}"
    );
    let r = sign_in_with(&mut b, "alice", "weak", Some("M1-not-a-key")).await;
    assert!(matches!(&r, OpResult::Error { code, .. } if code == "bad_secret_key"), "{r:?}");
    let loose = key.to_lowercase().replace('-', " ");
    assert!(is_ok(&sign_in_with(&mut b, "alice", "weak", Some(&loose)).await));
    settle(&mut [&mut a, &mut b]).await;
    assert_eq!(b.text(&space, &note), "# Kept\nbody");

    // Remove the key (same password), then add a new one.
    let op = a.op();
    a.engine.change_password(op, "weak", None, "weak", None);
    assert!(!is_ok(&wait_op(&mut a, op).await), "the current key is checked");
    let op = a.op();
    a.engine.change_password(op, "weak", Some(&key), "weak", None);
    assert!(is_ok(&wait_op(&mut a, op).await));
    let mut c = Device::new("c", &server);
    assert!(is_ok(&sign_in(&mut c, "alice", "weak").await));
    let op = c.op();
    c.engine.change_password(op, "weak", None, "weak", Some(&other));
    assert!(is_ok(&wait_op(&mut c, op).await));
    let mut d = Device::new("d", &server);
    assert!(!is_ok(&sign_in(&mut d, "alice", "weak").await));
    assert!(!is_ok(&sign_in_with(&mut d, "alice", "weak", Some(&key)).await));
    assert!(is_ok(&sign_in_with(&mut d, "alice", "weak", Some(&other)).await));
    settle(&mut [&mut d]).await;
    assert_eq!(d.text(&space, &note), "# Kept\nbody");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stay_unlocked_resumes_offline() {
    let mut server = TestServer::new(true);
    let mut a = Device::new("a", &server);
    let op = a.op();
    a.engine.sign_up(op, "alice", "pw", None, None, true);
    assert!(is_ok(&wait_op(&mut a, op).await));
    settle(&mut [&mut a]).await;
    let space = a.first_space();
    let (_, note) = a.engine.create_note(&space, None, None).unwrap();
    a.type_text(&space, &note, 0, "before reload");
    settle(&mut [&mut a]).await;
    a.engine.flush_now();
    while a.step().await {}
    let (account, username, token, key) = a.persisted.clone().expect("persisted");
    let storage = a.storage.clone();
    drop(a);

    server.kill();
    let mut a2 = Device::with_storage("a2", &server, storage);
    a2.engine.resume(account, &username, &token, &key);
    settle_for(&mut [&mut a2], 50).await;
    assert!(a2.unlocked(), "unlocked from the cache while offline");
    assert_eq!(a2.text(&space, &note), "before reload");
    a2.type_text(&space, &note, 0, "offline: ");
    settle_for(&mut [&mut a2], 50).await;
    server.start();
    settle(&mut [&mut a2]).await;
    settle(&mut [&mut a2]).await;
    assert_eq!(a2.pending(), 0);
    let mut b = Device::new("b", &server);
    assert!(is_ok(&sign_in(&mut b, "alice", "pw").await));
    assert_eq!(b.text(&space, &note), "offline: before reload");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn restore_an_old_version() {
    let server = TestServer::new(true);
    let mut a = Device::new("a", &server);
    assert!(is_ok(&sign_up(&mut a, "alice", "pw", None).await));
    let space = a.first_space();
    let (_, note) = a.engine.create_note(&space, None, None).unwrap();
    a.engine.open_note(&space, &note).unwrap();
    a.type_text(&space, &note, 0, "first draft");
    settle(&mut [&mut a]).await;
    a.advance(10 * 60 * 1000);
    a.engine
        .apply_local(
            &space,
            &note,
            &[biko_core::doc::text::TextChange { from: 0, to: 11, insert: "rewritten".into() }],
        )
        .unwrap();
    settle(&mut [&mut a]).await;
    let op = a.op();
    a.engine.history(op, &space, Some(note));
    let OpResult::History(s) = wait_op(&mut a, op).await else { panic!() };
    assert_eq!(s.len(), 2, "{s:?}");
    let old = s.last().unwrap();
    assert_eq!(a.engine.history_preview(&space, &note, old.seq, 0).unwrap().text, "first draft");
    a.engine.restore_version(&space, &note, old.seq).unwrap();
    assert_eq!(a.text(&space, &note), "first draft");
    settle(&mut [&mut a]).await;
    let mut b = Device::new("b", &server);
    assert!(is_ok(&sign_in(&mut b, "alice", "pw").await));
    assert_eq!(b.text(&space, &note), "first draft");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_emptied_title_is_untitled_and_a_removed_one_stays() {
    use biko_core::doc::text::TextChange;
    let server = TestServer::new(true);
    let mut a = Device::new("a", &server);
    assert!(is_ok(&sign_up(&mut a, "alice", "pw", None).await));
    let space = a.first_space();
    let (_, note) = a.engine.create_note(&space, None, None).unwrap();
    a.engine.open_note(&space, &note).unwrap();
    let title = |a: &Device| a.engine.tree(&space)[0].title.clone();
    let edit = |a: &mut Device, from: usize, to: usize, insert: &str| {
        a.engine
            .apply_local(&space, &note, &[TextChange { from, to, insert: insert.into() }])
            .unwrap();
    };
    // As New note makes it: an empty title line.
    a.type_text(&space, &note, 0, "# ");
    assert_eq!(title(&a), "Untitled");
    a.type_text(&space, &note, 2, "U");
    assert_eq!(title(&a), "U");
    // Typed and taken back: Untitled again, not "U".
    edit(&mut a, 2, 3, "");
    assert_eq!(title(&a), "Untitled");
    // The title line deleted outright: the note keeps its title.
    a.type_text(&space, &note, 2, "Groceries");
    assert_eq!(title(&a), "Groceries");
    edit(&mut a, 0, 11, "");
    assert_eq!(a.text(&space, &note), "");
    assert_eq!(title(&a), "Groceries");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trash_purges_after_30_days_and_blobs_are_collected() {
    let server = TestServer::new(true);
    let mut a = Device::new("a", &server);
    assert!(is_ok(&sign_up(&mut a, "alice", "pw", None).await));
    let space = a.first_space();
    let (node, note) = a.engine.create_note(&space, None, None).unwrap();
    a.type_text(&space, &note, 0, "doomed");
    let (_, keep) = a.engine.create_note(&space, None, None).unwrap();
    let att = a
        .engine
        .add_attachment(&space, "x.bin", "application/octet-stream", &[7u8; 5000], None)
        .unwrap();
    a.type_text(&space, &keep, 0, &format!("[x](attachment:{att})"));
    settle(&mut [&mut a]).await;
    a.engine.trash_node(&space, &node).unwrap();
    // The attachment link goes away too.
    let len = a.text(&space, &keep).encode_utf16().count();
    a.engine
        .apply_local(
            &space,
            &keep,
            &[biko_core::doc::text::TextChange { from: 0, to: len, insert: "no link".into() }],
        )
        .unwrap();
    settle(&mut [&mut a]).await;
    assert_eq!(a.engine.trash(&space).len(), 1);

    let day = 24 * 3600 * 1000;
    for _ in 0..3 {
        a.advance(11 * day);
        a.engine.run_maintenance();
        settle(&mut [&mut a]).await;
    }
    assert!(a.engine.trash(&space).is_empty(), "purged");
    let db = biko_server::state::open_db(&server.data()).await.unwrap();
    let logs: (i64,) = sqlx::query_as("select count(*) from logs where space_id = ? and id = ?")
        .bind(space.0.to_vec())
        .bind(note.0.to_vec())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(logs.0, 0, "the note's log was deleted");
    let blobs: (i64,) = sqlx::query_as("select count(*) from blobs where space_id = ?")
        .bind(space.0.to_vec())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(blobs.0, 0, "the unreferenced attachment's chunks were deleted");
    assert!(a.engine.attachment_info(&space, &att).is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn quota_is_enforced() {
    let server = TestServer::with_quota(true, Some(40_000));
    let mut a = Device::new("a", &server);
    assert!(is_ok(&sign_up(&mut a, "alice", "pw", None).await));
    let space = a.first_space();
    a.engine
        .add_attachment(&space, "big", "application/octet-stream", &vec![1u8; 100_000], None)
        .unwrap();
    settle(&mut [&mut a]).await;
    assert!(a.events.iter().any(|e| matches!(
        e,
        Event::Banner { kind: biko_core::engine::BannerKind::QuotaExceeded, active: true, .. }
    )));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn signed_edits_verify_and_forged_authorship_shows() {
    use biko_core::engine::HistorySession;
    let server = TestServer::new(true);
    let mut a = Device::new("a", &server);
    let mut b = Device::new("b", &server);
    assert!(is_ok(&sign_up(&mut a, "alice", "pw", None).await));
    let op = b.op();
    b.engine.sign_up(op, "bob", "pw", None, None, true); // keeps a token for the raw upload below
    assert!(is_ok(&wait_op(&mut b, op).await));
    let op = a.op();
    let space = a.engine.create_space(op, "Shared").unwrap();
    wait_op(&mut a, op).await;
    let (_, note) = a.engine.create_note(&space, None, None).unwrap();
    a.type_text(&space, &note, 0, "from alice\n");
    settle(&mut [&mut a, &mut b]).await;
    let op = a.op();
    a.engine.add_member(op, &space, "bob", biko_core::protocol::Role::Editor);
    assert!(matches!(wait_op(&mut a, op).await, OpResult::Members(_)));
    settle(&mut [&mut a, &mut b]).await;
    b.engine.open_note(&space, &note).unwrap();
    b.type_text(&space, &note, 0, "from bob\n");
    settle(&mut [&mut a, &mut b]).await;

    let history = |d: &mut Device| {
        let op = d.op();
        d.engine.history(op, &space, Some(note));
        op
    };
    let sessions = |r: OpResult| -> Vec<HistorySession> {
        let OpResult::History(s) = r else { panic!("{r:?}") };
        s
    };
    for d in [&mut a, &mut b] {
        let op = history(d);
        let s = sessions(wait_op(d, op).await);
        let names: Vec<&str> = s.iter().map(|s| s.author_name.as_str()).collect();
        assert!(names.contains(&"alice") && names.contains(&"bob"), "{names:?} {s:?}");
        assert!(s.iter().all(|s| s.verified), "{s:?}");
    }

    // The server refuses an append that isn't signed by the uploader.
    let token = b.persisted.as_ref().unwrap().2.clone();
    let db = biko_server::state::open_db(&server.data()).await.unwrap();
    let (sealed,): (Vec<u8>,) = sqlx::query_as(
        "select sealed from entries where space_id = ? and log_id = ? order by seq desc limit 1",
    )
    .bind(space.0.to_vec())
    .bind(note.0.to_vec())
    .fetch_one(&db)
    .await
    .unwrap();
    let body = biko_core::protocol::AppendReq {
        entries: vec![biko_core::protocol::NewEntry {
            client_id: biko_core::ids::ClientEntryId([7; 16]),
            sealed: sealed.clone(),
            sig: vec![0; 64],
        }],
    };
    let r = reqwest::Client::new()
        .post(format!("http://{}/v1/spaces/{space}/logs/{note}/entries", server.base()))
        .bearer_auth(&token)
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 422);
    assert!(r.text().await.unwrap().contains("bad_signature"));

    // A malicious server re-attributes bob's entry to alice. A new device of
    // alice's shows that edit as unverified, apart from her real ones.
    let (seq, sig): (i64, Vec<u8>) = sqlx::query_as(
        "select seq, sig from entries where space_id = ? and log_id = ? order by seq desc limit 1",
    )
    .bind(space.0.to_vec())
    .bind(note.0.to_vec())
    .fetch_one(&db)
    .await
    .unwrap();
    let alice = a.engine.account_id().unwrap();
    let cursor: (i64,) =
        sqlx::query_as("update spaces set cursor = cursor + 1 where id = ? returning cursor")
            .bind(space.0.to_vec())
            .fetch_one(&db)
            .await
            .unwrap();
    sqlx::query("update logs set head_seq = ?, changed_cursor = ? where space_id = ? and id = ?")
        .bind(seq + 1)
        .bind(cursor.0)
        .bind(space.0.to_vec())
        .bind(note.0.to_vec())
        .execute(&db)
        .await
        .unwrap();
    sqlx::query(
        "insert into entries (space_id, log_id, seq, client_id, account_id, sealed, sig, created_at) values (?, ?, ?, ?, ?, ?, ?, 0)",
    )
    .bind(space.0.to_vec())
    .bind(note.0.to_vec())
    .bind(seq + 1)
    .bind(vec![8u8; 16])
    .bind(alice.0.to_vec())
    .bind(&sealed)
    .bind(&sig)
    .execute(&db)
    .await
    .unwrap();
    let mut c = Device::new("c", &server);
    assert!(is_ok(&sign_in(&mut c, "alice", "pw").await));
    settle(&mut [&mut c]).await;
    let op = history(&mut c);
    let s = sessions(wait_op(&mut c, op).await);
    let unverified: Vec<_> = s.iter().filter(|s| !s.verified).collect();
    assert_eq!(unverified.len(), 1, "{s:?}");
    assert_eq!(unverified[0].author_name, "alice");
    assert_eq!(unverified[0].seq, (seq + 1) as u64);
    assert!(s.iter().filter(|s| s.verified).count() >= 2, "{s:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unreadable_cached_logs_are_rebuilt_from_the_server() {
    let server = TestServer::new(true);
    let mut a = Device::new("a", &server);
    let op = a.op();
    a.engine.sign_up(op, "alice", "pw", None, None, true);
    assert!(is_ok(&wait_op(&mut a, op).await));
    settle(&mut [&mut a]).await;
    let space = a.first_space();
    // Another device writes while `a` is offline; `a` then catches up, so its
    // cursor equals the server's and the server has nothing to announce.
    let mut b = Device::new("b", &server);
    assert!(is_ok(&sign_in(&mut b, "alice", "pw").await));
    settle(&mut [&mut a, &mut b]).await;
    a.go_offline();
    let (_, note) = b.engine.create_note(&space, None, None).unwrap();
    b.engine.open_note(&space, &note).unwrap();
    b.type_text(&space, &note, 0, "# Survives\nthe cache");
    settle(&mut [&mut b]).await;
    a.go_online();
    for _ in 0..3 {
        settle(&mut [&mut a, &mut b]).await;
        a.advance(10_000);
    }
    assert_eq!(a.text(&space, &note), "# Survives\nthe cache");
    let (account, username, token, key) = a.persisted.clone().expect("persisted");
    // Locking writes everything out, cursors included: the cache is current.
    a.engine.lock_keeping_session();
    while a.step().await {}
    let mut storage = a.storage.clone();
    drop(a);

    // Every cached log record becomes unreadable (as after a format change);
    // the space records, with their sync cursors, stay.
    let mut broken = 0;
    for (k, v) in storage.iter_mut() {
        if k.contains("/log/") {
            let last = v.len() - 1;
            v[last] ^= 0xff;
            broken += 1;
        }
    }
    assert!(broken >= 3, "settings, index and note logs: {broken}");
    let mut a2 = Device::with_storage("a2", &server, storage);
    a2.engine.resume(account, &username, &token, &key);
    settle(&mut [&mut a2]).await;
    settle(&mut [&mut a2]).await;
    assert!(a2.unlocked());
    assert_eq!(
        a2.engine.spaces().iter().find(|s| s.id == space).map(|s| s.name.clone()),
        Some("Notes".into())
    );
    assert_eq!(a2.engine.tree(&space).len(), 1, "the index came back");
    assert_eq!(a2.text(&space, &note), "# Survives\nthe cache");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_log_missing_from_a_current_cache_is_fetched_again() {
    let server = TestServer::new(true);
    let mut a = Device::new("a", &server);
    let op = a.op();
    a.engine.sign_up(op, "alice", "pw", None, None, true);
    assert!(is_ok(&wait_op(&mut a, op).await));
    let space = a.first_space();
    let mut b = Device::new("b", &server);
    assert!(is_ok(&sign_in(&mut b, "alice", "pw").await));
    settle(&mut [&mut a, &mut b]).await;
    a.go_offline();
    let (_, note) = b.engine.create_note(&space, None, None).unwrap();
    b.engine.open_note(&space, &note).unwrap();
    b.type_text(&space, &note, 0, "kept on the server");
    settle(&mut [&mut b]).await;
    a.go_online();
    for _ in 0..3 {
        settle(&mut [&mut a, &mut b]).await;
        a.advance(10_000);
    }
    let (account, username, token, key) = a.persisted.clone().expect("persisted");
    a.engine.lock_keeping_session();
    while a.step().await {}
    // The note's record is simply gone (a cleared row, a partial copy): nothing
    // unreadable to notice, and the space's cursor is current.
    let mut storage = a.storage.clone();
    let before = storage.len();
    storage.retain(|k, _| !k.ends_with(&format!("/{note}")));
    assert_eq!(storage.len(), before - 1);
    let mut a2 = Device::with_storage("a2", &server, storage);
    a2.engine.resume(account, &username, &token, &key);
    settle(&mut [&mut a2]).await;
    settle(&mut [&mut a2]).await;
    assert_eq!(a2.text(&space, &note), "kept on the server");
}

async fn keys_in_db(
    db: &sqlx::SqlitePool,
    account: &biko_core::ids::AccountId,
) -> biko_core::crypto::identity::KeyBundle {
    let (kb,): (Vec<u8>,) = sqlx::query_as("select key_bundle from accounts where id = ?")
        .bind(account.0.to_vec())
        .fetch_one(db)
        .await
        .unwrap();
    biko_core::crypto::identity::KeyBundle::from_bytes(&kb).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_space_key_the_owner_didnt_sign_is_never_used() {
    use biko_core::crypto::{Key32, hpke, identity::Identity};
    let server = TestServer::new(true);
    let mut a = Device::new("a", &server);
    let mut b = Device::new("b", &server);
    assert!(is_ok(&sign_up(&mut a, "alice", "pw", None).await));
    assert!(is_ok(&sign_up(&mut b, "bob", "pw", None).await));
    let op = a.op();
    let space = a.engine.create_space(op, "Shared").unwrap();
    wait_op(&mut a, op).await;
    let (_, note) = a.engine.create_note(&space, None, None).unwrap();
    a.type_text(&space, &note, 0, "hello\n");
    let op = a.op();
    a.engine.add_member(op, &space, "bob", biko_core::protocol::Role::Editor);
    assert!(matches!(wait_op(&mut a, op).await, OpResult::Members(_)));
    settle(&mut [&mut a, &mut b]).await;
    assert_eq!(b.text(&space, &note), "hello\n");

    // The server plants epoch 1 for bob: a key it chose, sealed to bob's real
    // public key, "signed" by a key of its own.
    let db = biko_server::state::open_db(&server.data()).await.unwrap();
    let bob = b.engine.account_id().unwrap();
    let kb = keys_in_db(&db, &bob).await;
    let planted = Key32::new_random();
    let sealed =
        hpke::seal_space_key(&kb.x25519_public, &space, 1, &planted, &mut rand_core::OsRng)
            .unwrap();
    let forger = Identity::generate(&mut rand_core::OsRng);
    let sig = biko_core::crypto::identity::sign_keyring(&forger, &space, 1, &bob, &sealed);
    sqlx::query(
        "insert into keyring (space_id, account_id, epoch, sealed, sig) values (?, ?, 1, ?, ?)",
    )
    .bind(space.0.to_vec())
    .bind(bob.0.to_vec())
    .bind(&sealed)
    .bind(&sig)
    .execute(&db)
    .await
    .unwrap();
    sqlx::query("update spaces set current_epoch = 1 where id = ?")
        .bind(space.0.to_vec())
        .execute(&db)
        .await
        .unwrap();
    let op = b.op();
    b.engine.refresh(op);
    wait_op(&mut b, op).await;
    settle(&mut [&mut a, &mut b]).await;

    // Bob keeps writing under epoch 0, the key alice gave him.
    b.engine.open_note(&space, &note).unwrap();
    b.type_text(&space, &note, 0, "still private ");
    settle(&mut [&mut a, &mut b]).await;
    let (last,): (Vec<u8>,) = sqlx::query_as(
        "select sealed from entries where space_id = ? and log_id = ? order by seq desc limit 1",
    )
    .bind(space.0.to_vec())
    .bind(note.0.to_vec())
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(biko_core::crypto::sealed_epoch(&last).unwrap(), 0, "the planted key wasn't used");
    assert!(a.text(&space, &note).starts_with("still private"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn sharing_and_rotation_refuse_keys_that_arent_the_pinned_ones() {
    use biko_core::crypto::identity::{Identity, KeyBundle};
    let server = TestServer::new(true);
    let mut a = Device::new("a", &server);
    let mut b = Device::new("b", &server);
    let mut c = Device::new("c", &server);
    assert!(is_ok(&sign_up(&mut a, "alice", "pw", None).await));
    assert!(is_ok(&sign_up(&mut b, "bob", "pw", None).await));
    assert!(is_ok(&sign_up(&mut c, "carol", "pw", None).await));
    let op = a.op();
    let first = a.engine.create_space(op, "First").unwrap();
    wait_op(&mut a, op).await;
    let op = a.op();
    a.engine.add_member(op, &first, "bob", biko_core::protocol::Role::Editor);
    assert!(matches!(wait_op(&mut a, op).await, OpResult::Members(_)));
    settle(&mut [&mut a, &mut b]).await;
    let db = biko_server::state::open_db(&server.data()).await.unwrap();

    // The server slips carol into the space: rotating after removing bob
    // won't seal the new key to someone alice never added.
    let carol = c.engine.account_id().unwrap();
    sqlx::query(
        "insert into members (space_id, account_id, role, added_at) values (?, ?, 'editor', 0)",
    )
    .bind(first.0.to_vec())
    .bind(carol.0.to_vec())
    .execute(&db)
    .await
    .unwrap();
    let bob = b.engine.account_id().unwrap();
    let op = a.op();
    a.engine.remove_member(op, &first, &bob);
    let r = wait_op(&mut a, op).await;
    assert!(
        matches!(&r, OpResult::Error { code, message } if code == "key_changed" && message.contains("carol")),
        "{r:?}"
    );
    let (epochs,): (i64,) = sqlx::query_as("select max(epoch) from keyring where space_id = ?")
        .bind(first.0.to_vec())
        .fetch_one(&db)
        .await
        .unwrap();
    assert_eq!(epochs, 0, "no key went to carol");

    // The server swaps bob's keys: sharing another space with him is refused.
    let fake = Identity::generate(&mut rand_core::OsRng);
    let mut kb = keys_in_db(&db, &bob).await;
    kb.x25519_public = fake.x25519_public();
    kb.ed25519_public = fake.ed25519_public();
    sqlx::query("update accounts set key_bundle = ? where id = ?")
        .bind(KeyBundle::to_bytes(&kb))
        .bind(bob.0.to_vec())
        .execute(&db)
        .await
        .unwrap();
    let op = a.op();
    let second = a.engine.create_space(op, "Second").unwrap();
    wait_op(&mut a, op).await;
    let op = a.op();
    a.engine.add_member(op, &second, "bob", biko_core::protocol::Role::Editor);
    let r = wait_op(&mut a, op).await;
    assert!(matches!(&r, OpResult::Error { code, .. } if code == "key_changed"), "{r:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_session_token_alone_cant_change_the_password() {
    let server = TestServer::new(true);
    let mut a = Device::new("a", &server);
    let op = a.op();
    a.engine.sign_up(op, "alice", "pw", None, None, true);
    assert!(is_ok(&wait_op(&mut a, op).await));
    let token = a.persisted.as_ref().unwrap().2.clone();
    // Someone with the token tries to replace the password directly.
    let r = reqwest::Client::new()
        .post(format!("http://{}/v1/auth/password/start", server.base()))
        .bearer_auth(&token)
        .json(&serde_json::json!({ "registration_request": "AAAA" }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), 403);
    let op = a.op();
    a.engine.change_password(op, "pw", None, "pw2", None);
    let r = wait_op(&mut a, op).await;
    assert!(is_ok(&r), "{r:?}");
    let mut b = Device::new("b", &server);
    assert!(is_ok(&sign_in(&mut b, "alice", "pw2").await));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn console_activity_pins_versions_and_copies() {
    let server = TestServer::new(true);
    let mut a = Device::new("a", &server);
    let mut b = Device::new("b", &server);
    assert!(is_ok(&sign_up(&mut a, "alice", "pw", None).await));
    assert!(is_ok(&sign_up(&mut b, "bob", "pw", None).await));
    let op = a.op();
    let space = a.engine.create_space(op, "Team").unwrap();
    wait_op(&mut a, op).await;
    let (node, note) = a.engine.create_note(&space, None, None).unwrap();
    a.type_text(&space, &note, 0, "# Plan\nfrom alice\n");
    let op = a.op();
    a.engine.add_member(op, &space, "bob", biko_core::protocol::Role::Editor);
    assert!(matches!(wait_op(&mut a, op).await, OpResult::Members(_)));
    settle(&mut [&mut a, &mut b]).await;

    let row = |d: &Device| d.engine.tree(&space).into_iter().find(|i| i.id == node).unwrap();
    let alice = a.engine.account_id().unwrap();
    let bob = b.engine.account_id().unwrap();

    let r = row(&b);
    assert_eq!(r.changed_by, Some(alice));
    assert_eq!(r.changed_by_name.as_deref(), Some("alice"));
    assert!(!r.changed_by_me && r.unread && r.changed_at > 0);
    let r = row(&a);
    assert!(r.changed_by_me && !r.unread);

    // Opening it is looking at it; the seen mark follows bob's account.
    b.engine.open_note(&space, &note).unwrap();
    b.engine.close_note(&space, &note);
    assert!(!row(&b).unread);
    settle(&mut [&mut a, &mut b]).await;
    let mut b2 = Device::new("b2", &server);
    assert!(is_ok(&sign_in(&mut b2, "bob", "pw").await));
    settle(&mut [&mut a, &mut b, &mut b2]).await;
    assert!(!row(&b2).unread, "seen syncs across bob's devices");

    // A change by alice makes it unread again; bob's own changes never do.
    a.type_text(&space, &note, a.text(&space, &note).encode_utf16().count(), "more\n");
    settle(&mut [&mut a, &mut b]).await;
    assert!(row(&b).unread);
    b.engine.open_note(&space, &note).unwrap();
    b.type_text(&space, &note, b.text(&space, &note).encode_utf16().count(), "from bob\n");
    b.engine.close_note(&space, &note);
    settle(&mut [&mut a, &mut b]).await;
    let r = row(&b);
    assert!(!r.unread && r.changed_by == Some(bob));
    let r = row(&a);
    assert!(r.unread && r.changed_by_name.as_deref() == Some("bob"));

    let lines = a.engine.blame(&space, &note).unwrap();
    let who: Vec<Option<&str>> = lines.iter().map(|l| l.name.as_deref()).collect();
    assert_eq!(who, vec![Some("alice"), Some("alice"), Some("alice"), Some("bob"), None]);
    assert!(lines[0].me && !lines[3].me);

    // Pins follow the account, not the device, and skip what's in the trash.
    b.engine.pin_node(&space, &node).unwrap();
    let (folder_note, _) = b.engine.create_note(&space, None, None).unwrap();
    b.engine.pin_node(&space, &folder_note).unwrap();
    b.engine.move_pin(&space, &folder_note, 0).unwrap();
    settle(&mut [&mut a, &mut b, &mut b2]).await;
    assert_eq!(b2.engine.pins(&space), vec![folder_note.clone(), node.clone()]);
    assert!(a.engine.pins(&space).is_empty(), "pins are personal");
    b.engine.trash_node(&space, &folder_note).unwrap();
    assert_eq!(b.engine.pins(&space), vec![node.clone()]);

    // Named versions end their session and carry line counts.
    let op = a.op();
    a.engine.history(op, &space, Some(note));
    let OpResult::History(s) = wait_op(&mut a, op).await else { panic!() };
    // Alice wrote both of her edits within five minutes: one session.
    let first = s.iter().find(|x| x.author == alice).unwrap().clone();
    assert_eq!((first.added, first.removed, first.entries), (3, 0, 2), "{s:?}");
    a.engine.name_version(&space, &note, first.seq, "Before bob").unwrap();
    settle(&mut [&mut a, &mut b]).await;
    let op = b.op();
    b.engine.history(op, &space, Some(note));
    let OpResult::History(s) = wait_op(&mut b, op).await else { panic!() };
    let named = s.iter().find(|x| x.name.as_deref() == Some("Before bob")).expect("named");
    assert_eq!(named.seq, first.seq);
    let newest = &s[0];
    assert_eq!((newest.author, newest.added, newest.removed), (bob, 1, 0));
    let p = b.engine.history_preview(&space, &note, newest.seq, newest.first_seq - 1).unwrap();
    assert_eq!(p.sections.len(), 1, "{:?}", p.sections);

    let (copy, copy_log) = a.engine.duplicate_note(&space, &node).unwrap();
    assert!(a.text(&space, &copy_log).starts_with("# Plan copy\nfrom alice\n"));
    let order: Vec<String> = a.engine.tree(&space).into_iter().map(|i| i.id).collect();
    let at = order.iter().position(|i| *i == node).unwrap();
    assert_eq!(order[at + 1], copy);
    let stats = a.engine.note_stats(&space, &[copy_log]);
    assert_eq!(stats[0].words, 7);
    assert_eq!(stats[0].preview, "from alice more from bob");
    let (_, made) =
        a.engine.create_note_with_text(&space, None, None, "# Venue ideas\n\n").unwrap();
    settle(&mut [&mut a, &mut b]).await;
    assert_eq!(b.text(&space, &made), "# Venue ideas\n\n");
    assert!(b.engine.tree(&space).iter().any(|i| i.title == "Venue ideas"));
}

// ------------------------------------------------------------ in process

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_folder_is_served_by_one_process_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let first = Embedded::open(dir.path()).await.unwrap();
    let second = Embedded::open(dir.path()).await;
    assert!(matches!(second, Err(OpenError::Locked(_))), "locked: {:?}", second.err());
    let info = first.request(Method::Get, "/v1/info", None, HttpBody::Empty).await;
    let (status, body) = info.expect("the first still answers");
    assert_eq!(status, 200);
    let info: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(info["open_signup"], true);
    let missing = first.request(Method::Get, "/v1/nothing", None, HttpBody::Empty).await;
    assert_eq!(missing.unwrap().0, 404);
    // A clean stop unlocks the folder, and so does a crash.
    first.shutdown().await;
    drop(Embedded::open(dir.path()).await.unwrap());
    Embedded::open(dir.path()).await.unwrap().shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_clean_shutdown_checkpoints_and_the_session_carries_on() {
    let mut server = TestServer::in_process();
    let mut a = Device::new("a", &server);
    assert!(is_ok(&sign_up(&mut a, "alice", "pw", None).await));
    let space = a.first_space();
    let (_, note) = a.engine.create_note(&space, None, None).unwrap();
    a.engine.open_note(&space, &note).unwrap();
    a.type_text(&space, &note, 0, "before the quit\n");
    // Typed and handed over, not yet acknowledged: the app quits right away.
    a.engine.flush_now();
    while a.step().await {}
    server.shutdown().await;
    let wal = server.data().join("biko.db-wal");
    assert!(
        std::fs::metadata(&wal).map(|m| m.len() == 0).unwrap_or(true),
        "closing the pool checkpointed the WAL"
    );
    settle_for(&mut [&mut a], 30).await;

    server.start();
    let end = a.text(&space, &note).encode_utf16().count();
    a.type_text(&space, &note, end, "after the relaunch\n");
    settle(&mut [&mut a]).await;
    settle(&mut [&mut a]).await;
    assert_eq!(a.pending(), 0);
    assert!(a.unlocked(), "the same session, still good");
    assert!(
        !a.events.iter().any(|e| matches!(e, Event::Banner { active: true, .. })),
        "no banners: {:?}",
        a.events.iter().filter(|e| matches!(e, Event::Banner { .. })).collect::<Vec<_>>()
    );

    let mut b = Device::new("b", &server);
    assert!(is_ok(&sign_in(&mut b, "alice", "pw").await));
    settle(&mut [&mut a, &mut b]).await;
    assert_eq!(b.text(&space, &note), "before the quit\nafter the relaunch\n");
}

both!(idle_sessions_expire_only_on_a_real_server);
async fn idle_sessions_expire_only_on_a_real_server(kind: Kind) {
    let server = TestServer::of(kind);
    let mut a = Device::new("a", &server);
    let op = a.op();
    a.engine.sign_up(op, "alice", "pw", None, None, true);
    assert!(is_ok(&wait_op(&mut a, op).await));
    settle(&mut [&mut a]).await;
    let token = a.persisted.clone().expect("kept").2;
    assert_eq!(server.get_status("/v1/me", &token).await, 200);
    // Nobody has used the session for a year.
    let db = biko_server::state::open_db(&server.data()).await.unwrap();
    sqlx::query("update sessions set last_seen_at = 0").execute(&db).await.unwrap();
    db.close().await;
    let want = match kind {
        Kind::Network => 401,
        Kind::InProcess => 200,
    };
    assert_eq!(server.get_status("/v1/me", &token).await, want);
}

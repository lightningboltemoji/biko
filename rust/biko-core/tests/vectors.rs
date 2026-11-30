//! Test vectors (spec/envelope.md §10). Every value comes from fixed seeds, so
//! the vectors are reproducible. `BIKO_BLESS=1 cargo test --test vectors`
//! rewrites spec/vectors/ after an intended change.

use biko_core::crypto::envelope::{Padding, open, seal};
use biko_core::crypto::identity::{Identity, KeyBundle};
use biko_core::crypto::kdf::{self, AccountKeys, EpochKeys};
use biko_core::crypto::{Key32, ad, hpke, pad};
use biko_core::ids::{AccountId, AttachmentId, BlobId, LogId, SpaceId};
use biko_core::payload::{
    ChunkRef, EntryBody, EntryPayload, SnapshotBody, SnapshotPayload, encode,
};
use rand::SeedableRng;
use rand::rngs::StdRng;
use serde_json::{Value, json};
use std::path::PathBuf;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../spec/vectors")
}

/// Compares with the committed file, or writes it when blessing.
fn check(name: &str, v: Value) {
    let path = dir().join(format!("{name}.json"));
    let text = serde_json::to_string_pretty(&v).unwrap() + "\n";
    if std::env::var("BIKO_BLESS").is_ok() {
        std::fs::create_dir_all(dir()).unwrap();
        std::fs::write(&path, &text).unwrap();
        return;
    }
    assert!(path.exists(), "{name}.json is missing; run with BIKO_BLESS=1 to write it");
    let committed = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        committed, text,
        "{name}.json differs from the code; bless only if the change is intended"
    );
}

const SPACE: SpaceId = SpaceId([0x11; 16]);
const LOG: LogId = LogId([0x22; 16]);
const ACCOUNT: AccountId = AccountId([0x33; 16]);
const SET: AttachmentId = AttachmentId([0x44; 16]);

#[test]
fn padding() {
    let padme: Vec<Value> = [0usize, 1, 2, 9, 100, 979, 1000, 4096, 65_536, 1_048_580]
        .iter()
        .map(|&l| json!({ "len": l, "padme": pad::padme(l) }))
        .collect();
    let entries: Vec<Value> = [0usize, 207, 208, 975, 976, 65_487]
        .iter()
        .map(|&l| json!({ "payload_len": l, "sealed_len": pad::entry_padded_len(l).map(|p| p + 45) }))
        .collect();
    let blobs: Vec<Value> = [0usize, 1, 975, 976, 100_000, pad::CHUNK_PAYLOAD]
        .iter()
        .map(|&l| json!({ "payload_len": l, "sealed_len": pad::blob_padded_len(l) + 45 }))
        .collect();
    check("padding", json!({ "padme": padme, "entry": entries, "blob": blobs }));
}

#[test]
fn derivations() {
    let export_key = [0x55u8; 64];
    let account_key = Key32::from_bytes([0x66; 32]);
    let space_key = Key32::from_bytes([0x77; 32]);
    let a = AccountKeys::derive(&account_key);
    let e = EpochKeys::derive(&space_key);
    check(
        "derivations",
        json!({
            "export_key": hex(&export_key),
            "account_key": hex(account_key.expose()),
            "space_key": hex(space_key.expose()),
            "password_wrap_key": hex(kdf::password_wrap_key(&export_key).expose()),
            "identity_key": hex(a.identity.expose()),
            "device_label_key": hex(a.device_label.expose()),
            "cache_key": hex(a.cache.expose()),
            "settings_space_id": hex(&kdf::settings_space_id(&account_key).0),
            "content_key": hex(e.content.expose()),
            "presence_key": hex(e.presence.expose()),
            "index_log_id": hex(&kdf::index_log_id(&space_key).0),
        }),
    );
}

#[test]
fn associated_data() {
    check(
        "associated_data",
        json!({
            "space_id": hex(&SPACE.0), "log_id": hex(&LOG.0), "account_id": hex(&ACCOUNT.0), "attachment_id": hex(&SET.0),
            "account_key": hex(&ad::account_key(&ACCOUNT)),
            "identity": hex(&ad::identity(&ACCOUNT)),
            "device_label": hex(&ad::device_label(&ACCOUNT, &biko_core::ids::SessionId([9; 16]))),
            "entry_epoch_2": hex(&ad::entry(&SPACE, &LOG, 2)),
            "snapshot_seq_500_epoch_2": hex(&ad::snapshot(&SPACE, &LOG, 500, 2)),
            "chunk_3": hex(&ad::chunk(&SPACE, &SET, 3)),
            "presence_epoch_2": hex(&ad::presence(&SPACE, &LOG, 2)),
            "cache_record": hex(&ad::cache(&ACCOUNT, "a/x/log/y/z")),
        }),
    );
}

#[test]
fn envelopes() {
    let key = Key32::from_bytes([0x88; 32]);
    let mut cases = Vec::new();
    for (i, (payload, padding, epoch)) in [
        (&b"hello"[..], Padding::Entry, 2u32),
        (&b""[..], Padding::Blob, 0),
        (&[0x99u8; 32][..], Padding::None, 0),
    ]
    .into_iter()
    .enumerate()
    {
        let mut rng = StdRng::seed_from_u64(100 + i as u64);
        let associated = ad::entry(&SPACE, &LOG, epoch);
        let sealed = seal(&key, epoch, &associated, payload, padding, &mut rng).unwrap();
        assert_eq!(open(&key, &associated, &sealed).unwrap(), payload);
        cases.push(json!({
            "key": hex(key.expose()),
            "epoch": epoch,
            "padding": format!("{padding:?}"),
            "associated_data": hex(&associated),
            "nonce": hex(&sealed[5..29]),
            "payload": hex(payload),
            "sealed": hex(&sealed),
            "sealed_len": sealed.len(),
        }));
    }
    check("envelope", json!(cases));
}

#[test]
fn space_key_hpke() {
    let mut rng = StdRng::seed_from_u64(200);
    let secret = [0x12u8; 32];
    let public = hpke::x25519_public(&secret).unwrap();
    let space_key = Key32::from_bytes([0x77; 32]);
    let sealed = hpke::seal_space_key(&public, &SPACE, 1, &space_key, &mut rng).unwrap();
    assert_eq!(hpke::open_space_key(&secret, &SPACE, 1, &sealed).unwrap(), space_key);
    check(
        "hpke_space_key",
        json!({
            "recipient_secret": hex(&secret),
            "recipient_public": hex(&public),
            "space_id": hex(&SPACE.0),
            "epoch": 1,
            "space_key": hex(space_key.expose()),
            "sealed": hex(&sealed),
        }),
    );
}

#[test]
fn payloads_and_key_bundle() {
    let entry = EntryPayload {
        v: 1,
        author: ACCOUNT,
        at: 1_763_700_000_000,
        body: EntryBody::Update(vec![1, 2, 3]),
    };
    let chunked = EntryPayload {
        v: 1,
        author: ACCOUNT,
        at: 1_763_700_000_000,
        body: EntryBody::Chunked(ChunkRef {
            id: SET,
            key: [0xaa; 32],
            len: 70_000,
            chunks: vec![BlobId([0xbb; 32])],
        }),
    };
    let snapshot =
        SnapshotPayload { v: 1, covered_seq: 500, body: SnapshotBody::Inline(vec![9, 9]) };
    let mut rng = StdRng::seed_from_u64(300);
    let identity = Identity::generate(&mut rng);
    let account_key = Key32::random(&mut rng);
    let pw = Key32::random(&mut rng);
    let kb = KeyBundle::create(&ACCOUNT, &account_key, &pw, &identity, &mut rng).unwrap();
    assert_eq!(kb.unwrap_account_key(&ACCOUNT, &pw).unwrap(), account_key);
    check(
        "payloads",
        json!({
            "entry_update": hex(&encode(&entry)),
            "entry_chunked": hex(&encode(&chunked)),
            "snapshot_inline": hex(&encode(&snapshot)),
            "key_bundle": {
                "account_id": hex(&ACCOUNT.0),
                "account_key": hex(account_key.expose()),
                "password_wrap_key": hex(pw.expose()),
                "x25519_public": hex(&identity.x25519_public()),
                "ed25519_public": hex(&identity.ed25519_public()),
                "encoded": hex(&kb.to_bytes()),
            },
        }),
    );
}

#[test]
fn secret_key() {
    use biko_core::crypto::secret_key::{SecretKey, password_input};
    let cases: Vec<Value> = [[0u8; 16], [0xff; 16], *b"biko secret key!"]
        .iter()
        .map(|b| {
            let k = SecretKey::from_bytes(*b);
            let shown = k.display().to_string();
            assert_eq!(SecretKey::parse(&shown).unwrap(), k);
            json!({
                "key": hex(b),
                "display": shown,
                "password": "correct horse",
                "opaque_input": hex(&password_input("correct horse", Some(&k))),
            })
        })
        .collect();
    check(
        "secret_key",
        json!({
            "note": "spec/envelope.md §4.1. Without a key, the OPAQUE input is the UTF-8 password.",
            "info": "biko/v1/opaque-password",
            "cases": cases,
        }),
    );
}

#[test]
fn entry_signature() {
    use biko_core::crypto::identity::{entry_hash, entry_sig_message, verify_entry};
    let mut rng = StdRng::seed_from_u64(86);
    let id = Identity::generate(&mut rng);
    let space = SpaceId([1; 16]);
    let log = LogId([2; 16]);
    let author = AccountId([3; 16]);
    let sealed = vec![0x5a; 256];
    let hash = entry_hash(&sealed);
    let msg = entry_sig_message(&space, &log, &author, &hash);
    let sig = id.sign(&msg);
    assert!(verify_entry(&id.ed25519_public(), &space, &log, &author, &hash, &sig));
    assert!(!verify_entry(&id.ed25519_public(), &space, &LogId([9; 16]), &author, &hash, &sig));
    check(
        "entry_signature",
        json!({
            "note": "spec/envelope.md §8.6. Ed25519 is deterministic, so the signature is fixed.",
            "ed25519_public": hex(&id.ed25519_public()),
            "space_id": hex(&space.0),
            "log_id": hex(&log.0),
            "author": hex(&author.0),
            "sealed": hex(&sealed),
            "sealed_blake3": hex(&hash),
            "message": hex(&msg),
            "signature": hex(&sig),
        }),
    );
}

#[test]
fn keyring_signature() {
    use biko_core::crypto::identity::{
        entry_hash, keyring_sig_message, sign_keyring, verify_keyring,
    };
    let mut rng = StdRng::seed_from_u64(87);
    let owner = Identity::generate(&mut rng);
    let space = SpaceId([1; 16]);
    let recipient = AccountId([4; 16]);
    let sealed = vec![0x33; 80];
    let sig = sign_keyring(&owner, &space, 2, &recipient, &sealed);
    assert!(verify_keyring(&owner.ed25519_public(), &space, 2, &recipient, &sealed, &sig));
    assert!(!verify_keyring(&owner.ed25519_public(), &space, 3, &recipient, &sealed, &sig));
    assert!(!verify_keyring(
        &owner.ed25519_public(),
        &space,
        2,
        &AccountId([5; 16]),
        &sealed,
        &sig
    ));
    check(
        "keyring_signature",
        json!({
            "note": "spec/envelope.md §8.4. Ed25519 is deterministic, so the signature is fixed.",
            "ed25519_public": hex(&owner.ed25519_public()),
            "space_id": hex(&space.0),
            "epoch": 2,
            "recipient": hex(&recipient.0),
            "sealed": hex(&sealed),
            "message": hex(&keyring_sig_message(&space, 2, &recipient, &entry_hash(&sealed))),
            "signature": hex(&sig),
        }),
    );
}

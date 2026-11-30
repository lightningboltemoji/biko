//! HKDF-SHA256 derivations (spec/envelope.md §4).

use super::Key32;
use crate::ids::{LogId, SpaceId};
use hkdf::Hkdf;
use sha2::Sha256;

pub const PASSWORD_WRAP: &str = "biko/v1/password-wrap";
pub const OPAQUE_PASSWORD: &str = "biko/v1/opaque-password";
/// Domain label for entry signatures (not an HKDF info, but kept with them).
pub const ENTRY_SIG: &str = "biko/v1/entry-sig";
/// Domain label for the owner's signature on a sealed space key.
pub const KEYRING_SIG: &str = "biko/v1/keyring-sig";
pub const IDENTITY: &str = "biko/v1/identity";
pub const DEVICE_LABEL: &str = "biko/v1/device-label";
pub const LOCAL_CACHE: &str = "biko/v1/local-cache";
pub const SETTINGS_SPACE: &str = "biko/v1/settings-space";
pub const CONTENT: &str = "biko/v1/content";
pub const PRESENCE: &str = "biko/v1/presence";
pub const INDEX_LOG: &str = "biko/v1/index-log";

/// HKDF-SHA256 with no salt.
pub fn derive(ikm: &[u8], info: &str) -> Key32 {
    let mut out = [0u8; 32];
    Hkdf::<Sha256>::new(None, ikm).expand(info.as_bytes(), &mut out).expect("32 bytes is valid");
    Key32(out)
}

pub fn password_wrap_key(export_key: &[u8]) -> Key32 {
    derive(export_key, PASSWORD_WRAP)
}

pub fn settings_space_id(account_key: &Key32) -> SpaceId {
    let k = derive(account_key.expose(), SETTINGS_SPACE);
    SpaceId(k.expose()[..16].try_into().unwrap())
}

pub fn index_log_id(space_key_epoch0: &Key32) -> LogId {
    let k = derive(space_key_epoch0.expose(), INDEX_LOG);
    LogId(k.expose()[..16].try_into().unwrap())
}

/// Keys derived from one epoch's space key.
#[derive(Clone, Debug)]
pub struct EpochKeys {
    pub content: Key32,
    pub presence: Key32,
}

impl EpochKeys {
    pub fn derive(space_key: &Key32) -> EpochKeys {
        EpochKeys {
            content: derive(space_key.expose(), CONTENT),
            presence: derive(space_key.expose(), PRESENCE),
        }
    }
}

/// Keys derived from the account key.
#[derive(Clone, Debug)]
pub struct AccountKeys {
    pub identity: Key32,
    pub device_label: Key32,
    pub cache: Key32,
}

impl AccountKeys {
    pub fn derive(account_key: &Key32) -> AccountKeys {
        AccountKeys {
            identity: derive(account_key.expose(), IDENTITY),
            device_label: derive(account_key.expose(), DEVICE_LABEL),
            cache: derive(account_key.expose(), LOCAL_CACHE),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc5869_case_3_shape() {
        // RFC 5869 test case 3 (no salt, no info) via the same HKDF instance.
        let ikm = [0x0bu8; 22];
        let mut okm = [0u8; 42];
        Hkdf::<Sha256>::new(None, &ikm).expand(&[], &mut okm).unwrap();
        assert_eq!(
            hex(&okm),
            "8da4e775a563c18f715f802a063c5a31b8a11f5c5ee1879ec3454e5f3c738d2d9d201395faa4b61a96c8"
        );
    }

    #[test]
    fn labels_give_distinct_keys() {
        let k = Key32([5; 32]);
        let e = EpochKeys::derive(&k);
        let a = AccountKeys::derive(&k);
        let all = [&e.content, &e.presence, &a.identity, &a.device_label, &a.cache];
        for i in 0..all.len() {
            for j in i + 1..all.len() {
                assert_ne!(all[i], all[j]);
            }
        }
    }

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }
}

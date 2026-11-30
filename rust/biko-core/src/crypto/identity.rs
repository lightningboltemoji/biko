//! Identity keys and the key bundle the server keeps (spec/envelope.md §8.1).

use super::envelope::{Padding, open, seal};
use super::{Key32, ad, hpke, kdf};
use crate::Error;
use crate::ids::{AccountId, LogId, SpaceId};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rand_core::{CryptoRng, RngCore};
use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

/// A member's long-term keys: X25519 for receiving space keys, Ed25519 for signing.
#[derive(Clone)]
pub struct Identity {
    x25519_secret: Key32,
    ed25519_secret: Key32,
    x25519_public: [u8; 32],
    ed25519_public: [u8; 32],
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Identity").field("x25519_public", &self.x25519_public).finish()
    }
}

#[derive(Serialize, Deserialize, Zeroize)]
#[zeroize(drop)]
struct IdentitySecrets {
    x25519_secret: [u8; 32],
    ed25519_secret: [u8; 32],
}

impl Identity {
    pub fn generate(rng: &mut (impl RngCore + CryptoRng)) -> Identity {
        Identity::from_secrets(Key32::random(rng), Key32::random(rng))
            .expect("random keys are valid")
    }

    fn from_secrets(x25519_secret: Key32, ed25519_secret: Key32) -> Result<Identity, Error> {
        let x25519_public = hpke::x25519_public(x25519_secret.expose())?;
        let ed25519_public =
            SigningKey::from_bytes(ed25519_secret.expose()).verifying_key().to_bytes();
        Ok(Identity { x25519_secret, ed25519_secret, x25519_public, ed25519_public })
    }

    pub fn x25519_public(&self) -> [u8; 32] {
        self.x25519_public
    }

    pub fn ed25519_public(&self) -> [u8; 32] {
        self.ed25519_public
    }

    pub fn x25519_secret(&self) -> &[u8; 32] {
        self.x25519_secret.expose()
    }

    pub fn sign(&self, msg: &[u8]) -> [u8; 64] {
        SigningKey::from_bytes(self.ed25519_secret.expose()).sign(msg).to_bytes()
    }
}

/// What an entry's author signs (spec/envelope.md §8.6): the entry's place,
/// its author, and the BLAKE3 hash of its sealed bytes.
pub fn entry_sig_message(
    space: &SpaceId,
    log: &LogId,
    author: &AccountId,
    sealed_hash: &[u8; 32],
) -> Vec<u8> {
    let mut m = Vec::with_capacity(kdf::ENTRY_SIG.len() + 1 + 48 + 32);
    m.extend_from_slice(kdf::ENTRY_SIG.as_bytes());
    m.push(0);
    m.extend_from_slice(&space.0);
    m.extend_from_slice(&log.0);
    m.extend_from_slice(&author.0);
    m.extend_from_slice(sealed_hash);
    m
}

pub fn entry_hash(sealed: &[u8]) -> [u8; 32] {
    *blake3::hash(sealed).as_bytes()
}

/// Checks an entry signature; `sig` of any length other than 64 fails.
pub fn verify_entry(
    ed25519_public: &[u8; 32],
    space: &SpaceId,
    log: &LogId,
    author: &AccountId,
    sealed_hash: &[u8; 32],
    sig: &[u8],
) -> bool {
    let Ok(sig) = <[u8; 64]>::try_from(sig) else { return false };
    verify(ed25519_public, &entry_sig_message(space, log, author, sealed_hash), &sig)
}

/// What a space's owner signs when sealing an epoch key to a member
/// (spec/envelope.md §8.4): the space, the epoch, the recipient, and the
/// BLAKE3 hash of the sealed key.
pub fn keyring_sig_message(
    space: &SpaceId,
    epoch: u32,
    recipient: &AccountId,
    sealed_hash: &[u8; 32],
) -> Vec<u8> {
    let mut m = Vec::with_capacity(kdf::KEYRING_SIG.len() + 1 + 16 + 4 + 16 + 32);
    m.extend_from_slice(kdf::KEYRING_SIG.as_bytes());
    m.push(0);
    m.extend_from_slice(&space.0);
    m.extend_from_slice(&epoch.to_be_bytes());
    m.extend_from_slice(&recipient.0);
    m.extend_from_slice(sealed_hash);
    m
}

/// Signs a sealed space key as the space's owner.
pub fn sign_keyring(
    owner: &Identity,
    space: &SpaceId,
    epoch: u32,
    recipient: &AccountId,
    sealed: &[u8],
) -> Vec<u8> {
    owner.sign(&keyring_sig_message(space, epoch, recipient, &entry_hash(sealed))).to_vec()
}

/// Checks the owner's signature on a sealed space key.
pub fn verify_keyring(
    owner_ed25519: &[u8; 32],
    space: &SpaceId,
    epoch: u32,
    recipient: &AccountId,
    sealed: &[u8],
    sig: &[u8],
) -> bool {
    let Ok(sig) = <[u8; 64]>::try_from(sig) else { return false };
    let msg = keyring_sig_message(space, epoch, recipient, &entry_hash(sealed));
    verify(owner_ed25519, &msg, &sig)
}

pub fn verify(ed25519_public: &[u8; 32], msg: &[u8], sig: &[u8; 64]) -> bool {
    VerifyingKey::from_bytes(ed25519_public)
        .map(|k| k.verify(msg, &Signature::from_bytes(sig)).is_ok())
        .unwrap_or(false)
}

/// What the server stores for an account besides its OPAQUE record.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct KeyBundle {
    pub v: u8,
    pub x25519_public: [u8; 32],
    pub ed25519_public: [u8; 32],
    pub wrapped_account_key: Vec<u8>,
    pub wrapped_identity: Vec<u8>,
}

pub fn wrap_account_key(
    account: &AccountId,
    account_key: &Key32,
    password_wrap_key: &Key32,
    rng: &mut (impl RngCore + CryptoRng),
) -> Result<Vec<u8>, Error> {
    seal(password_wrap_key, 0, &ad::account_key(account), account_key.expose(), Padding::None, rng)
}

impl KeyBundle {
    pub fn create(
        account: &AccountId,
        account_key: &Key32,
        password_wrap_key: &Key32,
        identity: &Identity,
        rng: &mut (impl RngCore + CryptoRng),
    ) -> Result<KeyBundle, Error> {
        let secrets = IdentitySecrets {
            x25519_secret: *identity.x25519_secret.expose(),
            ed25519_secret: *identity.ed25519_secret.expose(),
        };
        let plain = postcard::to_allocvec(&secrets).map_err(|_| Error::Malformed)?;
        let identity_key = kdf::AccountKeys::derive(account_key).identity;
        let wrapped_identity =
            seal(&identity_key, 0, &ad::identity(account), &plain, Padding::None, rng)?;
        Ok(KeyBundle {
            v: 1,
            x25519_public: identity.x25519_public,
            ed25519_public: identity.ed25519_public,
            wrapped_account_key: wrap_account_key(account, account_key, password_wrap_key, rng)?,
            wrapped_identity,
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        postcard::to_allocvec(self).expect("serializable")
    }

    pub fn from_bytes(b: &[u8]) -> Result<KeyBundle, Error> {
        let kb: KeyBundle = postcard::from_bytes(b).map_err(|_| Error::Malformed)?;
        if kb.v != 1 {
            return Err(Error::Unsupported);
        }
        Ok(kb)
    }

    pub fn unwrap_account_key(
        &self,
        account: &AccountId,
        password_wrap_key: &Key32,
    ) -> Result<Key32, Error> {
        let k = open(password_wrap_key, &ad::account_key(account), &self.wrapped_account_key)?;
        Key32::from_slice(&k).ok_or(Error::Malformed)
    }

    /// Opens the identity keys and checks they match the published public keys.
    pub fn open_identity(
        &self,
        account: &AccountId,
        account_key: &Key32,
    ) -> Result<Identity, Error> {
        let identity_key = kdf::AccountKeys::derive(account_key).identity;
        let mut plain = open(&identity_key, &ad::identity(account), &self.wrapped_identity)?;
        let secrets: IdentitySecrets =
            postcard::from_bytes(&plain).map_err(|_| Error::Malformed)?;
        plain.zeroize();
        let id =
            Identity::from_secrets(Key32(secrets.x25519_secret), Key32(secrets.ed25519_secret))?;
        if id.x25519_public != self.x25519_public || id.ed25519_public != self.ed25519_public {
            return Err(Error::Crypto);
        }
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    use rand::rngs::StdRng;

    #[test]
    fn bundle_roundtrip() {
        let mut rng = StdRng::seed_from_u64(4);
        let account = AccountId::random(&mut rng);
        let account_key = Key32::random(&mut rng);
        let pw = Key32::random(&mut rng);
        let id = Identity::generate(&mut rng);
        let kb = KeyBundle::create(&account, &account_key, &pw, &id, &mut rng).unwrap();
        assert_eq!(kb.wrapped_account_key.len(), 81);
        let kb = KeyBundle::from_bytes(&kb.to_bytes()).unwrap();
        let ak = kb.unwrap_account_key(&account, &pw).unwrap();
        assert_eq!(ak, account_key);
        let id2 = kb.open_identity(&account, &ak).unwrap();
        assert_eq!(id2.x25519_public(), id.x25519_public());
        assert!(kb.unwrap_account_key(&AccountId::random(&mut rng), &pw).is_err());
        assert!(kb.unwrap_account_key(&account, &Key32::random(&mut rng)).is_err());

        let sig = id2.sign(b"msg");
        assert!(verify(&id.ed25519_public(), b"msg", &sig));
        assert!(!verify(&id.ed25519_public(), b"msh", &sig));
    }
}

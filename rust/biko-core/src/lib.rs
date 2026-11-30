//! biko-core: everything that must behave the same on every platform.
//!
//! Crypto and envelope formats, OPAQUE, the CRDT documents, protocol types and
//! the sans-IO sync engine. No I/O happens here: hosts perform the effects the
//! engine asks for and feed the results back in.

pub mod crypto;
pub mod doc;
pub mod engine;
pub mod export;
pub mod ids;
pub mod markdown;
pub mod opaque;
pub mod outline;
pub mod payload;
pub mod protocol;
pub mod template;

pub use ids::{AccountId, AttachmentId, BlobId, ClientEntryId, LogId, SessionId, SpaceId};

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum Error {
    #[error("malformed data")]
    Malformed,
    #[error("decryption or verification failed")]
    Crypto,
    #[error("unsupported version")]
    Unsupported,
    #[error("too large")]
    TooLarge,
    #[error("invalid identifier")]
    BadId,
    #[error("wrong username or password")]
    WrongPassword,
    #[error("{0}")]
    Other(String),
}

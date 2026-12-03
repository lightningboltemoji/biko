use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rand_core::{CryptoRng, RngCore};
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

pub fn b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn unb64(s: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(s).ok()
}

macro_rules! fixed_id {
    ($(#[$m:meta])* $name:ident, $len:expr) => {
        $(#[$m])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
        pub struct $name(pub [u8; $len]);

        impl $name {
            pub const LEN: usize = $len;

            pub fn random(rng: &mut (impl RngCore + CryptoRng)) -> Self {
                let mut b = [0u8; $len];
                rng.fill_bytes(&mut b);
                $name(b)
            }

            pub fn new_random() -> Self {
                Self::random(&mut rand_core::OsRng)
            }

            pub fn from_slice(s: &[u8]) -> Option<Self> {
                <[u8; $len]>::try_from(s).ok().map($name)
            }

            pub fn as_bytes(&self) -> &[u8; $len] {
                &self.0
            }

            pub fn to_b64(&self) -> String {
                b64(&self.0)
            }

            pub fn from_b64(s: &str) -> Option<Self> {
                unb64(s).and_then(|v| Self::from_slice(&v))
            }

            pub fn to_hex(&self) -> String {
                self.0.iter().map(|b| format!("{b:02x}")).collect()
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.to_b64())
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.to_b64())
            }
        }

        impl std::str::FromStr for $name {
            type Err = crate::Error;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Self::from_b64(s).ok_or(crate::Error::BadId)
            }
        }

        impl Serialize for $name {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                if s.is_human_readable() {
                    s.serialize_str(&self.to_b64())
                } else {
                    s.serialize_bytes(&self.0)
                }
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let v = if d.is_human_readable() {
                    d.deserialize_str(BytesVisitor)?
                } else {
                    d.deserialize_bytes(BytesVisitor)?
                };
                Self::from_slice(&v).ok_or_else(|| de::Error::invalid_length(v.len(), &stringify!($len)))
            }
        }
    };
}

fixed_id!(AccountId, 16);
fixed_id!(SpaceId, 16);
fixed_id!(LogId, 16);
fixed_id!(AttachmentId, 16);
fixed_id!(ClientEntryId, 16);
fixed_id!(SessionId, 16);
fixed_id!(BlobId, 32);

impl BlobId {
    pub fn of(sealed: &[u8]) -> BlobId {
        BlobId(*blake3::hash(sealed).as_bytes())
    }
}

struct BytesVisitor;

impl<'de> Visitor<'de> for BytesVisitor {
    type Value = Vec<u8>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("bytes or a base64url string")
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<Vec<u8>, E> {
        unb64(v).ok_or_else(|| E::custom("invalid base64url"))
    }

    fn visit_bytes<E: de::Error>(self, v: &[u8]) -> Result<Vec<u8>, E> {
        Ok(v.to_vec())
    }

    fn visit_byte_buf<E: de::Error>(self, v: Vec<u8>) -> Result<Vec<u8>, E> {
        Ok(v)
    }

    fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<u8>, A::Error> {
        let mut out = Vec::with_capacity(seq.size_hint().unwrap_or(0));
        while let Some(b) = seq.next_element::<u8>()? {
            out.push(b);
        }
        Ok(out)
    }
}

/// Base64url in JSON, raw bytes in postcard.
pub mod bytes {
    use super::*;

    pub fn serialize<S: Serializer>(v: &[u8], s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() { s.serialize_str(&b64(v)) } else { s.serialize_bytes(v) }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        if d.is_human_readable() {
            d.deserialize_str(BytesVisitor)
        } else {
            d.deserialize_byte_buf(BytesVisitor)
        }
    }
}

pub mod opt_bytes {
    use super::*;

    pub fn serialize<S: Serializer>(v: &Option<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct W<'a>(#[serde(with = "super::bytes")] &'a [u8]);
        match v {
            Some(b) => s.serialize_some(&W(b)),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u8>>, D::Error> {
        #[derive(Deserialize)]
        struct W(#[serde(with = "super::bytes")] Vec<u8>);
        Ok(Option::<W>::deserialize(d)?.map(|w| w.0))
    }
}

pub mod bytes32 {
    use super::*;

    pub fn serialize<S: Serializer>(v: &[u8; 32], s: S) -> Result<S::Ok, S::Error> {
        super::bytes::serialize(v, s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 32], D::Error> {
        let v = super::bytes::deserialize(d)?;
        <[u8; 32]>::try_from(v.as_slice()).map_err(|_| de::Error::invalid_length(v.len(), &"32"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    struct T {
        id: SpaceId,
        blob: BlobId,
        #[serde(with = "bytes")]
        data: Vec<u8>,
        #[serde(with = "opt_bytes")]
        maybe: Option<Vec<u8>>,
    }

    #[test]
    fn json_is_base64url_and_postcard_is_raw() {
        let t = T {
            id: SpaceId([0xfb; 16]),
            blob: BlobId([1; 32]),
            data: vec![0xff, 0xfe, 0x00],
            maybe: Some(vec![9]),
        };
        let json = serde_json::to_string(&t).unwrap();
        assert!(json.contains("\"id\":\"-_v7-_v7-_v7-_v7-_v7-w\""), "{json}");
        assert!(json.contains("\"data\":\"__4A\""));
        assert_eq!(serde_json::from_str::<T>(&json).unwrap(), t);

        let pc = postcard::to_allocvec(&t).unwrap();
        // 1 (len) + 16 + 1 + 32 + 1 + 3 + 1 (some) + 1 + 1
        assert_eq!(pc.len(), 57);
        assert_eq!(postcard::from_bytes::<T>(&pc).unwrap(), t);
    }

    #[test]
    fn wrong_length_rejected() {
        assert!(serde_json::from_str::<SpaceId>("\"AAAA\"").is_err());
        assert!(SpaceId::from_b64("AAAA").is_none());
    }
}

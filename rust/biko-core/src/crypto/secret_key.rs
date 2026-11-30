//! The optional Secret Key (spec/envelope.md §3.1): 128 random bits kept
//! beside the password and mixed into OPAQUE's password input. With it, a
//! stolen server database can't be used to guess the password, however weak:
//! every guess would also need the key.
//!
//! Written as `M1-` and 27 Crockford base32 characters in groups of 6, 6, 5,
//! 5 and 5: 26 carry the key (two leading bits zero) and the last is a check
//! character, so a typo reads as a bad key instead of a wrong password.

use super::kdf::OPAQUE_PASSWORD;
use crate::Error;
use hkdf::Hkdf;
use rand_core::{CryptoRng, RngCore};
use sha2::{Digest, Sha256};
use std::fmt;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const PREFIX: &str = "M1";
const CHECK: &str = "biko/v1/secret-key-check";
const GROUPS: [usize; 5] = [6, 6, 5, 5, 5];

#[derive(Clone, Zeroize, ZeroizeOnDrop, PartialEq, Eq)]
pub struct SecretKey([u8; 16]);

impl SecretKey {
    pub fn generate(rng: &mut (impl RngCore + CryptoRng)) -> SecretKey {
        let mut k = [0u8; 16];
        rng.fill_bytes(&mut k);
        SecretKey(k)
    }

    pub fn new_random() -> SecretKey {
        SecretKey::generate(&mut rand_core::OsRng)
    }

    pub fn from_bytes(b: [u8; 16]) -> SecretKey {
        SecretKey(b)
    }

    pub fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    fn check_char(&self) -> u8 {
        let mut h = Sha256::new();
        h.update(CHECK.as_bytes());
        h.update(self.0);
        ALPHABET[(h.finalize()[0] >> 3) as usize]
    }

    /// Reads a key as people type it: any case, with or without dashes and
    /// spaces, and with O, I and L read as 0, 1 and 1.
    pub fn parse(s: &str) -> Result<SecretKey, Error> {
        let mut chars: Vec<u8> = s
            .bytes()
            .filter(|c| !matches!(c, b'-' | b' ' | b'\t' | b'\n' | b'\r'))
            .map(|c| c.to_ascii_uppercase())
            .collect();
        if !chars.starts_with(PREFIX.as_bytes()) {
            return Err(Error::Malformed);
        }
        chars.drain(..PREFIX.len());
        if chars.len() != 27 {
            return Err(Error::Malformed);
        }
        let mut value: u128 = 0;
        let mut top = 0u8; // the two bits above 128
        for &c in &chars[..26] {
            let c = match c {
                b'O' => b'0',
                b'I' | b'L' => b'1',
                c => c,
            };
            let d = ALPHABET.iter().position(|&a| a == c).ok_or(Error::Malformed)? as u128;
            top = (top << 5) | (value >> 123) as u8;
            value = (value << 5) | d;
        }
        if top & 0b11 != 0 {
            return Err(Error::Malformed);
        }
        let key = SecretKey(value.to_be_bytes());
        value.zeroize();
        let check = match chars[26] {
            b'O' => b'0',
            b'I' | b'L' => b'1',
            c => c,
        };
        chars.zeroize();
        if check != key.check_char() {
            return Err(Error::Malformed);
        }
        Ok(key)
    }

    /// The form to show and save: `M1-XXXXXX-XXXXXX-XXXXX-XXXXX-XXXXX`.
    pub fn display(&self) -> Zeroizing<String> {
        let mut value = Zeroizing::new(u128::from_be_bytes(self.0));
        let mut digits = Zeroizing::new([0u8; 27]);
        for i in (0..26).rev() {
            digits[i] = ALPHABET[(*value & 31) as usize];
            *value >>= 5;
        }
        digits[26] = self.check_char();
        let mut out = Zeroizing::new(String::from(PREFIX));
        let mut at = 0;
        for g in GROUPS {
            out.push('-');
            out.push_str(std::str::from_utf8(&digits[at..at + g]).expect("ascii"));
            at += g;
        }
        out
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretKey(…)")
    }
}

/// What OPAQUE takes as the password: the password itself, or with a Secret
/// Key, HKDF-SHA256 with the key as salt and the password as input keying
/// material. Argon2id then stretches either inside OPAQUE.
pub fn password_input(password: &str, secret: Option<&SecretKey>) -> Zeroizing<Vec<u8>> {
    match secret {
        None => Zeroizing::new(password.as_bytes().to_vec()),
        Some(k) => {
            let hk = Hkdf::<Sha256>::new(Some(&k.0), password.as_bytes());
            let mut out = Zeroizing::new(vec![0u8; 32]);
            hk.expand(OPAQUE_PASSWORD.as_bytes(), &mut out).expect("32 bytes is a valid length");
            out
        }
    }
}

/// Parses an optional key from the UI: empty means none.
pub fn parse_optional(s: Option<&str>) -> Result<Option<SecretKey>, Error> {
    match s.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(s) => SecretKey::parse(s).map(Some),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_reads_loosely() {
        let mut rng = rand_core::OsRng;
        for _ in 0..200 {
            let k = SecretKey::generate(&mut rng);
            let s = k.display();
            assert_eq!(s.len(), 2 + 5 + 27);
            assert_eq!(SecretKey::parse(&s).unwrap(), k);
            let body = s[3..].replace('-', " ").to_lowercase().replace('0', "o").replace('1', "l");
            assert_eq!(SecretKey::parse(&format!("m1 {body}")).unwrap(), k);
        }
        let zero = SecretKey::from_bytes([0; 16]);
        assert!(zero.display().starts_with("M1-000000-000000-00000-00000-0000"));
        let max = SecretKey::from_bytes([0xff; 16]);
        assert!(max.display().starts_with("M1-7ZZZZZ-ZZZZZZ"));
    }

    #[test]
    fn rejects_typos_and_overflow() {
        let k = SecretKey::from_bytes(*b"0123456789abcdef");
        let s = k.display().to_string();
        // Change one character: the check character catches most typos.
        let mut caught = 0;
        let body: Vec<char> = s.chars().collect();
        for (i, c) in body.iter().enumerate().skip(3) {
            if *c == '-' {
                continue;
            }
            let mut t = body.clone();
            t[i] = if *c == 'Z' { 'Y' } else { 'Z' };
            if SecretKey::parse(&t.iter().collect::<String>()).is_err() {
                caught += 1;
            }
        }
        assert!(caught >= 25, "caught {caught} of 27");
        assert!(SecretKey::parse("M1-800000-000000-00000-00000-00000").is_err()); // > 128 bits
        assert!(SecretKey::parse("M2-000000-000000-00000-00000-00000").is_err());
        assert!(SecretKey::parse("M1-000000").is_err());
        assert!(SecretKey::parse("M1-00000U-000000-00000-00000-00000").is_err());
        assert_eq!(parse_optional(Some("  ")).unwrap(), None);
    }

    #[test]
    fn input_depends_on_the_key() {
        let a = SecretKey::from_bytes([1; 16]);
        let b = SecretKey::from_bytes([2; 16]);
        assert_eq!(&*password_input("pw", None), b"pw");
        let ia = password_input("pw", Some(&a));
        assert_eq!(ia.len(), 32);
        assert_ne!(*ia, *password_input("pw", Some(&b)));
        assert_ne!(*ia, *password_input("pw2", Some(&a)));
    }
}

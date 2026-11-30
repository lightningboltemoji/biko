//! Padding rules (spec/envelope.md §5).

use super::envelope::OVERHEAD;

/// Sealed sizes for log entries and device labels.
pub const ENTRY_BUCKETS: [usize; 5] = [256, 1024, 4096, 16384, 65536];

/// The largest payload a single entry can carry.
pub const MAX_ENTRY_PAYLOAD: usize = ENTRY_BUCKETS[4] - OVERHEAD - 4;

/// The most payload one blob chunk carries.
pub const CHUNK_PAYLOAD: usize = 1 << 20;

/// No sealed blob is smaller than this.
pub const MIN_BLOB_SEALED: usize = 1024;

/// The largest blob the server accepts.
pub const MAX_BLOB_SEALED: usize = (1 << 20) + (64 << 10);

/// Padmé (Nikitin et al.): rounds up so at most O(log log L) bits of the length leak.
pub fn padme(len: usize) -> usize {
    if len < 2 {
        return len;
    }
    let e = usize::BITS - 1 - len.leading_zeros(); // floor(log2 len)
    let s = (u32::BITS - 1 - e.leading_zeros()) + 1; // floor(log2 e) + 1
    let last_bits = e - s;
    let mask = (1usize << last_bits) - 1;
    (len + mask) & !mask
}

/// The padded plaintext length for an entry payload, or `None` if it's too big.
pub fn entry_padded_len(payload_len: usize) -> Option<usize> {
    let needed = 4 + payload_len + OVERHEAD;
    ENTRY_BUCKETS.iter().find(|&&b| b >= needed).map(|b| b - OVERHEAD)
}

/// The padded plaintext length for a blob payload.
pub fn blob_padded_len(payload_len: usize) -> usize {
    padme(4 + payload_len).max(MIN_BLOB_SEALED - OVERHEAD)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padme_matches_reference() {
        // Values from the Padmé paper's reference implementation.
        assert_eq!(padme(0), 0);
        assert_eq!(padme(1), 1);
        assert_eq!(padme(2), 2);
        assert_eq!(padme(9), 10);
        assert_eq!(padme(100), 104);
        assert_eq!(padme(1000), 1024);
        assert_eq!(padme(1_048_580), 1_081_344);
        for l in 2..100_000usize {
            let p = padme(l);
            assert!(p >= l);
            // Overhead never exceeds about 12%.
            assert!((p - l) as f64 / l as f64 <= 0.125, "{l} -> {p}");
        }
    }

    #[test]
    fn entry_buckets() {
        assert_eq!(entry_padded_len(0), Some(256 - 45));
        assert_eq!(entry_padded_len(207), Some(256 - 45));
        assert_eq!(entry_padded_len(208), Some(1024 - 45));
        assert_eq!(entry_padded_len(MAX_ENTRY_PAYLOAD), Some(65536 - 45));
        assert_eq!(entry_padded_len(MAX_ENTRY_PAYLOAD + 1), None);
    }

    #[test]
    fn full_chunk_fits_server_limit() {
        let sealed = blob_padded_len(CHUNK_PAYLOAD) + OVERHEAD;
        assert_eq!(sealed, 1_081_389);
        assert!(sealed <= MAX_BLOB_SEALED);
        assert_eq!(blob_padded_len(1) + OVERHEAD, MIN_BLOB_SEALED);
    }
}

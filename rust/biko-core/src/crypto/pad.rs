use super::envelope::OVERHEAD;

pub const ENTRY_BUCKETS: [usize; 5] = [256, 1024, 4096, 16384, 65536];

pub const MAX_ENTRY_PAYLOAD: usize = ENTRY_BUCKETS[4] - OVERHEAD - 4;

pub const CHUNK_PAYLOAD: usize = 1 << 20;

pub const MIN_BLOB_SEALED: usize = 1024;

pub const MAX_BLOB_SEALED: usize = (1 << 20) + (64 << 10);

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

pub fn entry_padded_len(payload_len: usize) -> Option<usize> {
    let needed = 4 + payload_len + OVERHEAD;
    ENTRY_BUCKETS.iter().find(|&&b| b >= needed).map(|b| b - OVERHEAD)
}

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

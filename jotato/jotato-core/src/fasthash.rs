//! jotato: per-frame state digest cheap enough to run every frame.
//!
//! `Machine::frame_hash` streams the bincode encoding of the save state (hardware only:
//! the audio resamplers are `HostOnly` and encode nothing) straight into a word-at-a-time
//! hasher, with no ~1 MB intermediate `Vec` and no per-byte loop. The digest does not
//! depend on how bincode splits its writes. Not cryptographic: it detects desyncs; it is
//! not a commitment against an adversary.

use bincode::enc::write::Writer;
use bincode::error::EncodeError;

const K: u64 = 0x9E37_79B9_7F4A_7C15;

#[derive(Debug, Clone)]
pub struct WordHasher {
    h: u64,
    tail: [u8; 8],
    tail_len: usize,
    total: u64,
}

impl Default for WordHasher {
    fn default() -> Self {
        Self { h: 0x6A09_E667_F3BC_C909, tail: [0; 8], tail_len: 0, total: 0 }
    }
}

impl WordHasher {
    #[inline]
    fn mix(&mut self, w: u64) {
        self.h = (self.h.rotate_left(23) ^ w).wrapping_mul(K);
    }

    pub fn update(&mut self, mut bytes: &[u8]) {
        self.total += bytes.len() as u64;
        if self.tail_len > 0 {
            let take = (8 - self.tail_len).min(bytes.len());
            self.tail[self.tail_len..self.tail_len + take].copy_from_slice(&bytes[..take]);
            self.tail_len += take;
            bytes = &bytes[take..];
            if self.tail_len < 8 {
                return;
            }
            let w = u64::from_le_bytes(self.tail);
            self.mix(w);
            self.tail_len = 0;
        }
        let mut chunks = bytes.chunks_exact(8);
        for c in &mut chunks {
            self.mix(u64::from_le_bytes(c.try_into().unwrap()));
        }
        let rest = chunks.remainder();
        self.tail[..rest.len()].copy_from_slice(rest);
        self.tail_len = rest.len();
    }

    pub fn finish(&self) -> u64 {
        let mut s = self.clone();
        if s.tail_len > 0 {
            let mut last = [0u8; 8];
            last[..s.tail_len].copy_from_slice(&s.tail[..s.tail_len]);
            s.mix(u64::from_le_bytes(last));
        }
        s.mix(s.total);
        // final avalanche (splitmix64)
        let mut z = s.h;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

impl Writer for WordHasher {
    fn write(&mut self, bytes: &[u8]) -> Result<(), EncodeError> {
        self.update(bytes);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::WordHasher;

    #[test]
    fn chunking_does_not_change_the_digest() {
        let data: Vec<u8> = (0..10_007u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        let mut whole = WordHasher::default();
        whole.update(&data);
        for split in [1usize, 3, 7, 8, 9, 64, 1000] {
            let mut h = WordHasher::default();
            for c in data.chunks(split) {
                h.update(c);
            }
            assert_eq!(h.finish(), whole.finish(), "split {split}");
        }
    }

    #[test]
    fn one_bit_changes_the_digest() {
        let mut data = vec![0u8; 4096];
        let mut a = WordHasher::default();
        a.update(&data);
        data[2049] ^= 1;
        let mut b = WordHasher::default();
        b.update(&data);
        assert_ne!(a.finish(), b.finish());
        // length is mixed in too: trailing zeros matter
        let mut c = WordHasher::default();
        c.update(&[0u8; 4097]);
        assert_ne!(a.finish(), c.finish());
    }
}

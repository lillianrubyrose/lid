#![warn(clippy::pedantic)]
#![allow(clippy::cast_possible_truncation)]

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const BASE32_ALPHABET: &[u8] = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".as_bytes();

const TIMESTAMP_MASK: u128 = 0xFFFF_FFFF_FFFF_FFFF_0000_0000_0000_0000;
const DATACENTER_MASK: u128 = 0x0000_0000_0000_0000_FFFF_0000_0000_0000;
const NODE_MASK: u128 = 0x0000_0000_0000_0000_0000_FFFF_0000_0000;
const SEQUENCE_MASK: u128 = 0x0000_0000_0000_0000_0000_0000_FFFF_FFFF;

const TIMESTAMP_SHIFT: u32 = 64;
const DATACENTER_SHIFT: u32 = 48;
const NODE_SHIFT: u32 = 32;

const MAX_SEQUENCE: u32 = 0xFFFF_FFFE;

#[derive(Debug)]
pub struct LID {
    datacenter_id: u16,
    node_id: u16,
    last_timestamp: AtomicU64,
    sequence: AtomicU32,
}

impl LID {
    /// Creates a new LID generator with the specified datacenter and node IDs.
    #[must_use]
    pub fn new(datacenter_id: u16, node_id: u16) -> Self {
        Self {
            datacenter_id,
            node_id,
            last_timestamp: AtomicU64::new(0),
            sequence: AtomicU32::new(0),
        }
    }

    /// Gets the current timestamp in milliseconds since Unix epoch.
    fn current_timestamp() -> u64 {
        SystemTime::now()
            // TODO: Allow user defined epoch
            .duration_since(UNIX_EPOCH)
            .expect("time shouldnt go backwards")
            .as_millis() as u64
    }

    fn build_id(&self, timestamp: u64, sequence: u32) -> u128 {
        let timestamp_part = u128::from(timestamp) << TIMESTAMP_SHIFT;
        let datacenter_part = u128::from(self.datacenter_id) << DATACENTER_SHIFT;
        let node_part = u128::from(self.node_id) << NODE_SHIFT;
        let sequence_part = u128::from(sequence);

        timestamp_part | datacenter_part | node_part | sequence_part
    }

    /// Generates a new 128-bit ID.
    ///
    /// This method is thread-safe and handles clock going backwards by waiting.
    pub fn generate_u128(&self) -> u128 {
        loop {
            let timestamp = Self::current_timestamp();
            let last_ts = self.last_timestamp.load(Ordering::Acquire);

            if timestamp < last_ts {
                // Clock went backwards, wait for time to catch up
                std::thread::sleep(std::time::Duration::from_millis(1));
                continue;
            }

            let sequence = if timestamp == last_ts {
                // Same millisecond, increment sequence
                let seq = self.sequence.fetch_add(1, Ordering::AcqRel);
                if seq >= MAX_SEQUENCE {
                    // Sequence overflow, wait for next millisecond
                    std::thread::sleep(std::time::Duration::from_millis(1));
                    continue;
                }
                seq + 1
            } else {
                // New millisecond, reset sequence
                self.sequence.store(0, Ordering::Release);
                0
            };

            if self
                .last_timestamp
                .compare_exchange_weak(last_ts, timestamp, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
                || timestamp > last_ts
            {
                return self.build_id(timestamp, sequence);
            }

            // Race condition, try again
        }
    }

    /// Generates a new ID as a string using the base32 alphabet.
    pub fn generate_base32(&self) -> String {
        let id = self.generate_u128();
        Self::encode_base32(id)
    }

    /// Generates a new ID as a string using the hex alphabet.
    pub fn generate_hex(&self) -> String {
        let id = self.generate_u128();
        Self::encode_hex(id)
    }

    #[inline]
    fn encode_hex(id: u128) -> String {
        const HEX_CHARS: &[u8; 16] = b"0123456789abcdef";

        let bytes = id.to_be_bytes();
        let mut output = Vec::with_capacity(bytes.len() * 2);

        output.extend(bytes.iter().flat_map(|&byte| {
            [
                HEX_CHARS[(byte >> 4) as usize],
                HEX_CHARS[(byte & 0x0F) as usize],
            ]
        }));

        // SAFETY: We only push valid ASCII characters
        unsafe { String::from_utf8_unchecked(output) }
    }

    #[inline]
    fn encode_base32(mut id: u128) -> String {
        // worst case for u128
        let mut buf = [0u8; 128];
        let mut idx = buf.len();

        let radix = BASE32_ALPHABET.len();
        if radix.is_power_of_two() { // FIXME: This branch is always true now, figure out what I want to do with alphabets
            let shift = radix.trailing_zeros(); // log2(radix)
            let mask = (1u128 << shift) - 1;

            if id == 0 {
                idx -= 1;
                buf[idx] = BASE32_ALPHABET[0];
            } else {
                while id != 0 {
                    let digit = (id & mask) as usize;
                    idx -= 1;
                    buf[idx] = BASE32_ALPHABET[digit];
                    id >>= shift;
                }
            }
        } else {
            let radix = radix as u128;

            if id == 0 {
                idx -= 1;
                buf[idx] = BASE32_ALPHABET[0];
            } else {
                while id != 0 {
                    let (quotient, remainder) = (id / radix, (id % radix) as usize);
                    idx -= 1;
                    buf[idx] = BASE32_ALPHABET[remainder];
                    id = quotient;
                }
            }
        }

        // SAFETY: `BASE_ALPHABET` is valid UTF-8
        unsafe { String::from_utf8_unchecked(buf[idx..].to_vec()) }
    }

    /// Decodes a string ID back to its 128-bit representation.
    #[must_use]
    pub fn decode(id: &str) -> Option<u128> {
        let base = BASE32_ALPHABET.len() as u128;
        let mut result = 0u128;

        for byte in id.bytes() {
            let digit = BASE32_ALPHABET.iter().position(|&x| x == byte)? as u128;
            result = result.checked_mul(base)?.checked_add(digit)?;
        }

        Some(result)
    }

    #[must_use]
    pub fn extract_timestamp(id: u128) -> u64 {
        ((id & TIMESTAMP_MASK) >> TIMESTAMP_SHIFT) as u64
    }

    #[must_use]
    pub fn extract_datacenter(id: u128) -> u16 {
        ((id & DATACENTER_MASK) >> DATACENTER_SHIFT) as u16
    }

    #[must_use]
    pub fn extract_node(id: u128) -> u16 {
        ((id & NODE_MASK) >> NODE_SHIFT) as u16
    }

    #[must_use]
    pub fn extract_sequence(id: u128) -> u32 {
        (id & SEQUENCE_MASK) as u32
    }
}

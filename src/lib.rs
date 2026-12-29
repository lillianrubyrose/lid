//! 128-bit IDs that are unique without asking anybody, and sort by when they were made.
//!
//! ```
//! use lid::LID;
//!
//! // One generator for the whole program. The numbers say which one it is: datacenter 1, node 7.
//! static IDS: LID = LID::new(1, 7);
//!
//! let first = IDS.generate_base32(); // "00000T5GFF260000800W000000"
//! let second = IDS.generate_base32();
//! assert!(first < second);
//!
//! let id = LID::decode(&first).unwrap();
//! assert_eq!(LID::extract_datacenter(id), 1);
//! assert_eq!(LID::extract_node(id), 7);
//! ```
//!
//! # What is in an ID
//!
//! | Bits | |
//! |---|---|
//! | 64 | Milliseconds since the epoch of the generator |
//! | 16 | Datacenter |
//! | 16 | Node |
//! | 32 | Sequence, counts up within a millisecond |
//!
//! # What to know
//!
//! - Two generators that run at the same time need different numbers. With the same ones they make the same IDs.
//! - Every ID of a generator is larger than the one before it, from any number of threads, also when the clock is put
//!   back. After a restart it only knows the clock, so one that was put back in between can repeat IDs.
//! - Anybody can read an ID and guess the next one. Don't use them as secrets.

#![warn(clippy::pedantic)]
#![forbid(unsafe_code)]

use std::array;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Crockford's Base32. Its characters are in ASCII order, so strings sort like the numbers they stand for.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const BASE32_LENGTH: usize = 26;
const HEX_LENGTH: usize = 32;

const TIMESTAMP_SHIFT: u32 = 64;
const DATACENTER_SHIFT: u32 = 48;
const NODE_SHIFT: u32 = 32;

/// How much of the state counts within a millisecond. The 42 bits above it are enough for 139 years.
const SEQUENCE_BITS: u32 = 22;
const SEQUENCE_MASK: u64 = (1 << SEQUENCE_BITS) - 1;

/// Makes IDs. See the [crate] for what is in them.
#[derive(Debug)]
pub struct LID {
	datacenter_id: u16,
	node_id: u16,
	/// In milliseconds since the Unix epoch.
	epoch: u64,
	/// The smallest state that wasn't used yet: milliseconds since `epoch`, then the sequence. As it's a single number
	/// that only goes up, no two threads get the same one.
	next: AtomicU64,
}

impl LID {
	/// Creates a generator that counts time from the Unix epoch.
	#[must_use]
	pub const fn new(datacenter_id: u16, node_id: u16) -> Self {
		Self::with_epoch(datacenter_id, node_id, 0)
	}

	/// Creates a generator that counts time from `epoch`, in milliseconds since the Unix epoch.
	///
	/// Changing the epoch of IDs that are in use breaks their order, and can repeat them.
	///
	/// ```
	/// use lid::LID;
	///
	/// // 2025-01-01T00:00:00Z
	/// static IDS: LID = LID::with_epoch(1, 7, 1_735_689_600_000);
	/// ```
	#[must_use]
	pub const fn with_epoch(datacenter_id: u16, node_id: u16, epoch: u64) -> Self {
		Self {
			datacenter_id,
			node_id,
			epoch,
			next: AtomicU64::new(0),
		}
	}

	/// Generates a new ID.
	///
	/// This never waits. When a millisecond is used up, or the clock was put back, it goes on counting from the last ID.
	#[must_use]
	pub fn generate_u128(&self) -> u128 {
		self.generate_at(milliseconds_since_unix_epoch())
	}

	fn generate_at(&self, now: u64) -> u128 {
		let earliest = now.saturating_sub(self.epoch) << SEQUENCE_BITS;
		// First never behind the clock, then one further for everybody who asks. Only this one number has to agree between
		// threads, so the order of other memory doesn't matter.
		self.next.fetch_max(earliest, Ordering::Relaxed);
		let state = self.next.fetch_add(1, Ordering::Relaxed);

		u128::from(state >> SEQUENCE_BITS) << TIMESTAMP_SHIFT
			| u128::from(self.datacenter_id) << DATACENTER_SHIFT
			| u128::from(self.node_id) << NODE_SHIFT
			| u128::from(state & SEQUENCE_MASK)
	}

	/// Generates a new ID as a string of 26 characters, for [`LID::decode`]. They sort like the IDs.
	#[must_use]
	pub fn generate_base32(&self) -> String {
		Self::encode_base32(self.generate_u128())
	}

	/// Generates a new ID as a string of 32 hexadecimal digits, for [`u128::from_str_radix`]. They sort like the IDs.
	#[must_use]
	pub fn generate_hex(&self) -> String {
		Self::encode_hex(self.generate_u128())
	}

	/// When this generator made an ID. One that was made ahead of the clock says so.
	#[must_use]
	pub fn created_at(&self, id: u128) -> Option<SystemTime> {
		let since_unix_epoch = Self::extract_timestamp(id).checked_add(self.epoch)?;
		UNIX_EPOCH.checked_add(Duration::from_millis(since_unix_epoch))
	}

	/// Writes an ID as 32 hexadecimal digits.
	#[must_use]
	pub fn encode_hex(id: u128) -> String {
		let digits: [u8; HEX_LENGTH] =
			array::from_fn(|index| b"0123456789abcdef"[(id >> (4 * (HEX_LENGTH - 1 - index)) & 15) as usize]);
		String::from_utf8_lossy(&digits).into_owned()
	}

	/// Writes an ID as 26 characters of Crockford's Base32.
	#[must_use]
	pub fn encode_base32(id: u128) -> String {
		let characters: [u8; BASE32_LENGTH] =
			array::from_fn(|index| ALPHABET[(id >> (5 * (BASE32_LENGTH - 1 - index)) & 31) as usize]);
		String::from_utf8_lossy(&characters).into_owned()
	}

	/// Reads what [`LID::encode_base32`] wrote. Small letters are fine too.
	#[must_use]
	pub fn decode(id: &str) -> Option<u128> {
		if id.len() != BASE32_LENGTH {
			return None;
		}

		id.bytes().try_fold(0u128, |number, byte| {
			let digit = ALPHABET
				.iter()
				.position(|character| *character == byte.to_ascii_uppercase())?;
			// 26 characters hold 130 bits, so the first one can be too large.
			number.checked_mul(32)?.checked_add(digit as u128)
		})
	}

	/// Milliseconds since the epoch of the generator that made it.
	#[must_use]
	pub const fn extract_timestamp(id: u128) -> u64 {
		(id >> TIMESTAMP_SHIFT) as u64
	}

	#[must_use]
	pub const fn extract_datacenter(id: u128) -> u16 {
		(id >> DATACENTER_SHIFT & 0xFFFF) as u16
	}

	#[must_use]
	pub const fn extract_node(id: u128) -> u16 {
		(id >> NODE_SHIFT & 0xFFFF) as u16
	}

	#[must_use]
	pub const fn extract_sequence(id: u128) -> u32 {
		(id & 0xFFFF_FFFF) as u32
	}
}

/// Zero for a clock from before 1970. IDs are still unique then.
fn milliseconds_since_unix_epoch() -> u64 {
	SystemTime::now()
		.duration_since(UNIX_EPOCH)
		.ok()
		.and_then(|since| u64::try_from(since.as_millis()).ok())
		.unwrap_or(0)
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::collections::HashSet;
	use std::thread;

	const NOW: u64 = 1_800_000_000_000;

	/// The same as `generate_at` of a new generator, but for any state.
	fn after(next: u64) -> LID {
		LID {
			next: AtomicU64::new(next),
			..LID::new(1, 2)
		}
	}

	#[test]
	fn holds_what_went_in() {
		let id = LID::new(0xABCD, 0x1234).generate_at(NOW);
		assert_eq!(LID::extract_timestamp(id), NOW);
		assert_eq!(LID::extract_datacenter(id), 0xABCD);
		assert_eq!(LID::extract_node(id), 0x1234);
		assert_eq!(LID::extract_sequence(id), 0);
	}

	#[test]
	fn counts_within_a_millisecond_and_begins_again_in_the_next() {
		let lid = LID::new(1, 2);
		let made = [NOW, NOW, NOW, NOW + 1].map(|now| lid.generate_at(now));
		assert_eq!(made.map(LID::extract_sequence), [0, 1, 2, 0]);
		assert_eq!(made.map(LID::extract_timestamp), [NOW, NOW, NOW, NOW + 1]);
	}

	#[test]
	fn a_clock_that_is_put_back_changes_nothing() {
		let lid = LID::new(1, 2);
		let made = [NOW, NOW - 5000, 0, NOW - 1, NOW + 1].map(|now| lid.generate_at(now));
		assert!(made.windows(2).all(|pair| pair[0] < pair[1]));
	}

	#[test]
	fn a_full_millisecond_goes_on_in_the_next() {
		let lid = after(NOW << SEQUENCE_BITS | SEQUENCE_MASK);
		let made = [lid.generate_at(NOW), lid.generate_at(NOW)];
		assert_eq!(made.map(LID::extract_timestamp), [NOW, NOW + 1]);
		assert_eq!(made.map(LID::extract_sequence), [4_194_303, 0]);
	}

	#[test]
	fn many_threads_never_get_the_same_one() {
		const EACH: usize = 200_000;
		let lid = LID::new(1, 2);
		let made: Vec<Vec<u128>> = thread::scope(|scope| {
			let threads: Vec<_> = (0..8)
				.map(|_| scope.spawn(|| (0..EACH).map(|_| lid.generate_u128()).collect()))
				.collect();
			threads.into_iter().map(|thread| thread.join().unwrap()).collect()
		});
		assert!(made.iter().all(|ids| ids.windows(2).all(|pair| pair[0] < pair[1])));
		assert_eq!(made.iter().flatten().collect::<HashSet<_>>().len(), 8 * EACH);
	}

	#[test]
	fn an_epoch_of_its_own() {
		let lid = LID::with_epoch(1, 2, NOW - 1000);
		let id = lid.generate_at(NOW);
		assert_eq!(LID::extract_timestamp(id), 1000);
		assert_eq!(lid.created_at(id), Some(UNIX_EPOCH + Duration::from_millis(NOW)));
		// Before the epoch there is only the sequence.
		let early = LID::with_epoch(1, 2, NOW);
		assert!(early.generate_at(5) < early.generate_at(6));
		assert_eq!(lid.created_at(u128::MAX), None);
	}

	#[test]
	fn strings_come_back_and_sort_like_the_numbers() {
		let mut ids: Vec<u128> = (0..128)
			.flat_map(|bit| {
				[
					1 << bit,
					u128::MAX >> bit,
					0x0123_4567_89AB_CDEF_0F1E_2D3C_4B5A_6978 >> bit,
				]
			})
			.chain([0])
			.collect();
		ids.sort_unstable();
		ids.dedup();
		for id in &ids {
			assert_eq!(LID::decode(&LID::encode_base32(*id)), Some(*id));
			assert_eq!(LID::decode(&LID::encode_base32(*id).to_lowercase()), Some(*id));
			assert_eq!(u128::from_str_radix(&LID::encode_hex(*id), 16), Ok(*id));
		}
		for encode in [LID::encode_base32, LID::encode_hex] {
			let strings: Vec<String> = ids.iter().map(|id| encode(*id)).collect();
			assert!(strings
				.windows(2)
				.all(|pair| pair[0] < pair[1] && pair[0].len() == pair[1].len()));
		}
	}

	#[test]
	fn decode_takes_nothing_else() {
		assert_eq!(LID::encode_base32(u128::MAX), "7ZZZZZZZZZZZZZZZZZZZZZZZZZ");
		for wrong in [
			"",
			"7ZZZZZZZZZZZZZZZZZZZZZZZZ",
			"7ZZZZZZZZZZZZZZZZZZZZZZZZZZ",
			"80000000000000000000000000",
			"0000000000000000000000000U",
			"0000000000000000000000000-",
			"000000000000000000000000\u{e9}",
		] {
			assert_eq!(LID::decode(wrong), None, "{wrong}");
		}
	}
}

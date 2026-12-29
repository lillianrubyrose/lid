# lid (Lily's ID)

MSRV: 1.63

128-bit IDs that are unique without asking anybody, and sort by when they were made.

```rust
use lid::LID;

// One generator for the whole program. The numbers say which one it is: datacenter 1, node 7.
static IDS: LID = LID::new(1, 7);

let first = IDS.generate_base32(); // "00000T5GFF260000800W000000"
let second = IDS.generate_base32();
assert!(first < second);

let id = LID::decode(&first).unwrap();
assert_eq!(LID::extract_datacenter(id), 1);
assert_eq!(LID::extract_node(id), 7);
```

## What is in an ID

| Bits | |
|---|---|
| 64 | Milliseconds since the epoch of the generator |
| 16 | Datacenter |
| 16 | Node |
| 32 | Sequence, counts up within a millisecond |

## What to know

- Two generators that run at the same time need different numbers. With the same ones they make the same IDs.
- Every ID of a generator is larger than the one before it, from any number of threads, also when the clock is put
  back. After a restart it only knows the clock, so one that was put back in between can repeat IDs.
- Anybody can read an ID and guess the next one. Don't use them as secrets.

## Coming from 0.3

0.4 is a new design. IDs were random strings of a length you chose, and the generator needed `&mut`. Now they are 128-bit
numbers with a time in them, and one generator serves all threads. If you need IDs that nobody can guess, use a
random UUID. The ones of 0.3 weren't that either: each was the one before it plus the same number.

## Benchmarks

`cargo bench`, on a 7950X3D:

| | |
|---|---|
| LID | 31 ns |
| LID as base32 | 52 ns |
| LID as hex | 54 ns |
| colorid w/ 20 bytes | 571 ns |
| colorid w/ 28 bytes | 716 ns |
| nanoid::nanoid!() | 495 ns |
| nanoid::nanoid!(28) | 504 ns |
| snowflaked (i64) | 240 ns |

## Where it lives

The main repository is [vcs.peoni.es/puppy/lid](https://vcs.peoni.es/puppy/lid), and
[github.com/lillianrubyrose/lid](https://github.com/lillianrubyrose/lid) is a mirror of it. Found a bug, or want something?
[Open an issue on GitHub](https://github.com/lillianrubyrose/lid/issues).

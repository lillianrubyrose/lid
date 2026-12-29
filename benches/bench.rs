// black_box is newer than the library has to be.
#![allow(clippy::incompatible_msrv)]

use criterion::{criterion_group, criterion_main, Criterion};
use lid::LID;
use std::hint::black_box;

fn benchmark(c: &mut Criterion) {
	{
		let lid = LID::new(1, 1);
		c.bench_function("LID", |b| {
			b.iter(|| black_box(lid.generate_u128()));
		});
		c.bench_function("LID as base32", |b| {
			b.iter(|| black_box(lid.generate_base32()));
		});
		c.bench_function("LID as hex", |b| {
			b.iter(|| black_box(lid.generate_hex()));
		});
	}

	c.bench_function("colorid w/ 20 bytes", |b| {
		b.iter(|| black_box(colorid::colorid(20)));
	});

	c.bench_function("colorid w/ 28 bytes", |b| {
		b.iter(|| black_box(colorid::colorid(28)));
	});

	c.bench_function("nanoid::nanoid!()", |b| {
		b.iter(|| black_box(nanoid::nanoid!()));
	});

	c.bench_function("nanoid::nanoid!(28)", |b| {
		b.iter(|| black_box(nanoid::nanoid!(28)));
	});

	c.bench_function("snowflaked (i64)", |b| {
		let mut gen = snowflaked::Generator::new(69);
		b.iter(|| black_box(gen.generate::<i64>()));
	});
}

criterion_group!(benches, benchmark);
criterion_main!(benches);

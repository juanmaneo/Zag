// Fixed-workload probe: generics, closures, iterator adaptors, trait objects,
// HashMap, sorting and std::fmt. Prints deterministic checksums so the output
// of each backend can be compared with the others.

use std::collections::HashMap;
use std::fmt::Write;

const N: u64 = 80_000_000;

trait Shape {
    fn area(&self) -> f64;
}

struct Square(f64);
struct Circle(f64);

impl Shape for Square {
    fn area(&self) -> f64 {
        self.0 * self.0
    }
}

impl Shape for Circle {
    fn area(&self) -> f64 {
        3.0 * self.0 * self.0
    }
}

fn checksum_by<T, I, F>(items: I, f: F) -> u64
where
    I: IntoIterator<Item = T>,
    F: Fn(T) -> u64,
{
    items.into_iter().map(f).fold(0u64, u64::wrapping_add)
}

fn main() {
    // Iterator chain over a large range.
    let chain = checksum_by(0..N, |x| {
        if x % 3 == 0 {
            0
        } else {
            x.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 7
        }
    });

    // Generic sort plus hash-map counting.
    let mut values: Vec<u64> = (0..N / 10)
        .map(|i| i.wrapping_mul(2_654_435_761) % 1_000_003)
        .collect();
    values.sort_unstable();
    let mut buckets: HashMap<u64, u32> = HashMap::new();
    for v in &values {
        *buckets.entry(v % 4096).or_insert(0) += 1;
    }
    let max_bucket = buckets.values().copied().max().unwrap_or(0);
    let sorted = checksum_by(values.iter().step_by(97), |v| *v);

    // Trait objects with dynamic dispatch.
    let shapes: Vec<Box<dyn Shape>> = (0..N / 20)
        .map(|i| -> Box<dyn Shape> {
            if i % 2 == 0 {
                Box::new(Square((i % 100) as f64))
            } else {
                Box::new(Circle((i % 100) as f64))
            }
        })
        .collect();
    let area: f64 = shapes.iter().map(|s| s.area()).sum();

    // std::fmt-heavy string building.
    let mut text = String::new();
    for i in 0..200_000u64 {
        write!(text, "{i:x}:{};", i % 17).unwrap();
    }
    let text_sum = checksum_by(text.bytes(), u64::from);

    println!("chain={chain} sorted={sorted} max_bucket={max_bucket}");
    println!("area={area:.1} text_len={} text_sum={text_sum}", text.len());
}

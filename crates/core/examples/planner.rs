//! B09. This allocator and the per-page oracle exist only in the benchmark.
use mirelle_core::{Action, Document, Entry, Plan, Recipe};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    hint::black_box,
    sync::atomic::{AtomicU64, Ordering::Relaxed},
    time::Instant,
};

struct Counting;
static BYTES: AtomicU64 = AtomicU64::new(0);
static CALLS: AtomicU64 = AtomicU64::new(0);

// SAFETY: All pointers and layouts are forwarded unchanged to System. Counters
// use only atomics, so recording an allocation never triggers another one.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        BYTES.fetch_add(layout.size() as u64, Relaxed);
        CALLS.fetch_add(1, Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        unsafe { System.dealloc(p, layout) }
    }
    unsafe fn realloc(&self, p: *mut u8, layout: Layout, len: usize) -> *mut u8 {
        BYTES.fetch_add(len as u64, Relaxed);
        CALLS.fetch_add(1, Relaxed);
        unsafe { System.realloc(p, layout, len) }
    }
}
#[global_allocator]
static ALLOC: Counting = Counting;

fn measure<T>(f: impl FnOnce() -> T) -> (T, u128, u64, u64) {
    BYTES.store(0, Relaxed);
    CALLS.store(0, Relaxed);
    let start = Instant::now();
    let value = black_box(f());
    let ns = start.elapsed().as_nanos();
    (value, ns, BYTES.load(Relaxed), CALLS.load(Relaxed))
}
fn entry(i: u64, n: u32) -> Entry {
    Entry {
        row: i,
        source: i,
        document: Document::Pdf {
            pages: n,
            tagged: false,
        },
    }
}

fn main() {
    let whole = [entry(1, 2500), entry(2, 4000), entry(3, 3500)];
    let single = [entry(1, 10000)];
    // All ranges are individual numbers, many with deliberate repetitions.
    let text = (0..1000)
        .map(|i| (1 + (i * 23) % 97).to_string())
        .collect::<Vec<_>>()
        .join(",");
    let mut state = 41u32;
    println!("case,iteration,implementation,elapsed_ns,requested_bytes,allocations,pages,spans");
    for (name, rows, action) in [
        ("whole", &whole[..], Action::Merge),
        ("short", &single[..], Action::Extract(text)),
    ] {
        let make = || Plan::build(black_box(rows), black_box(&action)).unwrap();
        let expand = || {
            let mut v = Vec::new();
            match black_box(&action) {
                Action::Merge => {
                    for (i, source) in black_box(rows).iter().enumerate() {
                        v.extend((1..=source.document.page_count()).map(|n| (i as u16, n)));
                    }
                }
                Action::Extract(s) => {
                    for token in s.split(',') {
                        let n: u32 = token.parse().unwrap();
                        assert!((1..=10_000).contains(&n));
                        v.push((0, n));
                    }
                }
                _ => unreachable!(),
            }
            v
        };
        for i in 0..=1000 {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            let (plan, expanded) = if state & 0x80000000 != 0 {
                (measure(make), measure(expand))
            } else {
                let e = measure(expand);
                (measure(make), e)
            };
            let Recipe::Assemble(spans) = &plan.0.outputs[0].recipe else {
                unreachable!()
            };
            assert_eq!(plan.0.total_pages as usize, expanded.0.len());
            assert_eq!(spans.len(), if name == "whole" { 3 } else { 1000 });
            assert!(
                spans
                    .iter()
                    .flat_map(|s| (s.first..=s.last).map(move |p| (s.slot, p)))
                    .eq(expanded.0.iter().copied())
            );
            if i == 0 {
                continue;
            }
            for (method, ns, size, calls) in [
                ("planner", plan.1, plan.2, plan.3),
                ("per_page", expanded.1, expanded.2, expanded.3),
            ] {
                println!(
                    "{name},{i},{method},{ns},{size},{calls},{},{}",
                    expanded.0.len(),
                    spans.len()
                );
            }
        }
    }
}

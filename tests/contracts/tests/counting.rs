//! Contract of the allocation counter itself: what the test harness allocates on the main thread while a test measures
//! does not count, everything else does. Without harness, so the main thread is this file's own.

use knorke_contract_tests::counting_alloc::{Counting, allocations};
use std::hint::black_box;
use std::sync::atomic::{AtomicU32, Ordering};

#[global_allocator]
static GLOBAL: Counting = Counting;

fn main() {
    // no lock: macOS allocates one when it is first used
    let turn = AtomicU32::new(0);
    let wait = |n| {
        while turn.load(Ordering::SeqCst) != n {
            std::thread::yield_now();
        }
    };
    std::thread::scope(|s| {
        let test = s.spawn(|| {
            let before = allocations();
            turn.store(1, Ordering::SeqCst);
            wait(2);
            assert_eq!(allocations(), before, "the main thread's do not count");
            black_box(Box::new(1u64));
            assert_eq!(allocations(), before + 1, "the test's own do");
            std::thread::spawn(|| black_box(Box::new(2u64)))
                .join()
                .unwrap();
            assert!(allocations() > before + 1, "and those of its threads");
        });
        wait(1);
        black_box(Box::new(3u64));
        turn.store(2, Ordering::SeqCst);
        test.join().unwrap();
    });
    let before = allocations();
    black_box(Box::new(4u64));
    assert_eq!(allocations(), before + 1, "a test on the main thread");
}

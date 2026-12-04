use alloc_guard::{Guard, Limit, Seen};

#[global_allocator]
static GUARD: Guard = Guard::system();

fn reserve(bytes: usize) -> bool {
    let mut v: Vec<u8> = Vec::new();
    v.try_reserve_exact(bytes).is_ok()
}

#[test]
fn a_huge_request_is_refused_and_the_next_one_works() {
    let ((huge, small), seen) = Limit::none().single(1 << 20).quiet().run(|| (reserve(1 << 40), reserve(1000)));
    assert!(!huge && small);
    assert_eq!((seen.refused, seen.largest), (1, 1 << 40));
}

#[test]
fn the_total_counts_what_is_held_not_what_was_ever_asked_for() {
    let (all, seen) = Limit::none().total(10_000).quiet().run(|| (0..100).all(|_| reserve(8_000)));
    assert!(all, "freed memory must be given back to the count");
    assert!((8_000..10_000).contains(&seen.peak), "{seen:?}");
    let (second, seen) = Limit::none().total(10_000).quiet().run(|| {
        let first: Vec<u8> = Vec::with_capacity(8_000);
        let second = reserve(8_000);
        drop(first);
        second
    });
    assert!(!second && seen.refused == 1);
}

#[test]
fn growing_is_judged_by_the_new_size_and_a_refusal_keeps_the_old_block() {
    let (kept, seen) = Limit::none().single(100_000).quiet().run(|| {
        let mut v = vec![7u8; 60_000];
        let grew = v.try_reserve_exact(100_000).is_ok();
        let shrunk = {
            v.truncate(10);
            v.shrink_to_fit();
            v == [7u8; 10]
        };
        !grew && shrunk
    });
    assert!(kept, "{seen:?}");
}

#[test]
fn every_request_can_be_made_to_fail_in_turn() {
    fn build() -> Result<usize, std::collections::TryReserveError> {
        let mut parts: Vec<Vec<u8>> = Vec::new();
        parts.try_reserve_exact(3)?;
        for n in 1..=3 {
            let mut part = Vec::new();
            part.try_reserve_exact(n * 100)?;
            parts.push(part);
        }
        Ok(parts.len())
    }
    let (result, seen) = Limit::none().quiet().run(build);
    assert_eq!((result.unwrap(), seen.allocations), (3, 4));
    for n in 1..=seen.allocations {
        let (result, seen) = Limit::none().fail_at(n).quiet().run(build);
        assert!(result.is_err(), "request {n}");
        assert_eq!(seen.refused, 1);
    }
}

#[test]
fn limits_belong_to_their_thread_and_end_with_the_run() {
    let (elsewhere, _) = Limit::none().single(100_000).quiet().run(|| {
        std::thread::scope(|s| s.spawn(|| reserve(1 << 20)).join().unwrap())
    });
    assert!(elsewhere);
    let _ = std::panic::catch_unwind(|| Limit::none().single(100_000).quiet().run(|| panic!("inside")));
    assert!(reserve(1 << 20), "a limit outlived its run");
    let (inner, outer) = Limit::none().single(1000).quiet().run(|| {
        let (_, inner) = Limit::none().quiet().run(|| reserve(5000));
        (reserve(5000), inner)
    });
    assert!(!inner.0 && inner.1.refused == 0 && outer.refused == 1);
}

#[test]
fn printing_the_backtrace_does_not_refuse_itself() {
    let (refused, seen) = Limit::none().single(10).total(10).run(|| !reserve(11));
    assert!(refused);
    assert_eq!(seen, Seen { allocations: 1, largest: 11, peak: 0, refused: 1 });
}

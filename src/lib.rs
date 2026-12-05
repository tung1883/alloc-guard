//! Guard yourself against bad allocations: catch them in your tests, and see which line asked.
//!
//! A parser that believes a length from a damaged file asks for terabytes, and the process dies with
//! "memory allocation failed" and no hint where. With [`Guard`] as the global allocator, a [`Limit`]
//! set around the code refuses such a request and prints the call that made it.
//!
//! ```
//! use alloc_guard::{Guard, Limit};
//!
//! #[global_allocator]
//! static GUARD: Guard = Guard::system();
//!
//! # fn main() {
//! let (result, seen) = Limit::none().single(1 << 20).run(|| {
//!     let mut buffer: Vec<u8> = Vec::new();
//!     // a length read from a damaged file
//!     buffer.try_reserve_exact(1 << 40).is_ok()
//! });
//! assert!(!result);
//! assert_eq!(seen.refused, 1);
//! # }
//! ```
//!
//! # What a refusal does
//!
//! A refused allocation looks to the program like memory that has run out. Code that asks with
//! `try_reserve` gets an error. Other code ends the process, as it would on a real machine, after the
//! backtrace has been printed.
//!
//! A panic allocates too: a limit too small for the panic's own message ends the process.
//!
//! # Limits apply to one thread
//!
//! A limit covers what the calling thread allocates and frees while [`Limit::run`] is running, so tests
//! running side by side do not disturb each other. Memory freed there that was allocated before lowers
//! the count, never below zero.

#![warn(missing_docs)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

/// The allocator. Without a [`Limit`] running it passes everything through.
#[derive(Debug, Default)]
pub struct Guard<A = System> {
    inner: A,
}

impl Guard<System> {
    /// A guard over the system's allocator.
    pub const fn system() -> Self {
        Guard { inner: System }
    }
}

impl<A> Guard<A> {
    /// A guard over another allocator.
    pub const fn over(inner: A) -> Self {
        Guard { inner }
    }
}

/// What is refused while the code runs.
#[derive(Clone, Copy, Debug)]
pub struct Limit {
    single: usize,
    total: usize,
    fail_at: u64,
    backtrace: bool,
}

/// What a run allocated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    /// Allocations asked for, growth included.
    pub allocations: u64,
    /// The largest single request.
    pub largest: usize,
    /// The most bytes held at once.
    pub peak: usize,
    /// Requests refused.
    pub refused: u64,
}

#[derive(Clone, Copy)]
struct State {
    limit: Limit,
    seen: Seen,
    held: usize,
}

thread_local! {
    static STATE: Cell<Option<State>> = const { Cell::new(None) };
}

impl Limit {
    /// Refuses nothing: only counts.
    pub const fn none() -> Limit {
        Limit { single: usize::MAX, total: usize::MAX, fail_at: 0, backtrace: true }
    }

    /// Refuses a single request larger than `bytes`.
    pub const fn single(mut self, bytes: usize) -> Limit {
        self.single = bytes;
        self
    }

    /// Refuses a request that would make the bytes held at once exceed `bytes`.
    pub const fn total(mut self, bytes: usize) -> Limit {
        self.total = bytes;
        self
    }

    /// Refuses the `n`th request, counting from 1: for walking through every place where memory can run
    /// out. 0 refuses none.
    pub const fn fail_at(mut self, n: u64) -> Limit {
        self.fail_at = n;
        self
    }

    /// Does not print where a refused request came from.
    pub const fn quiet(mut self) -> Limit {
        self.backtrace = false;
        self
    }

    /// Runs `code` under this limit on the current thread. Needs [`Guard`] to be the global allocator;
    /// otherwise nothing is counted. A limit set inside another takes its place until it ends.
    pub fn run<T>(self, code: impl FnOnce() -> T) -> (T, Seen) {
        struct Restore(Option<State>);
        impl Drop for Restore {
            fn drop(&mut self) {
                STATE.with(|s| s.set(self.0));
            }
        }
        let restore = Restore(STATE.with(|s| s.replace(Some(State { limit: self, seen: Seen::default(), held: 0 }))));
        let result = code();
        let seen = STATE.with(Cell::get).map_or_else(Seen::default, |s| s.seen);
        drop(restore);
        (result, seen)
    }
}

/// Decides on a request that turns `old` bytes into `new`; false refuses it.
fn admit(old: usize, new: usize) -> bool {
    // `try_with`: allocations happen while a thread is being torn down, too
    STATE
        .try_with(|cell| {
            let Some(mut state) = cell.get() else { return true };
            state.seen.allocations += 1;
            state.seen.largest = state.seen.largest.max(new);
            let held = state.held.saturating_sub(old).saturating_add(new);
            let why = if new > state.limit.single {
                Some(("a single request", state.limit.single))
            } else if held > state.limit.total && new > old {
                Some(("the bytes held at once", state.limit.total))
            } else if state.seen.allocations == state.limit.fail_at {
                Some(("the chosen request", 0))
            } else {
                None
            };
            match why {
                None => {
                    state.held = held;
                    state.seen.peak = state.seen.peak.max(held);
                    cell.set(Some(state));
                    true
                }
                Some((what, limit)) => {
                    state.seen.refused += 1;
                    if state.limit.backtrace {
                        // printing allocates: that must neither be counted nor refused
                        cell.set(None);
                        report(new, what, limit);
                    }
                    cell.set(Some(state));
                    false
                }
            }
        })
        .unwrap_or(true)
}

fn report(size: usize, what: &str, limit: usize) {
    let trace = std::backtrace::Backtrace::force_capture();
    if limit == 0 {
        eprintln!("alloc-guard: refused {size} bytes ({what})\n{trace}");
    } else {
        eprintln!("alloc-guard: refused {size} bytes ({what} is limited to {limit})\n{trace}");
    }
}

fn release(bytes: usize) {
    let _ = STATE.try_with(|cell| {
        if let Some(mut state) = cell.get() {
            state.held = state.held.saturating_sub(bytes);
            cell.set(Some(state));
        }
    });
}

// SAFETY: every request is either passed unchanged to the allocator underneath, or refused with a null
// pointer, which `GlobalAlloc` allows for `alloc`, `alloc_zeroed` and `realloc`; a refused `realloc`
// leaves the old block as it was.
unsafe impl<A: GlobalAlloc> GlobalAlloc for Guard<A> {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !admit(0, layout.size()) {
            return std::ptr::null_mut();
        }
        let block = self.inner.alloc(layout);
        if block.is_null() {
            release(layout.size());
        }
        block
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if !admit(0, layout.size()) {
            return std::ptr::null_mut();
        }
        let block = self.inner.alloc_zeroed(layout);
        if block.is_null() {
            release(layout.size());
        }
        block
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        release(layout.size());
        self.inner.dealloc(block, layout);
    }

    unsafe fn realloc(&self, block: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if !admit(layout.size(), new_size) {
            return std::ptr::null_mut();
        }
        let moved = self.inner.realloc(block, layout, new_size);
        if moved.is_null() {
            release(new_size);
            admit_back(layout.size());
        }
        moved
    }
}

/// Counts bytes again that turned out not to have been given up.
fn admit_back(bytes: usize) {
    let _ = STATE.try_with(|cell| {
        if let Some(mut state) = cell.get() {
            state.held = state.held.saturating_add(bytes);
            cell.set(Some(state));
        }
    });
}

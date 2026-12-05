//! A parser that believes the length written in a damaged file: `cargo run --example bad_length`.
//! The program ends with an error. That is the point.

use alloc_guard::{Guard, Limit};

#[global_allocator]
static GUARD: Guard = Guard::system();

/// The file says how long its text is, then gives the text.
fn read_text(file: &[u8]) -> Vec<u8> {
    let length = u64::from_le_bytes(file[..8].try_into().unwrap()) as usize;
    let mut text = Vec::with_capacity(length); // the mistake: no check of `length`
    text.extend_from_slice(&file[8..]);
    text
}

fn main() {
    // the length should be 2, but one byte of it is damaged
    let damaged = [2, 0, 0, 0, 0, 1, 0, 0, b'h', b'i'];
    // no single request may be larger than 1 MiB
    Limit::none().single(1 << 20).run(|| read_text(&damaged));
}

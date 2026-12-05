# alloc-guard

**Guard yourself against bad allocations.** Catch them in your tests, and see which line asked.

Without help, a bad allocation only says `memory allocation of 1099511627778 bytes failed`. It does not say where.

## Example

A file says how long its text is, and then gives the text. This parser believes the length:

```rust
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
```

Without `alloc-guard`, you get only the number of bytes. With it, you also get the way to the bad line (shortened here):

```
$ cargo run --example bad_length
alloc-guard: refused 1099511627778 bytes (a single request is limited to 1048576)
  ...
  15: bad_length::read_text
             at .\examples\bad_length.rs:12:20
  ...
```

Line 12 is `Vec::with_capacity(length)`.

## How it works

Each Rust program gets its memory from an allocator. `alloc-guard` is an allocator that sits in front of the normal one. Inside `run`, it says "no" to requests that break your limit. Outside `run`, it does nothing.

## Limits you can set

| Setting | It says no to | Use it to find |
|---|---|---|
| `single(bytes)` | one request that is too large | a length that nothing checked |
| `total(bytes)` | too much memory in use at the same time | code that collects more and more |
| `fail_at(n)` | request number `n` | what your code does when memory is gone |

`run` also tells you how many requests there were, the largest one and the most memory in use.

## Good to know

- A "no" looks like a computer without free memory. `try_reserve` returns an error. Most other code stops the program, after `alloc-guard` prints where the request came from.
- A limit counts only for the thread that calls `run`.
- A panic needs memory too. With a very small limit, a panic stops the full program.
- It is made for tests. If you only want to limit the memory of a program, use [`cap`](https://crates.io/crates/cap).

## License

MIT or Apache-2.0. You can select the license.

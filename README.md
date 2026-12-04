# alloc-guard

A test allocator that refuses the allocation which should never have been asked for, and shows where it came from.

A parser that believes a length from a damaged file asks for terabytes. The process dies with `memory allocation of 70368744177672 bytes failed` and no hint where. With `alloc-guard`:

```rust
use alloc_guard::{Guard, Limit};

#[global_allocator]
static GUARD: Guard = Guard::system();

#[test]
fn damaged_input_asks_for_nothing_absurd() {
    Limit::none().single(64 << 20).run(|| parse(&damaged));
}
```

The refused request is printed with a backtrace.

| Limit | Refuses |
|---|---|
| `single(bytes)` | one request larger than this |
| `total(bytes)` | holding more than this at once |
| `fail_at(n)` | the `n`th request, to walk through every place where memory can run out |

`run` also returns what it saw: number of requests, the largest, the peak and the refusals.

## Limits

- A refusal looks like memory running out: `try_reserve` returns an error; other code ends the process, after the backtrace.
- Limits cover one thread: the one that calls `run`.
- A panic allocates too, so a very small limit turns a panic into an abort.
- For tests. If you only want a ceiling on a program's memory, look at the [`cap`](https://crates.io/crates/cap) crate.

## License

MIT or Apache-2.0, at your choice.

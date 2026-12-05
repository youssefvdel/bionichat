# Constraints

The bar this repo holds itself to, written down so it is measured instead of
remembered. Every rule here has a command or a lint that fails when it is
broken; a rule with no checker is a wish, not a constraint.

Run everything with `cargo` — there is no JS build.

| # | Rule | Threshold | Enforced by |
|---|---|---|---|
| 1 | One production `.rs` file | **≤ 600 lines** | `scripts/check-file-size.sh` |
| 2 | One function | **≤ 100 lines** | `cargo clippy -- -D warnings` (`too_many_lines`) |
| 3 | One function's parameters | **≤ 6** | `cargo clippy -- -D warnings` (`too_many_arguments`) |
| 4 | One type's complexity | **≤ 250** | `cargo clippy -- -D warnings` (`type_complexity`) |
| 5 | Lints | **zero warnings** | `cargo clippy --workspace --all-targets -- -D warnings` |
| 6 | Unsafe code | **none**, except `std::env::set_var`/`remove_var` at startup or in test setup, each with a `// SAFETY:` comment | `#![forbid(unsafe_code)]` in `crates/bionichat`; review for the three environment calls |
| 7 | `unwrap`/`expect` | startup invariants only, with a message | review; clippy `unwrap_used` would ban the startup ones too |
| 8 | `#[allow(...)]` | needs a named reason and an expiry or tracked TODO | review |
| 9 | New behaviour | a test that failed first | `cargo test` |
| 10 | Fake data in a production path | **never** | review |
| 11 | Errors | returned or surfaced, never swallowed | review; `Result` at every I/O boundary |

## How each number is checked

```sh
bash scripts/check-file-size.sh
cargo clippy --workspace --all-targets -- -D warnings
cargo check --workspace --all-targets
cargo test -p bionichat-core
cargo test -p bionichat --test ergonomics
```

`clippy.toml` sets the thresholds (`too-many-lines-threshold = 100`,
`too-many-arguments-threshold = 6`, `type-complexity-threshold = 250`) and the
root `Cargo.toml` denies the three lints for every workspace member that opts
in with `[lints] workspace = true`.

## Why these numbers

- **600 lines a file.** Past that a file stops being one idea, and a reviewer
  reads the shape of the file instead of the change. Splitting is cheap; a
  2,000-line file is not.
- **100 lines a function.** Beyond a screen and a half, branches stop being
  visible at once, and a function with two responsibilities hides the second.
- **6 parameters.** Past six, call sites reorder arguments silently. Group the
  ones that travel together into a struct — `CallRecord` exists for that reason.
- **Zero warnings.** A warning allowed once is a warning allowed everywhere.
- **No `unsafe`, with one named exception.** Rust 2024 made mutating the
  process environment unsafe, because another thread may be reading it. The
  three call sites are all outside any concurrent work: `tools/tunnel/src/main.rs`
  sets `HOME` from `USERPROFILE` before the client starts, and
  `crates/bionichat-core/src/tunnel.rs` sets and removes `BIONICHAT_TUNNEL_BIN`
  in a test that runs alone. Each carries a `// SAFETY:` comment saying why it
  cannot race. Nothing else may use `unsafe`; `crates/bionichat` forbids it
  outright with `#![forbid(unsafe_code)]`, and every other crate keeps that
  attribute where the compiler allows it today.

## Exceptions, and why they are exceptions

- **`self-replace`** (the updater's swap) is third-party code that uses
  `unsafe` and, on Windows, a `.CRT$XCV` pre-main hook to schedule the old
  binary's deletion. The alternative is a second helper executable, which is
  the thing the one-exe install exists to avoid. Accepted deliberately; it is
  the only dependency that runs code before `main`.
- **`vendor/opentunnel`** is upstream third-party code. It keeps its own lint
  policy and is out of the file-size and workspace-lint gates: we do not
  reformat or refactor a vendored crate to meet our house style. The hub reaches
  it through its public API only.
- **The `#[allow(dead_code)]` on `PublishedImage::name`** documents a field the
  URL still uses but nothing reads back; it is kept for the link's file name.
  It is a single field, not a module-wide silence.

## Adding a rule

Write the check first. A rule that cannot fail is decoration: break it on
purpose, watch the gate go red, then leave it in.

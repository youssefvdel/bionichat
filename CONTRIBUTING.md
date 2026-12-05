# Contributing

Issues and pull requests are welcome. Keep changes small and explain the
"why" in the commit message.

## Build

Rust 1.95 or newer. One workspace, no JavaScript.

```bash
cargo build -p bionichat      # the window (Rune; pinned rev in Cargo.toml)
cargo run   -p bionichat
```

First build downloads Rune from git and compiles wgpu; it takes a few minutes
once and is cached in `target/` after that. Debug builds are large (816 MB);
that is Rune's debug info, not a leak.

## Checks before a pull request

Every rule below is written down, with its threshold and why, in
[CONSTRAINTS.md](CONSTRAINTS.md). Run all of them:

```bash
bash scripts/check-file-size.sh   # no production .rs over 600 lines
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p bionichat-core      # hub, registry, policy, tunnel, settings
cargo test -p bionichat --test ergonomics
git diff --check
```

`cargo test -p bionichat --test ergonomics` runs the headless scenes and checks
target sizes and contrast against the rendered tree (`docs/UI-MATH.md`). If it
fails it names the element and the number; fix the UI, not the threshold.

The window needs no GPU on CI to *build*; running it does.

## Style

- Rust: `cargo fmt`, clippy clean, no `unwrap` on paths a user can reach.
- No file over 600 lines, no function over 100, no function with more than six
  parameters. If a change needs more, split it — `scripts/check-file-size.sh`
  and `clippy` fail otherwise.
- Colours, sizes and text styles come from `rune_theme_opencode::kit(..)` and
  `rune-kit` components. A raw hex in the window is a bug: it will drift from
  OpenCode and break the contrast test when the pin moves.
- Commit subjects: `area: what changed`, imperative, under 72 characters.

## Security

Do not open a public issue for a vulnerability. See [SECURITY.md](SECURITY.md).

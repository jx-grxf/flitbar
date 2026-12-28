# Contributing

Flitbar is at the very beginning, so ideas and bug reports help the most. Open an issue before a larger change so we agree on the direction. English and German are both fine.

## Build and test

You need Windows 11, stable Rust and the Visual Studio C++ build tools.

```powershell
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

CI runs the same checks.

## Pull requests

- Open it against `dev`. Betas are built from there, and `main` holds what is stable.
- One topic per pull request, with screenshots for visible changes.
- Commit messages in English, starting with a verb: "Rank recently used apps first".
- Every `unsafe` block needs a `// SAFETY:` comment. Clippy enforces this.
- Comments explain why something is done, not what the line does.

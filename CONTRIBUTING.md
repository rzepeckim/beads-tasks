# Contributing

Bug reports and pull requests are welcome.

1. Open an issue first for anything larger than a small fix.
2. Branch from `main` (`feat/...`, `fix/...`, `docs/...`).
3. Before pushing run `cargo fmt`, `cargo clippy --all-targets -- -D warnings` and `cargo test`.
4. Keep one logical change per pull request and add a test where the logic allows it.
5. For visible changes attach a screenshot. Use the demo projects (`scripts/try-demo.sh`), never real data.

Guidelines: native AppKit controls first, no web views, and a new dependency needs a good reason.

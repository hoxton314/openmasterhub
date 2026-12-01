# Contributing

Pull requests go to `main`; the maintainer reviews and merges them.

## Templates and integrations

The Library in the app is open to contributions, with your name on what you add:
[`library/README.md`](library/README.md) has the format, the rules and the steps. A merged
template reaches every user within about an hour, without an app release.

## Code

```sh
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cd app && npm ci && npm run check && npm test
```

[`README.md`](README.md) describes the layout, [`docs/ROADMAP.md`](docs/ROADMAP.md) what is
planned and [`docs/PROTOCOL.md`](docs/PROTOCOL.md) the wire protocol. Match the style around your
change: short doc comments, `anyhow` errors, `log` for diagnostics. Platform code stays behind
`cfg`, and Linux behaviour stays as it is unless the change is about it.

Two rules that are easy to miss:

- Never send hardware mode to a module, not even in a test: it ignores software mode until it is
  replugged.
- Keep device serial numbers and anything taken from a game out of commits.

# Contributing

For anything bigger than a fix, open an issue first. A change in what a figure
means starts in [`openspec/specs`](openspec/specs): change the rule there, then
the code and its test.

Before opening a pull request:

```bash
cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

After changing the document, write again its schema and the types of the example:

```bash
cargo run --example schema > schema/snapshot.v1.json
```

```bash
npm --prefix examples/nextjs run types
```

## Where things go

What a figure means is in `domain`, which reads nothing and can be tested with
plain values. What a site answers is in `sources`, one module for each. A new
figure usually is: its request in `sources`, its field in `domain/src/collected.rs`
(stored) and `domain/src/stored.rs` (read back), its longest age in
`freshness.rs`, its limits in `rules.rs` and its place in `snapshot/`.

## Rules

- A missing figure is `unavailable` with its reason. It is never a zero, an old
  value or a neutral verdict.
- Fixtures are made up. Do not commit an answer of a real source.
- A new source needs its row in the README, with its terms read: they have to
  allow showing the figure on a public page.
- No keys, account ids or addresses of a deployment.
- Commit messages say what changes.

## Fixtures

`fixtures/generate.py` writes the made-up tables, and
`fixtures/upstream/generate.py` the made-up answers of the sources. What comes out
of them is committed too: the `.document.json` files are what the API answers, and
the `.items.json` and `.prediction.json` ones what the collectors store. When a
change moves a figure on purpose, write them again and look at the difference:

```bash
UPDATE_DOCUMENTS=1 cargo test -p api --test documents
```

```bash
UPDATE_ITEMS=1 cargo test -p collector --test items
```

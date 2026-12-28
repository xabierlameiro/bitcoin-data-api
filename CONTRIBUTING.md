# Contributing

For anything bigger than a fix, open an issue first. A change in what a figure
means starts in [`openspec/specs`](openspec/specs): change the rule there, then
the code and its test.

Before opening a pull request:

```bash
cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

After changing the document, write its schema again:

```bash
cargo run --example schema > schema/snapshot.v1.json
```

## Rules

- A missing figure is `unavailable` with its reason. It is never a zero, an old
  value or a neutral verdict.
- Fixtures are invented. Do not commit an answer of a real source.
- A new source needs its row in the README, with its terms read: they have to
  allow showing the figure on a public page.
- No keys, account ids or addresses of a deployment.
- Commit messages say what changes and nothing else, without `Co-authored-by`
  lines.

## Fixtures

`fixtures/generate.py` and `fixtures/upstream/generate.py` write the invented
items and answers. The `.dashboard.json`, `.prediction.json` and `.items.json`
files are the output of the first version of the project, in TypeScript, for those
same inputs. Nothing writes them any more, so if a rule changes on purpose, change
the expected figure by hand and say why.

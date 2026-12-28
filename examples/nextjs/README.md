# Next.js example

One server-rendered page that reads `GET /v1/snapshot`, with types generated from
[the JSON Schema](../../schema/snapshot.v1.json). A figure that is missing shows a
dash and the reason. The token stays on the server.

## Run it

From the repository root, start the API with invented data:

```bash
cargo run -p api -- --fixture fixtures/gaps.json
```

Then, in `examples/nextjs`:

```bash
cp .env.example .env.local && npm ci && npm run dev
```

## Regenerate the types

`npm run types` rewrites `lib/snapshot.gen.ts`. Run `npm run check` afterwards.

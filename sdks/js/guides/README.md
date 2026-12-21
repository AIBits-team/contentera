# Public documentation

Use the [SDK example prerequisites](../README.md#run-the-17-examples). From `sdks/js` run

```sh
pnpm install --frozen-lockfile
pnpm docs:build
python3 -m http.server 8000 --bind 127.0.0.1 --directory site
```

Open http://127.0.0.1:8000. The Web SDK workflow uploads the same static files as
`public-documentation`. Publish only that artifact. No private checkout is needed.

The build reads the public README quickstart, the SDK framework table, the guide below
and up to 50 first-parent commits. It starts a disposable server, creates a sample
collection and retrieves OpenAPI as the temporary administrator. Chrome checks each
page, local link and fragment. SDK example links are checked against the checkout. Other external URLs are checked for syntax only.

Edit the source sections or [upgrade guide](upgrade.md), then rebuild. For a fuller
history in a shallow checkout, fetch more commits before building.

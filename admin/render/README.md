# External website delivery

In Website Studio open **Live site → Review published build**. Only an administrator with publish access can deploy. Review uses the published revision, so unsaved private changes stay private. Approvals expire in ten minutes.

- **Export reviewed website** produces a ZIP without activating a release. Static ZIP contains the website at its root. Extract to a dedicated domain root with directory index support.
- **Save for external hosting** records a release without touching localhost port 8082. Open **External hosting & export**, select a release and destination, then confirm the displayed domain and release. A rollback is another deployment of a previously saved release.
- **Replace local live site** affects port 8082 only. Local restore also affects only that port.

The Docker package includes Caddy and a Compose file. Extract into a fresh directory on the VPS. With a hostname configured, point DNS to the VPS and allow inbound ports 80 and 443 for certificate management. Run `docker compose up -d`. Without a hostname it binds to loopback port 8090 for testing. Workers packages include Wrangler configuration. Pages packages target an existing project. Both include upload instructions. Never upload the whole provider bundle as a public directory. Only serve the public subdirectory.

## Optional direct deployment

On the trusted Docker host, set CONTENTERA_HOSTING_DIR to an absolute path outside the checkout. Create a writable sites directory and private tokens directory inside it. The delivery process uses UID 1000. Restrict access to the operator and delivery process. Create targets.json with only the destinations needed, using real CMS site IDs and dedicated domains.

```json
[
  {"name":"kyoto-workers","provider":"workers","site":"SITE_ID","domain":"travel.example.org","account":"0123456789abcdef0123456789abcdef","project":"kyoto"},
  {"name":"kyoto-pages","provider":"pages","site":"SITE_ID","domain":"guides.example.org","account":"0123456789abcdef0123456789abcdef","project":"guides","branch":"main"},
  {"name":"kyoto-vps","provider":"vps","site":"SITE_ID","domain":"walks.example.org"},
  {"name":"kyoto-custom","provider":"custom","site":"SITE_ID","domain":"trips.example.org","endpoint":"https://publisher.example.org/upload"}
]
```

For each Workers, Pages or custom destination, mount a dedicated scoped bearer token as tokens/NAME where NAME is the target name. Keep secrets out of targets.json, source control, website JSON and exported files. The operator controls all endpoints. Changing configuration requires recreating delivery.

```sh
docker compose -f infra/docker-compose.yml -f infra/hosting.yml --profile app up -d --build --no-deps delivery
```

Keep the existing API and Studio running. Use the same Compose project and existing overrides. Keep management port 8083 private. Use one delivery process per release volume.

Workers uses Wrangler to bind a custom domain in an existing Cloudflare zone. For Pages, connect the domain and enable HTTPS in the provider console first. Set branch to the project's production branch. For VPS, run delivery on the VPS and point a local web server at sites/NAME/current. The adapter writes an immutable directory and switches the current symlink. For example, a Caddy site can use the following configuration with the correct absolute path.

```
walks.example.org {
    root * /srv/contentera/sites/kyoto-vps/current
    file_server
}
```

A custom endpoint receives a bearer-authenticated POST with application/zip and X-Contentera-Release. It must serve the ZIP at the domain root and return 2xx. Redirects are rejected. Keep the endpoint on infrastructure controlled by the operator.

All adapters verify HTTPS by comparing /contentera-release.txt with the selected release digest. A failed check can mean DNS, TLS or cache propagation is pending. Use **Verify HTTPS** again before retrying deployment. An unverified result does not undo provider changes. Keep the marker uncached and preserve previous releases for rollback. Redeploying a release won't restore DNS changes or external state.

Content Studio MCP can inspect the local public release using studio_deployment_status. Deployment confirmation stays in Studio.

## Public CMS content

Review fetches data with guest permissions. Collection widgets include up to 100 newest records per binding, with only the configured title, body and category fields. The entire selected set is public, including records outside the first visible page. Search and pagination operate on that set. Keep confidential data out of guest-readable fields. Forms still require a dynamic submission backend.

Exports and staged releases retain reviewed snapshots. For local delivery, opt into refresh in production review. Pages containing CMS lists or articles refresh on the first visit and again on demand after 60 seconds. Concurrent requests share the refresh. If a read fails or the installed runtime differs from the release, delivery serves the reviewed snapshot. Replace the release to remove previously published content, including copies in snapshots.

Full reviews check dependencies and reuse unchanged HTML in a bounded process cache. Countdown pages bypass it. Uploaded photos are resized within 1920 by 1920 and converted to WebP when smaller. Animated media retains its original format.

Run `pnpm test:render` followed by `pnpm audit:site` from admin with Chrome installed. The audit starts the starter site on a temporary port and checks mobile home and guides pages. These are lab measurements, separate from field performance on real websites.

## Fonts

Themes can use ten open fonts (SIL Open Font License 1.1). `render/builder.mjs` copies the Latin and Vietnamese files into the build. Each page declares only the families that it uses, and each release and export carries those files with `font-licenses.txt`. Visitors never contact a font service.

# External website delivery

In Website Studio open the **Publish** tab. It checks the website as a visitor and lists what must be fixed before it can go live, for example a collection that the Public role cannot read. **Publish website** saves the draft, approves it and puts it live in one step. Only an administrator with publish access can do this. Other publishers can approve changes.

- Every publish keeps a version with its number, date and author. **Restore** puts an earlier version live again without changing the draft. Publishing the same content twice keeps the same number.
- **Where it goes** starts with this computer, port 8082. That place holds one website at a time, so publishing a second website replaces the first one after a warning. Configured destinations are listed here too.
- **Download** gives the newest version as a static ZIP with the website at its root. Before the first publish it saves version 1 without putting it live. Extract to a dedicated domain root with directory index support. Serve `404.html` for unknown addresses if the host allows it.

The tab works from the admin at localhost:8081. From another address publishers can only approve changes.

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
    encode gzip zstd
    try_files {path} {path}/index.html
    @assets path_regexp ^/(img|icon|font|site|studio)-[a-f0-9]+\.[a-z0-9]+$
    header @assets Cache-Control "public, max-age=31536000, immutable"
    handle_errors {
        header Cache-Control no-cache
        rewrite * /404.html
        file_server
    }
    file_server
}
```

A custom endpoint receives a bearer-authenticated POST with application/zip and X-Contentera-Release. It must serve the ZIP at the domain root and return 2xx. Redirects are rejected. Keep the endpoint on infrastructure controlled by the operator.

All adapters verify HTTPS by comparing /contentera-release.txt with the selected release digest. A failed check can mean DNS, TLS or cache propagation is pending. Use **Verify HTTPS** again before retrying deployment. An unverified result does not undo provider changes. Keep the marker uncached and preserve previous releases for rollback. Redeploying a release won't restore DNS changes or external state.

Content Studio MCP can inspect the local public release using studio_deployment_status. Deployment confirmation stays in Studio.

## Public CMS content

Publishing fetches data with guest permissions. Collection widgets include up to 100 newest records per binding, with only the configured title, body and category fields. The entire selected set is public, including records outside the first visible page. Search and pagination operate on that set. Keep confidential data out of guest-readable fields. Forms still require a dynamic submission backend.

Exports and staged releases retain reviewed snapshots. For local delivery, **Keep article lists up to date** turns refresh on. Pages containing CMS lists or articles refresh on the first visit and again on demand after 60 seconds. Concurrent requests share the refresh. If a read fails or the installed runtime differs from the release, delivery serves the reviewed snapshot. Replace the release to remove previously published content, including copies in snapshots.

Full reviews check dependencies and reuse unchanged HTML in a bounded process cache. Countdown pages bypass it. 
## Pictures

Each library photo becomes WebP files at 480, 960, 1440 and up to 1920 pixels wide, next to the page instead of inside it. The browser downloads the size that fits the screen. Pictures below the first section load when a visitor scrolls near them. Animated pictures keep their original file. File names contain a digest of the content, so they are served with a one-year immutable cache header. A release can hold up to 36 MB of pictures and fonts. Releases saved by earlier versions still activate and roll back.

## Search and sharing

Set these in Website Studio under **Theme → Search and sharing**. Each page gets a title, description, social preview and tab icon. With a web address set, the output also has canonical links, `sitemap.xml`, and 1200 by 630 JPEG sharing images. Pages hidden from search get `noindex` and stay out of the sitemap. Search engines decide themselves whether to follow these hints, so do not use them to protect private pages.

Unknown addresses show a page with the website's own header, footer and theme. Create a page with the path `/404` to replace it.

Run `pnpm test:render` followed by `pnpm audit:site` from admin with Chrome installed. The audit starts the starter site on a temporary port and checks mobile home and guides pages. These are lab measurements, separate from field performance on real websites.

## Slides, players and flash banners

Pages with a carousel (new design), a YouTube video, an autoplaying video, a flash banner, a Vimeo video, a map, a popup, a floating button, a section menu, a before and after slider, a moving logo strip or a full-screen gallery load `site-*.js`, about 5 KB compressed, instead of the full Studio runtime. Without scripts, slides still scroll, the YouTube cover links to YouTube, videos keep their controls and banners follow the dates known at build time.

YouTube (through youtube-nocookie.com), Vimeo and OpenStreetMap are contacted only after a visitor presses play or Show map. If your own server sends a Content Security Policy, allow `frame-src https://www.youtube-nocookie.com https://player.vimeo.com https://www.openstreetmap.org`. Local delivery already does.

Flash banner dates are checked in the browser, so a banner starts and ends on time without a new release. A closed banner is remembered in the visitor's browser storage. The text of a scheduled banner is part of the public page before it starts, so keep secrets out of it.

## Fonts

Themes can use ten open fonts (SIL Open Font License 1.1). `render/builder.mjs` copies the Latin and Vietnamese files into the build. Each page declares only the families that it uses, and each release and export carries those files with `font-licenses.txt`. Visitors never contact a font service.

## Animations and conditions

Studio's **Animation** tab gives an element up to three animations and a rule for who sees it. The settings are stored as checked values in `motions` and `show`, never as code (`src/lib/website/motion.ts`). Published pages carry them in `data-motion` and `data-show`, and the same `site-*.js` plays them with the browser's own animation features. The file is about 4 KB compressed.

- Content is visible in the HTML. Only the running script hides an element that is about to appear, so a blocked script never hides anything.
- Visitors who ask for reduced motion get the finished page. Printing shows every element.
- Scroll-following effects need `ViewTimeline`. Other browsers show the element without movement.
- Conditions use the screen width, the visitor's clock, the `utm_campaign` value of the current address and the kind of visitor. They run in the browser, so a hidden element stays in the page source. Keep secrets out of it.
- First and returning visitors are told apart only after the owner turns on **Remember returning visitors**. It stores `visited` in local storage and `visit` in session storage. While it is off, that condition is ignored. "Once per visit" uses session storage as well.

The sandboxed build preview blocks scripts and shows the finished page. Use **Test flow** to play a page as a chosen visitor.

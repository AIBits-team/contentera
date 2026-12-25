# External website delivery

In Website Studio open the **Publish** tab. It checks the website as a visitor and lists what must be fixed before it can go live, for example a collection that the Public role cannot read. **Publish website** saves the draft, approves it and puts it live in one step. Only an administrator with publish access can do this. Other publishers can approve changes.

- Every publish keeps a version with its number, date and author. **Restore** puts an earlier version live again without changing the draft. Publishing the same content twice keeps the same number.
- **Where it goes** starts with this computer, port 8082. That place holds one website at a time, so publishing a second website replaces the first one after a warning. Configured destinations are listed here too.
- **Download** gives the newest version as a static ZIP with the website at its root. Before the first publish it saves version 1 without putting it live. Extract to a dedicated domain root with directory index support. Serve `404.html` for unknown addresses if the host allows it.

**Delete a website** with the bin on its card in Website Studio. This removes its pages, its versions and its connections, and port 8082 shows the sample again if the website was live there.

- For each connected place the administrator chooses: take the website offline, or leave it. Taking it offline deletes the Pages project or Netlify site with everything in it, or the website's files on your own server.
- Nothing is deleted in Contentera until every chosen place is offline. After an error the remaining places keep their connection, so it can be tried again.
- A website that stays online keeps its pages, but its forms stop working.
- Destinations from a settings file are not changed. Take the website offline there yourself.
- Your own server needs a package that knows how to delete websites. For an older one, copy the new files over the old ones and run `docker compose up -d --force-recreate`. The websites stay.
- Pictures, fonts and form answers stay in the CMS.
- From another address than localhost:8081 Studio cannot see where a website is online. It says so, and a version that is online stays there.

The tab works from the admin at localhost:8081. From another address publishers can only approve changes.

The Docker package includes Caddy and a Compose file. Extract into a fresh directory on the VPS. With a hostname configured, point DNS to the VPS and allow inbound ports 80 and 443 for certificate management. Run `docker compose up -d`. Without a hostname it binds to loopback port 8090 for testing. Workers packages include Wrangler configuration. Pages packages target an existing project. Both include upload instructions. Never upload the whole provider bundle as a public directory. Only serve the public subdirectory.

## Cloudflare Pages

An administrator connects a Cloudflare account in the **Publish** tab: **Connect → Cloudflare Pages**. No settings file is needed.

1. **Open Cloudflare** opens the token page with the right permissions selected: Cloudflare Pages edit and Account Settings read. Create the token and paste it.
2. Choose a name, or a Pages project that exists. Projects connected to a Git repository are not offered, because the next push would replace the website. The free `pages.dev` address is shown before anything is public.
3. Publish. Wrangler uploads the files, then the service opens the free address and compares it with the version it sent.

An address of your own can be added later. Create the CNAME record that the tab shows. The tab checks it when it opens and each minute while it is open. An address without `www`, such as `example.org`, only works when Cloudflare manages the domain.

- Connected accounts and their keys are in `clouds.json` in the release volume, readable by the delivery process only. They are not encrypted, so protect that volume and its backups. A key is never sent back to the browser.
- When Cloudflare refuses a key, the tab asks for a new one and then sends the version again. The website stays online meanwhile.
- **Remove this connection** deletes the key here. The project stays in Cloudflare.

## Netlify

**Connect → Netlify** has the same steps and keeps its keys in the same file. The differences:

- A Netlify personal access token cannot be limited, so it opens the whole account of its owner.
- Names are shared by everyone on Netlify. A name that is taken is refused, and another one can be chosen.
- Each new version uses credits of the Netlify plan (15 of 300 a month on the free plan, December 2026). A version that Netlify still has is restored instead of uploaded again.
- Netlify accepts 3 versions a minute and 100 a day.
- `www.example.org` and `example.org` belong together, so the tab shows a record for each. Netlify forwards the second one.
- The files are sent with the Netlify API. No extra tool is needed.

## Optional direct deployment

On the trusted Docker host, set CONTENTERA_HOSTING_DIR to an absolute path outside the checkout. Create a writable sites directory and private tokens directory inside it. The delivery process uses UID 1000. Restrict access to the operator and delivery process. Create targets.json with only the destinations needed, using real CMS site IDs and dedicated domains.

```json
[
  {"name":"kyoto-workers","provider":"workers","site":"SITE_ID","domain":"travel.example.org","account":"0123456789abcdef0123456789abcdef","project":"kyoto"},
  {"name":"kyoto-pages","provider":"pages","site":"SITE_ID","domain":"guides.example.org","account":"0123456789abcdef0123456789abcdef","project":"guides","branch":"main"},
  {"name":"kyoto-vps","provider":"vps","site":"SITE_ID","domain":"walks.example.org"},
  {"name":"kyoto-remote","provider":"remote","site":"SITE_ID","domain":"www.example.org","aliases":["example.org"],"endpoint":"https://deploy.example.org"},
  {"name":"kyoto-custom","provider":"custom","site":"SITE_ID","domain":"trips.example.org","endpoint":"https://publisher.example.org/upload"}
]
```

For each Workers, Pages, remote or custom destination, mount a dedicated scoped bearer token as tokens/NAME where NAME is the target name. Keep secrets out of targets.json, source control, website JSON and exported files. The operator controls all endpoints. Changing configuration requires recreating delivery.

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
    @assets path_regexp ^/(img|icon|font|site|studio|box)-[a-f0-9]+\.[a-z0-9]+$
    header @assets Cache-Control "public, max-age=31536000, immutable"
    @boxes path /box-*
    header @boxes Content-Security-Policy "sandbox allow-scripts allow-forms allow-popups allow-popups-to-escape-sandbox; default-src 'self' https: data: blob: 'unsafe-inline' 'unsafe-eval'; connect-src https: wss:; base-uri 'none'"
    handle_errors {
        header Cache-Control no-cache
        rewrite * /404.html
        file_server
    }
    file_server
}
```

### A website on another server

The `remote` provider sends the whole website to a server of yours that runs `render/remote`: Caddy for HTTPS and a small receiver. One server can host many websites. Nothing is compiled there, because it uses the stock `caddy:2-alpine` and `node:22-bookworm-slim` images.

An administrator connects a server in the **Publish** tab: **Connect → Your own server**. Enter the web address, download the server package, start it and press **Check connection**. No settings file is needed. The next website can use the same server without a new package.

- Connected servers and their keys are in `servers.json` in the release volume, readable by the delivery process only. They are not encrypted, so protect that volume and its backups. A key leaves the service only inside the server package.
- `www.example.org` also connects `example.org`, and the other way round. The second address forwards to the first.
- **Remove this connection** makes Contentera forget the server and its key. The website there stays online. Connecting the same server again needs a new package on it.

The same setup with settings files, for an installation that is managed as code:

1. Point three kinds of DNS records at the server: a deploy address such as `deploy.example.org`, the website's main address, and any other address that should forward to it. Open ports 80 and 443. No other service can use them.
2. Make the package. It contains a new random key, so treat it as a secret and delete it after setup.

   ```sh
   docker compose -f infra/docker-compose.yml --profile app exec -T delivery \
     node render/remote/package.mjs deploy.example.org SITE_ID www.example.org example.org > remote.zip
   ```

3. Copy the `contentera-server` folder to the server and run `docker compose up -d` in it. If your umask is stricter than 022, first run `chmod 644 Caddyfile compose.yaml receiver.mjs`, because the containers read them as another user.
4. On the CMS host, add the entry from `cms/targets.json` to your targets.json and copy `cms/tokens/NAME` into the tokens directory, readable by UID 1000. Recreate delivery with the command above.
5. Save a release for external hosting, select this destination and deploy.

With settings files, for another website on the same server, add a target with the same endpoint and a copy of the same token file under the new target's name. An address stays with the first website that uses it. A website can move to a new main address, and its old address keeps working when it is listed in `aliases`.

- The new version is stored completely before visitors see it. A failed upload changes nothing.
- The server keeps the 10 newest versions. Deploying one of them again only switches it on, without an upload.
- The first visit to an address requests its certificate. The receiver allows this only for connected addresses.
- Websites stay online while the CMS is stopped. CMS lists stay as they were at the last deploy.
- The key can replace every website on that server. To change it, edit `.env` on the server, run `docker compose up -d`, and update the token files. For a server from the Publish tab, remove every connection to it, then connect it again and start the new package.
- Back up the `websites` volume, or deploy the releases again after a loss.
- On a host that ends HTTPS itself, run only the receiver on port 8080. The host must pass the original `Host` header. Keep port 8081 private. This setup is not tested yet.

A custom endpoint receives a bearer-authenticated POST with application/zip and X-Contentera-Release. It must serve the ZIP at the domain root and return 2xx. Redirects are rejected. Keep the endpoint on infrastructure controlled by the operator.

All adapters verify HTTPS by comparing /contentera-release.txt with the selected release digest. A failed check can mean DNS, TLS or cache propagation is pending. Use **Verify HTTPS** again before retrying deployment. An unverified result does not undo provider changes. Keep the marker uncached and preserve previous releases for rollback. Redeploying a release won't restore DNS changes or external state.

Content Studio MCP can inspect the local public release using studio_deployment_status. Deployment confirmation stays in Studio.

## Public CMS content

Publishing fetches data with guest permissions. Collection widgets include up to 100 newest records per binding, with only the configured title, body and category fields. The entire selected set is public, including records outside the first visible page. Search and pagination operate on that set. Keep confidential data out of guest-readable fields. Forms still require a dynamic submission backend.

Exports and staged releases retain reviewed snapshots. For local delivery, **Keep article lists up to date** turns refresh on. Pages containing CMS lists or articles refresh on the first visit and again on demand after 60 seconds. Concurrent requests share the refresh. If a read fails or the installed runtime differs from the release, delivery serves the reviewed snapshot. Replace the release to remove previously published content, including copies in snapshots.

Full reviews check dependencies and reuse unchanged HTML in a bounded process cache. Countdown pages bypass it. 

## Styles

Each page has one CSS file, `site-<digest>.css`, and no inline styles. Pages with the same styles share a file. Browsers keep it until its content changes.

- `sheet.mjs` takes only the rules for classes that the page uses from the website sheet, in the same order. Pages with tabs or lists also get the classes that those can change to.
- Values that the owner chose, such as a color or a width, become a short class (`src/lib/website/own.ts`). The same values give the same class on the server, in the browser and in both engines.
- The security policy of the local website allows styles from files only. Exceptions: the closed box of the HTML and CSS widget, by digest, and websites with Google Tag Manager or custom code, which bring their own styles. Versions published before this change keep their styles inside the page.
- Scripts still set a few values while a page runs, such as the position of a before and after slider.
- Your own server needs a package that accepts CSS files. For an older one, publishing stops with a message. Copy the new files over the old ones and run `docker compose up -d --force-recreate`.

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

## Forms

Pages with a form load `site-*.js`, which checks the answers and sends them to `POST /_forms/<website>/<form>` on this service. `render/answers.mjs` checks them again against the questions of the live versions, sorts out spam, applies the limits and stores them as a guest. Websites on another server need the address of this service or an email button, chosen in the Publish tab. Behind a proxy, set `FORMS_ADDRESS_HEADER` to the header with the visitor's address.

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

## Connected services and the cookie banner

Studio's **Connections** view stores the IDs of Google Tag Manager, Google Analytics, Meta Pixel, TikTok Pixel and Google Search Console in `connections`, and the banner's words and position in `banner` (`src/lib/website/connections.ts`).

- Pages of such a website load a second `site-*.js` with the banner and the services (`render/consent.mjs`, under 2 KB compressed). Other websites do not get it. Nothing contacts a service before the visitor accepts its purpose, statistics or marketing. The choice is kept in local storage for a year.
- Google's tags get consent mode signals: everything denied first, then the visitor's answer. When a visitor takes a choice back, the script removes the services' cookies and reloads the page.
- With **I use another cookie banner** the services load right away and no signals are sent.
- The Search Console code is a `<meta>` tag on the home page.

An administrator reviews new or changed services when publishing. The service enforces it: `/deploy`, `/deploy-live`, `/stage` and the review `/export` need `options.outside`, a list such as `["gtm:GTM-ABC1234"]` that matches the reviewed build exactly. Custom code adds `code:<id>:<JSON of the code, place, permission and pages>`, so a changed letter needs a new review. `/review` with `options.outside: false` builds the website without services, custom code and banner. `/quiet` with `release`, `active` and `options.staged` takes them off the live version and leaves the draft alone.

Outside code is never delivered to an address that is also in `STUDIO_ORIGINS` or `CMS_URL`, because it could act with the account of a signed-in person there.

Local delivery widens its Content Security Policy only for a release with outside code, and only for the hosts of its services (`render/policy.mjs`). Google Tag Manager and custom code can load anything, so with them scripts from every HTTPS address and inline code are allowed. Other hosts send no policy. If your own server sends one, use `policyFor` as the list of addresses to allow.

### Custom code

`code` in the document holds pieces of HTML for the whole website or for chosen pages (`src/lib/website/snippets.ts`). Each has a place: the head, the start or the end of the page. Tags must be complete, so that a piece cannot break the page around it.

- Code that needs permission is published inside `<template data-wait="marketing">`, where nothing runs. After the visitor accepts, `src/lib/website/run.ts` puts it in its place and runs its scripts in order. Listeners for `DOMContentLoaded` and `load` still get their event.
- `document.write` does not work in code that waits, because the page has finished loading by then.
- Studio, its previews and the viewer never run custom code. **Open test page** sends the draft to `/test`, which answers with a key. The live port then serves it at `/_test/<key>/` for 30 minutes, only in a frame of `STUDIO_ORIGINS`. That is another origin than Studio, so the code cannot read a sign-in. The server keeps the last six in memory and nothing on disk.
- `render/test.mjs` runs first on the test page and tells Studio about errors, with the piece and its line.

`pnpm test:screens` runs the banner, custom code and the test page in Chrome with stand-ins for the services.

### Code on elements

An element can have JavaScript and a stylesheet (`code`), and up to three events for the connected services (`signals`), see `src/lib/website/element.ts`. Documents that use them are version 22.

- `prepare` in `compiler.mjs` runs before either engine. It turns the Tailwind classes and the CSS of each element into rules under one class, `c-<digest>`, and puts them at the end of the CSS file of the page. It also writes the files of Code widgets. A Tailwind class that does not exist is a warning. A mistake in JavaScript stops publishing, with the element, the page and the line.
- A stylesheet cannot load files or contain rules for the whole website.
- All entries of a content page share the code of their design, and it is prepared once (`page.of ?? page.id`).
- JavaScript runs as the body of `async function (element, event)`, when the page opens, or when the element is clicked or scrolls into view (`src/lib/website/acting.ts`). Code that needs permission waits like custom code. One failing element does not stop the others.
- A **Code widget** is its own file, `box-<digest>.html`, in a sandboxed frame. It cannot see the page, its cookies or its storage. `boxPolicy` in `policy.mjs` is its security policy. Local delivery, `_headers` and the Caddy example send it. **Your own server must send it too**, otherwise someone who opens the file itself runs its code at your address.
- JavaScript and Code widgets are outside code, so they need the same confirmation when publishing. Stylesheets and events do not.
- An own server needs a package that accepts these files. For an older one, publishing stops with a message.

## Two engines

The **Website engine** card in the Publish tab chooses how a website is built. The choice is saved in the website document (`engine: 'astro'`, version 20). Without it the Svelte engine builds the website, as before.

- Both engines render the same `Page.svelte` and the same head, styles, banner and custom code (`parts` in `compiler.mjs`), and `dress` gives both the same CSS file, so pages look the same.
- With Svelte, a page with a widget that runs in the browser loads the runtime for the whole page. With Astro, each such widget (tabs, modal, countdown, collection lists) is an island that loads its code when it comes into view. Other pages have no engine scripts.
- `astro/build.mjs` builds the Astro app once, with everything it needs in one folder. Publishing only runs it, so no package is installed and no code of a website is compiled.
- The `astro` container has no keys, no volumes and no way to the internet. The delivery service sends it the document and its public content, and gets finished pages back. Set `ASTRO_URL` for the delivery service. The port of the engine is `ENGINE_PORT`, 8084 by default.
- When the engine is missing or does not answer, publishing stops with the reason and the live website stays.
- Astro starts islands with short scripts inside the page. The security policy of the local website allows them by digest.

## Closed builder for themes

A theme is a package of Astro components, so it is code of other people. `themes/` compiles it and writes pages with it in a container of its own, `themes`. The next section says how websites use it.

- **Compile, once per install** (`compile.mjs`). It reads the theme's code but does not run it. A theme has sections such as `sections/Header.astro`, and may have parts, Svelte components, CSS, TypeScript and JSON. It imports only its own files and Svelte. Packages, settings files, `import.meta`, source maps, and styles that read other files are refused. Pictures and fonts are checked before that, in `pack.mjs`.
- **Pages** (`closed.mjs`). For each request, up to 100 pages, the theme gets a new JavaScript engine (QuickJS) inside WebAssembly. That engine has no files, network, settings or modules besides the theme itself. It stops after 20 seconds or at 128 MB.
- **Check** (`check.mjs`). The finished HTML may not hold inline styles, forms, frames, event attributes, files from other addresses, or scripts that are not in the package. Every script is left out unless the request names it in `allow`. An interactive component without permission keeps its HTML and loses its script.
- **Container.** No network at all, a read-only disk and no keys. It is reached through a socket file, `/themes/builder.sock` (`THEMES_SOCKET`). `POST /compile` takes `{ files }`, and `POST /pages` takes `{ server, scripts, pages, allow }`. An error with status 422 is for the author of the theme.

The limit for memory is the size of the WebAssembly memory. QuickJS has a limit of its own, which does not hold. Node's `--permission` is on as well, but its documentation says that it does not stop harmful code.

`world.js` stands in for the few things that Astro expects from a server, such as `URL` and `Response`. `Intl` and the internet are missing on purpose, with an error that says so. After an update of Astro, change the version in `themes/package.json` and `package.json`, update both lock files and run the tests. They compare the closed engine with Astro itself.

`themes.test.mjs` holds every way out that we know. Add a test there for each new idea.

## Theme packages

An administrator installs a theme in the Theme tab of Studio, from a `.zip` file of up to 10 MB. Every editor can then use it. A website with a theme uses the Astro engine, and its document (version 24, 25 with the settings below, or 26 with allowed scripts) keeps the ID, version and name of the theme in `package`. Its colors and fonts are copied to the usual website theme, so the owner can change them.

- **Install.** `pack.mjs` reads the file: names, sizes, `theme.json`, pictures (decoded and written again), drawings without scripts, and fonts. `themed.mjs` asks the closed builder to compile it and to draw every section once. A mistake is reported with its file and line, and nothing is installed. Themes are files in `themes/` of the release volume, with their sources, so a newer builder compiles them again by itself.
- **Versions.** A version never changes: another file with the same number is refused. A website stays on its version until somebody chooses another one. A theme that a draft or a live website uses is not removed.
- **Gallery.** "Change theme" opens a full-screen gallery with every installed theme and the six looks of the standard design. It shows them on a page of the website before anything changes. The owner can keep the colors, fonts or shapes of the website. Fonts that came with a theme leave with it.
- **Updates.** An update is a newer version that an administrator installed. Contentera does not look for updates on the internet. The Theme tab says that a version is ready, and the update screen shows the author's list of changes, which pages look different, and settings or sections that the new version no longer has. Pages are compared by the HTML of their theme sections and the styles that reach them (`themeupdate.ts`), so a page can count as changed when people hardly see a difference. The change goes into the draft. `package.from` keeps the version before, so the owner can go back while that version is installed.
- **Draw.** `Page.svelte` leaves a marker for each section that the theme draws, and `parts` in `compiler.mjs` puts the checked HTML there. Widgets without a design in the theme stay as they are. The styles of the theme apply only inside its own sections (`within` in `sheet.mjs`).
- **Studio** draws each section with the same builder (`theme-draw`) and shows it in a shadow root, so what people see is what visitors get.
- **When a section cannot be drawn**, publishing stops with the page, the section and the reason. The live website stays.
- **Limits.** Themes get no content beyond what the page shows. Scripts for visitors need permission, as the next part says.

### Scripts for visitors

A theme may bring scripts in its Astro components and interactive Svelte components (`client:load`, `client:idle`, `client:visible`). Installing a theme starts none of them.

- **Permission** is for one website and one script. `package.scripts` in the document has the file, its label, the day and a digest of the author's code. An update that changes the code or a file it imports turns that script off until an administrator allows it again. Changes to markup, styles, Astro or Svelte do not. `allowed` in `themes.ts` compares the digests, for Studio and for publishing.
- **Publishing** needs an administrator, and lists each script with its code under Outside code. "Publish without outside code" leaves them out.
- **Without permission** the pages are complete. Sections get `scripts` in `Astro.props`, and draw something that works without a script when it is `false`.
- **On the live website** scripts are files of the website, with digests for the few starting lines that Astro writes into the page. The rules of the page allow no other source. An allowed script can still see what visitors do and type there.
- **The sealed preview** (`/test` with `sealed`) lets people try the scripts first. The frame in Studio holds a page without scripts, and that holds the page with the scripts of the theme and no other outside code. It has no origin, so there is no storage, no cookies and no access to Studio, and its rules refuse requests, forms, pop-ups and other pages. `themed-site.test.mjs` tries these ways out. Browsers have no rule against three of them: a refused navigation and `preconnect` still contact the other host, and WebRTC can send data. So a harmful script could send out the words of that one draft page, and the screen does not promise otherwise.

### Making a theme

Everybody in Studio can write a theme as a draft. Only an administrator can install it. "Make a theme" in the gallery has four ways to start: from a brand, from a theme that is there, with an agent, or from a `.zip` file.

- **Drafts** (`drafts.mjs`) are files in `theme-drafts/` of the release volume, up to 20, each with its files in it. They are compiled and drawn by the closed builder like an installed theme, and no website can use them. Each change names the revision that the person saw, so nobody overwrites somebody else (409). Installing uses the same checks as a `.zip` file, and removes the draft.
- **The workshop** (`ThemeWorkshop.svelte`) shows the files beside a page of the website, or a page with every section. It saves and checks by itself, and says the file and line of a mistake. "Change it with AI" (`writeTheme` in `coder.ts`) gets the open file, `theme.json` and `styles.css` first and the others up to 60,000 characters. The answer is compiled, one mistake goes back to the model, and the person sees the changed lines and the preview before using it.
- **From a brand** (`brand.ts`, `ThemeBrand.svelte`): the browser reads the colors of the logo, and only the colors and the wish go to the model. It suggests three directions. Colors that make words hard to read are corrected, and the screen says so. Without AI, three looks are made from the colors. A look can go into the draft of the website, or become a theme.
- **A theme without sections** has only colors, fonts and shapes, and the standard design draws everything. It is not compiled.
- **The `.zip` file of an installed theme** is kept as the author sent it, so that a draft can start from it. Themes that were installed before this have none. The two samples work anyway.

An agent uses MCP at `http://localhost:8083/mcp` (`agents.mjs`) with its own token. The dialog makes an agent "Theme author" with a key for 7 days and the scope `themes.*`. The tools are `theme_guide`, `list_themes`, `start_theme`, `read_files`, `write_files`, `check_theme`, `draw_section`, `preview_theme` and `hand_over`. There is none for installing, allowing scripts or publishing, and an agent token is refused by the other theme actions. An agent changes only its own drafts and those of its owner. `preview_theme` gives an address on port 8082 that shows every section for 30 minutes, without scripts and without a way out. Agents use at most two of the three places for work at the same time. These calls do not count for the daily budget of the agent in the CMS.

### The theme file

`sample-themes/` has two complete examples, `field-notes/` and `signboard/`. The build writes them to `build-render/` as `.zip` files, and the install dialog offers those that are not installed. After a change to a sample, raise its version, because a version never changes.

```
theme.json        name, version, changes, colors, shapes, fonts, settings and sections
LICENSE
styles.css        shared styles, loaded by itself
preview.png       a picture for the theme list
sections/*.astro  one file for each section in theme.json
parts/*.astro     components that sections import
assets/           pictures and fonts of the theme
```

In `theme.json`, a section either `replaces` a widget, or is a new one with a `label` and `parts` (`heading`, `text`, `image`, `buttons`, `entries`). Its `fields` become controls in the side panel, with the type `text`, `long`, `choice` or `switch`. `start` has the first content of a new section. `changes` lists what is new in this version, as up to 12 short texts. `shapes` can set `corners` (0 to 40), `spacing` (0 to 64) and `shadow` (0 to 24); without them, the website keeps its own. `colors.dark` has `main`, `paper` and `text` for the dark version; without it, Studio makes them from the light ones. `scripts` names every file with a script for visitors, with a `label` and what it `does`. The installation stops when a file is missing there, or is named without a script. A script may import only files of the theme and Svelte. `settings` are fields like those of a section, but for the whole website: the owner changes them once in Theme settings, and every section gets them. Fonts are the name of a built-in font, or files of the theme with their weight and letters.

Each section gets these in `Astro.props`:

| Name | What it is |
| --- | --- |
| `level` | `1` for the main heading of the page, `2` for the others. Use it for the heading element. |
| `heading`, `text` | What the owner wrote, as plain text |
| `html` | Formatted text of an entry on a content page, or `null` |
| `image` | `{ src, srcset, alt }` or `null` |
| `buttons` | `{ label, href, outline }` |
| `links` | The links of the page, for menus: `{ label, href }` |
| `entries` | `{ label, detail, url, image }` |
| `columns`, `highlight` | For comparison tables and pricing |
| `fields` | The values of the section's own fields |
| `settings` | The values of the theme's own settings for the whole website |
| `scripts` | `true` when every script that this section uses is allowed on this website. Draw a version without them when it is `false` |
| `buttonStyle` | `theme`, `filled` or `outlined`: what the owner chose for all buttons. With `theme`, draw them as you like |

Use the variables `--theme-main`, `--theme-paper`, `--theme-text`, `--theme-font-headings`, `--theme-font-text`, `--theme-weight-headings`, `--theme-on-main` (words on the main color), `--theme-corners`, `--theme-button-corners` and `--theme-shadow`, because the owner can change them. Sections stand in a container with the name `theme`, so use `@container` and not `@media` for small screens. Write the address of a picture of the theme as `theme:assets/hills.svg`. A section may throw an error with a message for the owner when its content cannot be shown.

Colors that come from these variables have a light and a dark version, so a section that uses only them needs nothing for the dark version. Put `<theme-switch></theme-switch>` in the header where the button for visitors belongs. Without it, the button stands next to the header. `theme-light` and `theme-dark` are classes for something that only one version shows, such as a picture.

## Light and dark

A theme document with `mode`, `dark` or `buttons` is version 25. This works with both engines, with and without a theme package, for websites on the new design. Without `mode` a website is always light, as before.

- **Modes.** `dark` is always dark, `device` follows the visitor's device, and `switch` also puts a button in the header.
- **Colors.** `versions` in `look.ts` gives the light and the dark theme. Without `theme.dark`, `darkColors` makes the dark one from the light colors and keeps it readable. Every section tone is calculated for both, and a color that differs becomes one value, `light-dark(a, b)`. `color-scheme` on the page decides which one shows, so there is one set of styles and no second page.
- **Older browsers** without `light-dark()` get the light version. The button is hidden there and without scripts.
- **The visitor's choice** is kept in the browser under `contentera-look` and never sent. A small script in the head (`look.mjs`, its own file) sets it before the page shows, so the page does not flash. The device decides until somebody uses the button.
- **Code boxes** get the version by a message, because they cannot see the page.
- **What does not change:** pictures, a background or words with a color of their own, and the owner's own styles. `darkParts` in `darkcheck.ts` finds these, and the Theme tab lists them under "Check the dark version". A Logo can have a second picture for the dark version.
- **Buttons.** `buttons.style` and `buttons.shape` apply to all buttons of the website. Sections of a theme get them as `buttonStyle` and `--theme-button-corners`.

## Content pages

A page with `entries` is one design for every entry of a collection (document version 21, Astro engine only). `src/lib/website/entries.ts` holds the rules, and Studio, the checks and the build share them.

- `entries.mjs` reads the entries as a visitor, 1,000 at a time, so drafts and private entries never reach a website. A collection holds at most 2,000 entries for a website.
- `expand` turns the design into pages: `/stories/<slug>` for each entry, `/stories`, `/stories/page/2` and so on for the list, and `/stories/<field>/<category>` for the categories. Two pages with one address stop the build with the address.
- Texts from Writing Studio keep their headings, lists, links and pictures. `richtext.ts` lets only known elements through. Other texts become paragraphs.
- Pictures inside entries become files at 480 and 1280 pixels, shared by all pages that show them.
- `/stories/rss.xml` has the 50 newest entries. It needs the web address of the website.
- Studio previews and test frames read the first 24 entries. The review before publishing builds everything and returns one page per design with the totals.
- Entry pages change with a new version: the next publish or an automatic update.
- 2,000 entries with 2,340 pages took 4 seconds in the build container, with three pictures. Limits: 64 MB of pages, 96 MB of pictures and fonts, 10,000 files for a server of your own.

## Automatic updates

`updates.mjs` publishes the live version of a website again when its entries changed. Each place where a website is live has its own setting in `updates.json` in the release volume.

- Twice a minute the service asks the CMS as a visitor for the ID and `updated_at` of each entry, and compares them with the ones the live version was built from. It needs no key and no message bus, and a restart loses nothing.
- **Soon** waits for 2 minutes without a change, and 15 minutes at most. **Hour**, **day** and **week** look at their time, 06:00 in the time zone of the administrator who saved the setting, on Mondays for a week.
- An update builds the document of the live version, never the draft, so its outside code is what an administrator approved. When no page looks different, there is no new version and nothing is sent.
- It stops, and the live version stays, when more than half of the entries of a content page are gone (5 or more, or all of them), or when two pages get one address. It goes on when the entries are right again. `/update` with `gone` or `leave` is the decision of an administrator.
- Other failures are tried again after 30 seconds, then less often, up to once an hour. Studio shows the reason from the second one on. An upload that failed is sent again as the same version.
- The first publish of a website with content pages turns updates on, except for Netlify, where each one costs credits. Going back to an older version turns them off. `/updates` changes the setting. Both need an administrator.
- The 10 newest automatic versions of a website are kept, and every version that is online somewhere. Versions keep their number.
- Lists of articles or collections count too, where nothing else refreshes them. A picture that changes in the media library without a change of its entry is not noticed.
- Versions from before this feature have no list of entries. The first update after turning it on builds them once.

## App and offline

A website document with `app` (version 23) becomes a website that visitors can install and that works without a connection. Both engines use the same parts.

- `installable.mjs` makes the icons (192, 512, a maskable one and one for Apple), `/manifest.webmanifest` and `/sw.js`. Without a picture the icon is the first letter of the name, from the outlines in `letters.json` (Inter SemiBold, SIL Open Font License), because the server has no fonts.
- Pages come from the network first, so a new version replaces the old one at the next visit. Without a connection the saved page is shown, or an offline page that lists what is saved. Files with a digest in their name never change, so the saved one is used.
- The chosen pages are saved on the first visit, with their styles, scripts and pictures. Beyond those, a browser keeps the 60 pages it opened last and 400 files.
- Only `GET` requests of the website itself are saved. Form answers go straight to the network. Without a connection the form says so and keeps the text in its fields.
- When a website is not an app, `/sw.js` deletes the saved pages and removes itself. Every version has one, so going back to an older version or turning the app off also cleans the browsers of visitors.
- Closed Code boxes, outside code and videos need a connection. A font is saved when a page uses it.
- Studio previews and test pages leave the app out, so nothing is saved while somebody edits.
- Phones install a website only over HTTPS. A server of your own needs a package that accepts the manifest. For an older one, publishing stops with a message.
- `app.test.mjs` publishes with both engines and checks this in Chrome, with the server stopped.

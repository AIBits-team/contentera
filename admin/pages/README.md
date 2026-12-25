# Website pages

Turns a website of Website Studio into the HTML, CSS, fonts and scripts that visitors would get, for programs outside the admin. Contentera's agent uses it to take pictures of a design before anybody saves it.

The code is not a copy. The build takes the compiler that the website service uses.

```sh
pnpm --dir admin build:pages           # writes admin/pages/dist
pnpm --dir admin/pages pack            # a .tgz that another project can install
```

```js
import { websiteFiles } from '@contentera/website-pages';

const { files, warnings } = await websiteFiles(item.document); // from the collection studio_sites
files['index.html'];       // the home page
files['about/index.html']; // the page at /about
```

- Serve the files at the root of a host. They link to each other from there.
- The second argument has the pictures of the library, as `{ [id]: { src, alt } }`. Without one the page shows a grey area.
- Nothing is read from the CMS: lists of entries are empty, and a page for entries is there once, as it was designed.
- Sections of an installed theme are empty, because only the website service draws them.
- Fonts that the owner added are not part of it, so the browser uses a similar one.
- Code that the owner added is part of the pages. Open them where it can do no harm, without a sign-in and without a network.
- `warnings` says what a person would see differently.

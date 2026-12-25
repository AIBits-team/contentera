# Website checks

The rules that Website Studio applies to a website, as a package for programs outside the admin, such as Contentera's agent. A website that passes here can be opened and saved in Studio.

The code is not a copy. `src/lib/website/package.ts` lists what the package offers, and the build compiles Studio's own modules. It has no dependencies and runs in Node 20 or later.

```sh
pnpm --dir admin build:checks           # writes admin/checks/dist
pnpm --dir admin/checks pack            # a .tgz that another project can install
```

```js
import { editableSite, parseSite, summary, unreachable } from '@contentera/website-checks';

const before = editableSite(item.document); // from the collection studio_sites
const draft = structuredClone(before);
draft.pages[0].blocks[0].heading = 'Kyoto, slowly.';
const after = parseSite(draft);             // throws with a sentence for the person
summary(before, after);                     // ['Edit sections on Home']
unreachable(after);                         // pages that no link leads to
```

- `parseSite` checks a whole website and returns it without unknown properties. Always save its result, not the input.
- `editableSite` does the same and gives every section a lasting `nodeId`.
- `diagnose` lists what Studio advises about accessibility, search engines and small screens.
- Sections and layout belong together. Add, move and remove them with `insertSection`, `place`, `move`, `shiftRow` and `remove`.
- The checks before publishing, for example whether visitors may read a collection, need a server and stay in Studio.

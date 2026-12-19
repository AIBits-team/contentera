# @contentera/client

Typed JavaScript/TypeScript client and type generator for [Contentera](../../README.md).

- The core client has zero runtime dependencies and uses standard `fetch` (browsers, Node 20+, Deno, Bun, edge runtimes).
- ESM with type declarations (consumers need TypeScript 5.4 or newer for the typed API).
- Field names and value types of filters, sorts, selected fields and create/update bodies are checked at
  compile time, from types generated out of your schema (`contentera codegen`).

> Status: pre-alpha, `private: true`. It targets the REST contract described under
> [Server contract](#server-contract); that adapter is being built alongside this package.

## Quick start

```sh
# 1. generate types from a running server (or --from-file schema.json)
pnpm exec contentera codegen --url http://localhost:8080 --token "$CONTENTERA_TOKEN" --out src/contentera.generated.ts
```

```ts
// 2. use them
import { createClient, f } from '@contentera/client';
import type { Collections } from './contentera.generated';

const contentera = createClient<Collections>({
  url: 'http://localhost:8080',
  token: process.env.CONTENTERA_TOKEN // static API token; or use contentera.auth.login(...)
});

const articles = contentera.items('articles');

// fields narrows the result type: rows is Pick<Article, 'title' | 'created_at'>[]
const rows = await articles.list({
  fields: ['title', 'created_at'],
  filter: { title: { _contains: 'contentera' }, views: { _gte: 10 } },
  sort: ['-created_at', 'title'],
  limit: 10
});

await articles.create({ title: 'Hello', word_count: 120 }); // required fields come from the schema
const created = await articles.create({ title: 'Again', word_count: 1 });
await articles.update(created.id, { title: 'Hello again' });
```

Without a type argument (`createClient({ url })`) every collection and field is accepted and values are `unknown`.

## Framework bindings

Use the subpath for your framework. The peers are optional and the main client never imports them.
The TypeScript examples use the CLI-generated [collection types](examples/contentera.generated.ts).
Only the codegen process needs schema access. The browser examples read publicly visible items
through a same-origin `/api` proxy. Keep administrative tokens out of client code.

| Framework | Export | Example |
| --- | --- | --- |
| React | `useContentera` from `@contentera/client/react` | [Hook and refresh button](examples/react/Articles.tsx) |
| Vue | `useContentera` from `@contentera/client/vue` | [Reactive query](examples/vue/main.ts) |
| Svelte | `contenteraStore` from `@contentera/client/svelte` | [Readable store](examples/svelte/Articles.svelte) |
| Astro | `contenteraLoader` from `@contentera/client/astro` | [Content collection](examples/astro/src/content.config.ts) and [static page](examples/astro/src/pages/index.astro) |
| Angular 21 | `injectContentera` from `@contentera/client/angular` | [Signals](examples/angular/main.ts) |
| AngularJS 1.8 (legacy) | `bindContentera` from `@contentera/client/angularjs` | [Scope binding](examples/angularjs/main.js) |
| Preact | `useContentera` from `@contentera/client/preact` | [Hook](examples/preact/main.ts) |
| Solid | `createContentera` from `@contentera/client/solid` | [Signals](examples/solid/main.ts) |
| Lit | `defineContenteraElements` from `@contentera/client/browser` | [Web Component](examples/lit/main.ts) |
| HTML | `Contentera.defineContenteraElements` | [Script tag](examples/html/index.html) |
| Alpine.js | `Contentera.watchQuery` | [Component lifecycle](examples/alpine/index.html) |
| jQuery | Browser bundle | [Refresh button](examples/jquery/index.html) |
| Offline PWA | Browser bundle | [Page](examples/pwa/index.html) and [service worker](examples/pwa/sw.js) |

Pass an SDK request function to the browser bindings. Forward the options argument to let the binding
cancel a request on refresh or unmount. The result type follows the selected fields.

```ts
import { createClient, type RequestOptions } from '@contentera/client';
import type { Collections } from './contentera.generated';

const client = createClient<Collections>({ url: '/api' });
export const load = (options?: RequestOptions) =>
  client.items('web_posts').list({ fields: ['id', 'title'], limit: 20 }, options);
```

- React and Preact return `{ data, loading, error, refresh }`. Keep the function identity stable across renders.
  Use `useCallback` for queries that depend on props.
- Vue returns `{ state, refresh }`. Read `state.value` in script. Dependencies read in the function
  before its first await trigger a reload.
- Svelte exposes `loading`, `data` and `error` through the store value. Subscribers share one request.
  Call `store.refresh()` to retry.
- Astro calls the supplied function at build time. Return all rows you want published with unique
  string IDs. Fetch additional pages in the callback for a collection larger than a single page.
  The loader validates the batch against your collection schema before replacing cached entries.
- Angular and Solid expose `state()` and `refresh()`. Call the Angular helper in an injection
  context and the Solid helper inside a component. Both clean up pending requests on disposal.
- For existing AngularJS pages, call `bindContentera($scope, load)` and read `view.state` on the
  returned view. The binding uses the digest cycle and stops on `$destroy`.

### Add Contentera to an existing page

Copy `dist/contentera.global.js` from the built package to your site's assets directory.
This example needs anonymous read access to the title and a same-origin API at `/api`.

```html
<contentera-list api="/api" collection="web_posts" field="title"></contentera-list>
<script src="/assets/contentera.global.js"></script>
<script>Contentera.defineContenteraElements()</script>
```

The element renders up to 20 values as text, omits credentials and supports `.refresh()`.
Listen for `contentera-load` and `contentera-error` on the element. For custom rendering,
use `Contentera.createClient` and `Contentera.watchQuery(load, render)`. Call the returned
handle's `stop()` when removing the view. Module consumers can import the same functions
from `@contentera/client/browser` and register elements after the browser mounts.

### Offline reads

The PWA example owns its service worker. The SDK never registers one automatically.
Serve the demo on a dedicated origin over HTTPS or localhost. After a successful online
refresh under worker control, the shell and the public title list can reload offline.
The worker only caches the specific anonymous title query and skips private or no-store
responses. Keep personal data out of this cache. Refresh after reconnecting to see edits.
Offline writes are outside this example.

### Framework applications

All four production builds read articles in the browser through the same-origin `/api`
proxy. Serve the listed output directory at the site root with that proxy configured.

| Application | Integration | Output under the example directory |
| --- | --- | --- |
| [Next.js App Router](examples/next/app/page.jsx) | A client page reuses the React hook in a static export. | `out` |
| [Nuxt](examples/nuxt/app/app.vue) | A prerendered page wraps the [Vue query](examples/nuxt/app/components/ArticleList.vue) in `ClientOnly`. | `.output/public` |
| [SvelteKit](examples/sveltekit/src/routes/+page.svelte) | A browser-only route uses the shared Svelte store with the static adapter. | `dist` |
| [Ionic React](examples/ionic/main.tsx) | An Ionic page hosts the React query inside `IonContent`. | `dist` |

The checks cover web rendering and refresh. Offline caching is exercised separately in
the PWA example. The Ionic example targets browsers and does not require a native build.

### Run the 17 examples

From `sdks/js`, use Node 22.12+, pnpm 10, Rust, PostgreSQL 16 and Chrome.
Set `PGBIN` and `CHROME_PATH` if PostgreSQL and Chrome are outside the standard Linux paths.

```sh
pnpm install --frozen-lockfile
pnpm test:e2e
pnpm test:examples
```

The example suite starts a disposable database and server, seeds `web_posts`, grants anonymous
read access to the title, regenerates the types and checks each production build in headless Chrome.
It checks refresh after a server edit in each interactive example and tests offline reload and
reconnection in the PWA. Astro renders its snapshot at build time.

## Client

```ts
createClient<Collections>({
  url: 'http://localhost:8080', // required; a relative '/api' works in browsers
  token: 'api-token',           // static API token, sent as `Authorization: Bearer <token>`
  fetch: customFetch,           // default: global fetch
  storage: myTokenStorage,      // default: in memory
  onTokenRefresh: (tokens) => {},
  timeout: 30_000,              // ms; 0 disables
  headers: { 'x-request-source': 'web' },
  autoRefresh: true
});
```

| Member | |
| --- | --- |
| `client.items(name)` | typed handle for one collection, see below |
| `client.auth` | `login({email, password})`, `logout()`, `refresh()`, `me()`, `getTokens()`, `setTokens(tokens \| null)` |
| `client.schema.get()` | `GET /schema` (version, node id, collections) |
| `client.request(method, path, {query, body, signal, ...})` | authenticated escape hatch for any other endpoint |

### Items

| Method | Request | Returns |
| --- | --- | --- |
| `list(query?, opts?)` | `GET /items/{c}` | `Item[]` |
| `page(query?, opts?)` | same, with `meta=total_count` | `{data, meta: {total_count}}` |
| `get(id, {fields}?, opts?)` | `GET /items/{c}/{id}` | `Item` |
| `create(data, opts?)` | `POST /items/{c}` | `Item` |
| `createMany(data[], opts?)` | `POST /items/{c}` (array body) | `Item[]` |
| `update(id, data, opts?)` | `PATCH /items/{c}/{id}` | `Item` |
| `updateMany({keys} \| {filter}, data, opts?)` | `PATCH /items/{c}` `{keys\|filter, data}` | `Item[]` |
| `delete(id, opts?)` | `DELETE /items/{c}/{id}` | `void` |
| `deleteMany({keys} \| {filter}, opts?)` | `DELETE /items/{c}` `{keys\|filter}` | `void` |
| `count(filter?, opts?)` | `GET /items/{c}?fields=id&limit=1&meta=total_count` | `number` |

`list` query: `fields`, `filter`, `sort` (`'-created_at'` is descending), `limit` (0 to 1000, server default 100),
`offset`. Every method takes per-request options `{signal, timeout, headers}`.

Bulk operations need exactly one of `keys` or `filter`; anything else throws before a request is made, and an
empty `keys` list is a no-op, so a bug cannot widen a delete to everything.

### Filters

The filter language is plain JSON, typed per collection:

```ts
articles.list({
  filter: {
    _or: [
      { title: { _icontains: 'rust' } },
      { _and: [{ published: true }, { views: { _between: [100, 1000] } }] }
    ],
    slug: { _nnull: true },
    author_id: '$CURRENT_USER' // dynamic variables: $CURRENT_USER, $CURRENT_ROLE, $NOW
  }
});
```

Operators: `_eq _neq _lt _lte _gt _gte _in _nin _null _nnull _contains _icontains _starts_with
_istarts_with _ends_with _between _empty`. Which ones a field accepts depends on its type (ordering operators on
strings and numbers, string operators on strings); the shorthand `{title: 'x'}` means `_eq`.

The compile-time check cannot tell the string-like field types apart (`string`, `text`, `uuid`, `timestamp`
and `decimal` are all `string` in TypeScript), but the server can: the substring operators (`_contains
_icontains _starts_with _istarts_with _ends_with`) and `_empty` are only valid on `string` and `text` fields, and
ordering operators (`_lt _lte _gt _gte _between`) are not valid on `uuid`, `boolean` or `json`. Anything else is
`400 invalid_operator`. An empty `_in` list matches nothing, an empty `_nin` list everything, `_and: []` everything
and `_or: []` nothing. In `updateMany`/`deleteMany`, a `filter` that matches every row by construction (`{}`,
`{_and: []}`, `{_or: [{}]}`, which is also what `{title: undefined}` becomes) is rejected by the server with
`400 invalid_operation`.

The `f` helper builds the same objects, and checks them against the type expected where they are used:

```ts
import { f, variables } from '@contentera/client';

articles.list({
  filter: f.and(
    f.contains('title', 'rust'),
    f.or(f.in('status', ['draft', 'review']), f.gt('views', 100)),
    f.not(f.isNull('published_at')),
    f.eq('author_id', variables.currentUser)
  )
});

articles.list({ filter: f.eq('titel', 'x') });  // compile error: unknown field
articles.list({ filter: f.eq('title', 3) });    // compile error: number is not a string
```

`f.eq neq lt lte gt gte in nin isNull notNull contains icontains startsWith istartsWith endsWith between empty
and or not`. `and` / `or` skip `undefined` arguments, so `f.and(a, onlyMine ? f.eq(...) : undefined)` works. A filter
built outside a typed position (for example `const x = f.eq('title', 'a')`) is not checked; annotate it
(`const x: Filter<Article> = ...`) or pass the type: `f.eq<Article, 'title'>('title', 'a')`.

### Authentication

```ts
await contentera.auth.login({ email: 'a@example.com', password: '...' }); // POST /auth/login, tokens are stored
const me = await contentera.auth.me();                                    // GET /users/me
await contentera.auth.logout();                                           // POST /auth/logout, tokens cleared
```

When a request fails with 401 `token_expired`, the client refreshes the access token (`POST /auth/refresh`) and
retries that request once. Concurrent requests that expire together share one refresh (single-flight), and a
request that expired with a token that has since been replaced is retried without refreshing again, so a rotating
refresh token is never spent twice. If the refresh token is rejected, the session is cleared and the original 401
is thrown (the refresh error is its `cause`); a network failure during refresh keeps the session. Static API
tokens (`token` option) are never refreshed.

Tokens live in memory by default. To keep them across reloads implement `TokenStorage` (`get()` and `set()`,
sync or async) or use `webTokenStorage(localStorage)`; `onTokenRefresh` is called after each refresh:

```ts
import { createClient, webTokenStorage } from '@contentera/client';
createClient({ url, storage: webTokenStorage(localStorage, 'my-app.contentera') });
```

### Errors, aborting, timeouts

```ts
import { ContenteraError, NetworkError, TimeoutError } from '@contentera/client';

try {
  await articles.get('missing');
} catch (e) {
  if (e instanceof ContenteraError) console.log(e.status, e.code, e.message, e.details); // 404 'not_found' ...
  else if (e instanceof TimeoutError) { /* request exceeded `timeout` (a NetworkError) */ }
  else if (e instanceof NetworkError) { /* no HTTP response: offline, DNS, CORS, ... */ }
}

const ac = new AbortController();
const p = articles.list({}, { signal: ac.signal, timeout: 5_000 });
ac.abort(); // p rejects with ac.signal.reason, unchanged (AbortError by default)
```

`ContenteraError` has `status`, `code` (`error.code` from the body, or `http_error` for non-Contentera responses such as
proxy pages) and `details`. `status` is `0` for errors raised by the client itself (`invalid_response`,
`no_refresh_token`).

## `contentera codegen`

Typed, flex and hybrid collections share the same generated interface. For hybrid collections,
generated field comments identify typed and flex storage when the schema provides it.

```sh
contentera codegen --url http://localhost:8080 [--token T] [--out contentera.generated.ts] [--watch] [--interval 2]
contentera codegen --from-file schema.json [--out src/contentera.d.ts]
```

| Option | |
| --- | --- |
| `--url` | server URL (env `CONTENTERA_URL`) |
| `--token` | API token (env `CONTENTERA_TOKEN`; prefer the variable, command lines are visible to other users) |
| `--from-file` | read a `GET /schema` JSON document instead of calling a server |
| `--out` | output file, default `contentera.generated.ts`; a name ending in `.d.ts` emits declarations only |
| `--watch` | poll `GET /schema` and rewrite the file when `version` changes (also when it goes backwards) |
| `--interval` | polling interval in seconds, default 2 |

Exit codes: 0 success, 1 failure (server, network, bad file), 2 usage error. In watch mode the first fetch must
succeed; later failures are reported once and polling continues.

For a schema with an `articles` collection it writes (abridged):

```ts
export interface Article { id: string; created_at: string; updated_at: string; title: string; slug: string | null; views: number; /* ... */ }
export interface ArticleCreate { title: string; slug?: string | null; views?: number; /* ... */ }
export interface ArticleUpdate { title?: string; slug?: string | null; views?: number; /* ... */ }
export type Collections = { articles: { item: Article; create: ArticleCreate; update: ArticleUpdate } };
export const ContenteraSchemaVersion = 7;
```

- Type mapping: `string text uuid timestamp decimal` -> `string` (decimals travel as strings), `integer` -> `number`,
  `bigint` -> `number | string`, `boolean`, `json` -> `unknown`; nullable adds `| null`.
- On create, a field is required only if it is not nullable and has no default.
- Output is deterministic (collections and fields sorted by code point; no timestamps or node ids), so diffs only
  show real schema changes. The file is only rewritten when its content changes.
- Type names are PascalCase and singular-ish (`blog_posts` -> `BlogPost`). Collisions (`article` and `articles`,
  or a collection called `article_create`), names starting with a digit, builtin type names (`Record`,
  `String`, ...) and very long names are resolved deterministically; see the snapshot tests for examples.
  The `Collections` map keys are always the real collection names.

Programmatically: `import { generateTypes } from '@contentera/client'` (or `@contentera/client/codegen`):
`generateTypes(schema, { declaration?: boolean }): string`.

To type a client without codegen, describe the collections yourself:

```ts
import type { Collection, SystemFields } from '@contentera/client';
interface Post extends SystemFields { title: string; stars: number | null }
type Mine = { posts: Collection<Post> }; // create/update derived: every non-system field optional
createClient<Mine>({ url });
```

## Server contract

The client expects:

- `POST /auth/login {email, password}`, `POST /auth/refresh {refresh_token}` -> `{data: {access_token, refresh_token, expires_in}}`;
  `POST /auth/logout {refresh_token}`; `GET /users/me` -> `{data: {id, email, first_name, last_name, role: {id, name} | null, admin, app_access}}`.
- `GET|POST /items/{collection}`, `GET|PATCH|DELETE /items/{collection}/{id}`, bulk `PATCH`/`DELETE /items/{collection}`
  with `{keys|filter, data?}`; responses `{data, meta?: {total_count}}`.
- List query parameters `fields` (comma separated), `filter` (JSON), `sort` (comma separated, leading `-` descending),
  `limit`, `offset`, `meta=total_count`.
- Errors: HTTP status and `{error: {code, message, details?}}`; an expired access token is `401` with
  `error.code = "token_expired"`.
- `GET /schema` -> `{version, node_id, collections: [{name, fields: [{name, type, nullable, unique, default}]}]}`.

## Development

```sh
pnpm install
pnpm typecheck && pnpm lint && pnpm test && pnpm build
node dist/cli.js codegen --from-file test/fixtures/schema.json --out /tmp/out.ts
```

`pnpm test:e2e` runs the integration suite (`test/integration`) against a real `contentera-server`: it starts PostgreSQL
(`crates/scripts/test-pg.sh`, port `PGPORT`, default 5433), builds and starts two server nodes on a fresh database
(one with 1 s access tokens to exercise `token_expired`), and runs every SDK method, filter operator, error code,
`contentera codegen` (compiled with `tsc`) and `/openapi.json` against them. Point `pnpm test:integration` at a server you
started yourself with `CONTENTERA_E2E_URL` (plus `CONTENTERA_E2E_SHORT_URL`, `CONTENTERA_E2E_ADMIN_EMAIL`, `CONTENTERA_E2E_ADMIN_PASSWORD`,
see `test/integration/env.ts`); without `CONTENTERA_E2E_URL` the suite is skipped. After a schema or generator change refresh
`test/integration/e2e.generated.ts` with `CONTENTERA_E2E_UPDATE_GENERATED=1`.

`pnpm test` also type-checks `test/*.test-d.ts`, which prove with `@ts-expect-error` that wrong field names and
value types do not compile. After changing the generator, regenerate the committed fixture used by those tests:
`node dist/cli.js codegen --from-file test/fixtures/schema.json --out test/fixtures/contentera.generated.ts`.

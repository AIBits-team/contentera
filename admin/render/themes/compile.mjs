/**
 * Compiles a theme, once, when it is installed. Runs as a process of its own (apart.mjs), in an empty
 * directory. It reads the theme's code but never runs it.
 */
import { mkdir, readdir, readFile, symlink, writeFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { createRequire } from 'node:module';
import { dirname, join, resolve, sep } from 'node:path';
import { build } from 'astro';
import { passthroughImageService } from 'astro/config';
import svelte from '@astrojs/svelte';
import { answer } from './apart.mjs';
import { checkStyles, sectionsOf, ThemeError } from './package.mjs';

/** Where Node finds Astro and Svelte. */
const packages = createRequire(import.meta.url)
  .resolve.paths('astro')
  .find((dir) => existsSync(join(dir, 'astro')));
const page = (names, styles) => `---
${styles ? "import '../theme/styles.css';\n" : ''}${names.map((n) => `import ${n} from '../theme/sections/${n}.astro';`).join('\n')}
export const partial = true;
const known = { ${names.join(', ')} };
const { sections, mark } = Astro.locals;
---
{sections.map(({ name, props }, i) => {
  if (!Object.hasOwn(known, name)) throw Error('The theme has no section "' + name + '".');
  const Section = known[name];
  return <Fragment><Fragment set:html={i ? mark : ''} /><Section {...props} /></Fragment>;
})}`;
/** What the compilers of Astro and Svelte add to a file, and what an author may import by name. */
const added = /^(astro\/compiler-runtime|astro\/runtime\/server\/.*|svelte|svelte\/(animate|attachments|easing|events|motion|reactivity|store|transition|internal\/.*))$/;
/** Files of the theme import only files of the theme. */
function wall(site, home) {
  const refuse = (id) => {
    throw new ThemeError('A theme cannot import "' + id.slice(0, 200) + '". It can only import its own files.');
  };
  return {
    name: 'contentera-theme-wall',
    enforce: 'pre',
    resolveId: {
      order: 'pre',
      handler(id, importer) {
        const from = importer?.split('?')[0];
        // Styles and scripts inside a component are parts of the same file.
        const file = id.split('?')[0];
        if (!from?.startsWith(home) || file === from || site + file === from || id.startsWith('\0') || added.test(id)) return;
        if (!/^\.\.?\//.test(id) || /[?#\\]/.test(id)) refuse(id);
        if (!resolve(dirname(from), id).startsWith(home)) refuse(id);
      }
    },
    // The closed engine leaves the message out of `stack`, and the author needs it.
    transform(code, id) {
      if (/\/astro\/dist\/core\/routing\/handler\.js$/.test(id)) return code.replaceAll('err.stack || err.message', 'err.message');
    }
  };
}
async function compile({ files, dir }) {
  const names = sectionsOf(files);
  const site = join(dir, 'site');
  // Inside the site, because Astro names the styles of a component after its place there.
  const home = join(site, 'src/theme');
  for (const [path, text] of Object.entries(files)) {
    await mkdir(dirname(join(home, path)), { recursive: true });
    await writeFile(join(home, path), text);
  }
  await mkdir(join(site, 'src/pages'), { recursive: true });
  await writeFile(join(site, 'src/pages/index.astro'), page(names, 'styles.css' in files));
  await writeFile(join(site, 'entry.mjs'), await readFile(new URL('entry.mjs', import.meta.url)));
  await symlink(packages, join(dir, 'node_modules'));
  const named = { entryFileNames: 'site-[hash:16].js', chunkFileNames: 'site-[hash:16].js', hashCharacters: 'hex' };
  try {
    await build({
      root: site,
      configFile: false,
      outDir: join(dir, 'out'),
      cacheDir: join(dir, 'cache'),
      output: 'server',
      // Also what the theme says later, while a page is made.
      logLevel: 'error',
      compressHTML: false,
      session: false,
      devToolbar: { enabled: false },
      image: { service: passthroughImageService() },
      build: { inlineStylesheets: 'never' },
      integrations: [svelte({ configFile: false, compilerOptions: { css: 'external' } })],
      adapter: {
        name: 'contentera-theme',
        hooks: {
          'astro:config:done': ({ setAdapter }) =>
            setAdapter({
              name: 'contentera-theme',
              entrypointResolution: 'auto',
              serverEntrypoint: join(site, 'entry.mjs'),
              adapterFeatures: { buildOutput: 'server' },
              supportedAstroFeatures: { serverOutput: 'stable' }
            })
        }
      },
      vite: {
        plugins: [wall(site, home + sep)],
        css: { postcss: { plugins: [] }, modules: false },
        ssr: { noExternal: true },
        build: { minify: true, sourcemap: false, assetsInlineLimit: 0 },
        environments: { client: { build: { rolldownOptions: { output: named } } } }
      }
    });
  } catch (e) {
    throw reason(e, dir);
  }
  const server = await texts(join(dir, 'out/server'));
  const client = await texts(join(dir, 'out/client'));
  const css = Object.keys(client).filter((n) => n.endsWith('.css')).sort().map((n) => client[n]).join('\n');
  checkStyles(css);
  const scripts = Object.fromEntries(Object.entries(client).filter(([n]) => /^site-[a-f0-9]{16}\.js$/.test(n)));
  return { sections: names, server, css, scripts };
}
/** The first line of a build error, without places on this computer. */
function reason(e, dir) {
  for (let cause = e; cause; cause = cause.cause) {
    if (cause instanceof ThemeError) return cause;
    const own = cause.errors?.find((x) => x instanceof ThemeError || x.cause instanceof ThemeError);
    if (own) return own instanceof ThemeError ? own : own.cause;
  }
  const text = String(e?.message ?? e);
  const said = /A theme cannot import "[^"]*"\. It can only import its own files\./.exec(text);
  const lines = text.replaceAll(join(dir, 'site/src/theme') + sep, '').replaceAll(dir, '').split('\n').map((l) => l.trim());
  const useful = lines.filter((l) => l && !l.startsWith('at ') && !l.startsWith('Build failed with'));
  const short = useful.slice(0, 2).join(' ').replace('[plugin astro:build] ', '');
  return new ThemeError(said?.[0] ?? 'The theme could not be compiled: ' + short.slice(0, 300));
}
async function texts(dir) {
  if (!existsSync(dir)) return {};
  const entries = await readdir(dir, { recursive: true, withFileTypes: true });
  const files = entries.filter((e) => e.isFile()).map((e) => join(e.parentPath, e.name));
  return Object.fromEntries(
    await Promise.all(files.sort().map(async (f) => [f.slice(dir.length + 1).replaceAll(sep, '/'), await readFile(f, 'utf8')]))
  );
}
answer(compile, ThemeError);

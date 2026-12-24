/**
 * Runs a compiled theme. Its code gets a JavaScript engine of its own inside WebAssembly, which has no files,
 * no network, no clock to wait on and no way to reach this process. Text goes in, HTML comes out. The engine is
 * new for every job and this process ends after it (apart.mjs).
 */
import { readFileSync } from 'node:fs';
import { posix } from 'node:path';
import variant from '@jitl/quickjs-wasmfile-release-sync';
import { newQuickJSWASMModuleFromVariant, newVariant } from 'quickjs-emscripten-core';
import { answer } from './apart.mjs';
import { ThemeError } from './package.mjs';

/** 64 KB each, so 128 MB. The engine's own limit does not hold, but it cannot get past this one. */
const memoryPages = 2048;
/** The most characters that one job may give back. */
const longest = 32000000;
const world = readFileSync(new URL('world.js', import.meta.url), 'utf8');
const start = `import { render } from 'entry.mjs';
globalThis.go = async (job) => {
  const { pages, mark } = JSON.parse(job);
  const made = [];
  for (const page of pages) made.push(await render(page, mark));
  return JSON.stringify(made);
};`;
/** The HTML of each page. `server` is what compile.mjs made. `ms` is the time for the whole job. */
export async function run({ server, pages, mark, ms }) {
  const wasmMemory = new WebAssembly.Memory({ initial: 256, maximum: memoryPages });
  const engine = (await newQuickJSWASMModuleFromVariant(newVariant(variant, { wasmMemory }))).newRuntime();
  const until = Date.now() + ms;
  engine.setMaxStackSize(256 * 1024);
  engine.setInterruptHandler(() => Date.now() > until);
  engine.setModuleLoader(
    (name) => (Object.hasOwn(server, name) ? server[name] : { error: Error('A theme has no module "' + name + '".') }),
    (from, name) => (name.startsWith('.') ? posix.join(posix.dirname(from), name) : name)
  );
  const context = engine.newContext();
  const fail = (handle) => {
    const e = context.dump(handle);
    const text = String(e?.message ?? e);
    if (Date.now() > until) throw new ThemeError('The theme took too long.');
    // Without memory an error often has no words of its own.
    if (/out of memory/.test(text) || wasmMemory.buffer.byteLength > memoryPages * 65536 * 0.75) throw new ThemeError('The theme needs too much memory.');
    const said = context.dump(context.getProp(context.global, 'said'));
    throw new ThemeError('The theme failed: ' + (typeof said === 'string' ? said.replace('[ERROR]', '').trim() : text).split('\n')[0].slice(0, 300));
  };
  const got = (result) => (result.error ? fail(result.error) : result.value);
  const settle = () => {
    const { error } = engine.executePendingJobs();
    if (error) fail(error);
  };
  /** The value of a promise, once nothing is left to do. */
  const done = (promise) => {
    settle();
    const state = context.getPromiseState(promise);
    if (state.type === 'rejected') fail(state.error);
    if (Date.now() > until) throw new ThemeError('The theme took too long.');
    if (state.type === 'pending') throw new ThemeError('The theme waits for something that never happens.');
    return state.value;
  };
  got(context.evalCode(world, 'world.js'));
  const loaded = got(context.evalCode(start, 'start.mjs', { type: 'module' }));
  if (context.typeof(loaded) === 'object' && context.getPromiseState(loaded).type !== 'fulfilled') done(loaded);
  const job = context.newString(JSON.stringify({ pages, mark }));
  const text = context.getString(done(got(context.callFunction(context.getProp(context.global, 'go'), context.undefined, job))));
  if (text.length > longest) throw new ThemeError('The pages of the theme are too large.');
  let made;
  try {
    made = JSON.parse(text);
  } catch {
    made = undefined;
  }
  if (!Array.isArray(made) || made.length !== pages.length || made.some((h) => typeof h !== 'string'))
    throw new ThemeError('The theme gave back something that is not a page.');
  return made;
}
if (process.send) answer(run, ThemeError);

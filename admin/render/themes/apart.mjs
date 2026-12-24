/** Runs a job in a process of its own, which has no settings of ours and is always ended afterwards. */
import { fork } from 'node:child_process';
import { fileURLToPath } from 'node:url';
import { ThemeError } from './package.mjs';
/** Sends `job` to the script `name` and returns its answer. After `ms` the process is killed. */
export function apart(name, job, { ms, flags = [] }) {
  return new Promise((resolve, reject) => {
    const child = fork(fileURLToPath(new URL(name, import.meta.url)), {
      // Astro would write a settings file of its own, and this disk is read-only.
      env: { NODE_ENV: 'production', ASTRO_TELEMETRY_DISABLED: '1' },
      execArgv: flags,
      stdio: ['ignore', 'ignore', 'inherit', 'ipc']
    });
    const end = (settle, value) => {
      clearTimeout(timer);
      child.kill('SIGKILL');
      settle(value);
    };
    const timer = setTimeout(end, ms, reject, new ThemeError('The theme took too long.'));
    child.once('message', (m) =>
      m?.error !== undefined
        ? end(reject, m.own ? new ThemeError(String(m.error).slice(0, 400)) : Error(String(m.error).slice(0, 2000)))
        : end(resolve, m?.value)
    );
    // A process that ends early can report this more than once.
    child.on('error', (e) => end(reject, e));
    child.once('exit', () => end(reject, new ThemeError('The theme stopped the builder. It may need too much memory.')));
    child.send(job, (e) => e && end(reject, e));
  });
}
/** The other side: answers one job. Errors of the class `Own` are for the author of the theme. */
export function answer(work, Own) {
  process.once('message', async (job) => {
    try {
      process.send({ value: await work(job) });
    } catch (e) {
      process.send({ error: e instanceof Own ? e.message : String(e?.stack ?? e), own: e instanceof Own });
    }
  });
}

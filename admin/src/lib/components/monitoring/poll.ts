/**
 * Call `load` now and then every `every` ms while the page is visible, one call at a time. Returns
 * the function that ends it. `load` gets a signal that is aborted at the end, so a late answer can
 * be dropped.
 */
export function poll(load: (signal: AbortSignal) => Promise<unknown>, every: number): () => void {
  const controller = new AbortController();
  const { signal } = controller;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let busy = false;
  async function run() {
    clearTimeout(timer);
    if (busy || signal.aborted || document.hidden) return;
    busy = true;
    try {
      await load(signal);
    } finally {
      busy = false;
      if (!signal.aborted) timer = setTimeout(run, every);
    }
  }
  document.addEventListener('visibilitychange', run);
  void run();
  return () => {
    controller.abort();
    clearTimeout(timer);
    document.removeEventListener('visibilitychange', run);
  };
}

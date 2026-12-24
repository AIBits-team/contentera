/** Asks the Astro engine for pages. See astro/server.mjs. */
/** The address of the Astro engine, such as http://astro:8084. */
const address = () => process.env.ASTRO_URL || '';
export async function astroPages(job) {
  const fail = (message) => {
    throw Object.assign(Error(message), { status: 503 });
  };
  const engine = address();
  if (!engine) fail('The Astro engine is not set up. Start it, or choose the Svelte engine for this website.');
  let response;
  try {
    response = await fetch(engine + '/pages', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(job),
      redirect: 'error',
      signal: AbortSignal.timeout(60000)
    });
  } catch {
    fail('The Astro engine does not answer. Check that it is running.');
  }
  if (!response.ok) throw Error('Astro build failed (' + response.status + ').');
  return response.json();
}

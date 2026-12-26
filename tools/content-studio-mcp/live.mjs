// Only the fixed local API receives test credentials. No URL, markup or save operation from a client.
import { origin, DriverError } from './browser.mjs';
export async function live(action, { room, ...payload }) {
  const send = async (path, data, access) => {
    const response = await fetch(origin + '/api/' + path, {
      method: 'POST', redirect: 'error', signal: AbortSignal.timeout(10000),
      headers: { 'Content-Type': 'application/json', ...(access ? { Authorization: 'Bearer ' + access } : {}) },
      body: JSON.stringify(data)
    });
    if (!response.ok) throw new DriverError('Check the pairing, account and revision. Inspect again before retrying.');
    return response.json();
  };
  const { STUDIO_EMAIL: email, STUDIO_PASSWORD: password } = process.env;
  if (!email || !password) throw new DriverError('Configure the local Studio account first.');
  const { data } = await send('auth/login', { email, password });
  try {
    return await send('agent/studio/live', { action, room, payload }, data.access_token);
  } finally {
    if (data.refresh_token) await send('auth/logout', { refresh_token: data.refresh_token }, data.access_token).catch(()=>{});
  }
}

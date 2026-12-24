import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

const request = vi.hoisted(() => vi.fn());
vi.mock('./api/index.ts', () => ({ api: { request } }));
const { cameBack, noSignIn, returned, signIn, startedAt, wayBack } = await import('./ai-sign-in.ts');

const at = (url: string) => new URL(url) as unknown as Location;
const page = 'http://127.0.0.1:8081/developer/ai-models';

describe('signing in at a provider', () => {
  const assign = vi.fn();
  const kept = new Map<string, string>();
  beforeEach(() => {
    kept.clear();
    vi.stubGlobal('localStorage', {
      getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => kept.set(k, v), removeItem: (k: string) => kept.delete(k)
    });
    vi.stubGlobal('location', { hostname: '127.0.0.1', port: '8081', origin: 'http://127.0.0.1:8081', protocol: 'http:', assign });
    request.mockReset().mockResolvedValue({ body: { data: { url: 'https://provider.example/', state: 's', verifier: 'v', nonce: 'n' } } });
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it('is offered only where the provider can send people back', () => {
    expect(noSignIn('chatgpt', at('http://localhost:8081/'))).toBeNull();
    expect(noSignIn('chatgpt', at('https://cms.example.com/'))).toContain('your own computer');
    expect(noSignIn('openrouter', at('https://cms.example.com/'))).toBeNull();
    expect(noSignIn('openrouter', at('http://192.168.1.4/'))).toContain('https');
    expect(wayBack('chatgpt', at('http://localhost:8081/'))).toBe(page);
    expect(wayBack('openrouter', at('https://cms.example.com/'))).toBe('https://cms.example.com/developer/ai-models');
  });

  it('hands in the code once, with what was kept', async () => {
    await signIn('chatgpt');
    expect(assign).toHaveBeenCalledWith('https://provider.example/');
    const back = returned(new URL(`${page}?code=c&state=s&client_id=x`));
    if (typeof back === 'string') throw new Error(back);
    request.mockResolvedValue({ body: { data: { id: '1' } } });
    expect(await back.finish()).toEqual({ id: '1' });
    expect(request.mock.lastCall?.[2].body).toMatchObject({ provider: 'chatgpt', redirect: page, code: 'c', client_id: 'x', verifier: 'v', nonce: 'n' });
    expect(returned(new URL(`${page}?code=c&state=s`))).toContain('Start again');
  });

  it('takes no answer from another sign-in, a refusal or an old one', async () => {
    await signIn('openrouter');
    expect(returned(new URL(`${page}?code=c&state=other`))).toContain('another sign-in');
    await signIn('openrouter');
    expect(returned(new URL(`${page}?error=access_denied`))).toContain('did not finish');
    vi.useFakeTimers({ now: Date.now() });
    await signIn('openrouter');
    vi.advanceTimersByTime(11 * 60_000);
    expect(returned(new URL(`${page}?code=c&state=s`))).toContain('too old');
  });

  it('goes back to localhost when it started there', async () => {
    const url = new URL(`${page}?code=c&state=s`);
    expect(startedAt(url)).toBe('http://localhost:8081/developer/ai-models?code=c&state=s');
    expect(startedAt(new URL(page))).toBeNull();
    expect(startedAt(new URL('https://cms.example.com/developer/ai-models?code=c'))).toBeNull();
    await signIn('chatgpt');
    expect(startedAt(url)).toBeNull();
    expect(cameBack(new URL('http://127.0.0.1:8081/home?code=c'))).toBe(false);
  });
});

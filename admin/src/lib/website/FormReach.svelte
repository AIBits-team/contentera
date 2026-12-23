<!-- A website on another server needs a way to send answers to Contentera. -->
<script lang="ts">
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Field from '../components/kit/Field.svelte';
  import { parseReach, type FormReach } from './form';
  import { message } from './publishing';
  let {
    where,
    check,
    save
  }: { where: string; check: (address: string) => Promise<unknown>; save: (reach: FormReach) => void } = $props();
  let way = $state<'address' | 'email'>('address'),
    address = $state(''),
    email = $state(''),
    busy = $state(false),
    error = $state('');
  const radio = 'flex cursor-pointer items-start gap-3 rounded-lg border border-line-soft p-3.5 has-checked:border-accent has-checked:bg-selected';
  async function submit(e: SubmitEvent) {
    e.preventDefault();
    busy = true;
    error = '';
    try {
      const text = address.trim().replace(/\/+$/, '');
      const reach = parseReach(way === 'email' ? { email: email.trim() } : { address: /^https?:/i.test(text) ? text : text && 'https://' + text });
      if (!reach) throw Error(way === 'email' ? 'Enter an email address, such as name@example.com.' : 'Enter the address.');
      if (reach.address) await check(reach.address);
      save(reach);
    } catch (e) {
      error = message(e);
    } finally {
      busy = false;
    }
  }
</script>

<p class="m-0 text-sm text-muted">
  The website is on {where}, but Contentera only runs on this computer. Visitors’ answers need an address on the internet.
</p>
<form class="mt-3 grid gap-3" onsubmit={submit} novalidate>
  <fieldset class="m-0 grid min-w-0 gap-2.5 border-0 p-0">
    <legend class="sr-only">How forms work on the live website</legend>
    <label class={radio}>
      <input class="mt-1" type="radio" name="reach" value="address" bind:group={way} />
      <span><b class="font-label">I have an address for Contentera</b><br />
        <span class="text-sm text-fg-2">Contentera checks that forms can reach it. Lead it to port 8082 on this computer. The website published on this computer can be seen there too.</span></span>
    </label>
    {#if way === 'address'}<Field label="Address" {error}>
        {#snippet control(a)}<input {...a} class="w-full" type="url" placeholder="https://forms.example.com" bind:value={address} />{/snippet}
      </Field>{/if}
    <label class={radio}>
      <input class="mt-1" type="radio" name="reach" value="email" bind:group={way} />
      <span><b class="font-label">Use an email button for now</b><br />
        <span class="text-sm text-fg-2">Replaces the form on the live website. Your draft keeps the form.</span></span>
    </label>
    {#if way === 'email'}<Field label="Your email address" hint="Visitors can see this address." {error}>
        {#snippet control(a)}<input {...a} class="w-full" type="email" placeholder="hello@example.com" bind:value={email} />{/snippet}
      </Field>{/if}
  </fieldset>
  <div><Button type="submit" variant="primary" {busy}>{way === 'address' ? 'Check address' : 'Use email button'}</Button></div>
  {#if busy}<Alert flush>Checking the address…</Alert>{/if}
</form>

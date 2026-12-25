<script lang="ts">
  import type { Block } from './site';
  import { formLang, formPost, submitAnswers } from './delivery';
  import { form } from './behaviors';
  import { formSpec } from './form';
  import { limits, wordsFor } from './questions';
  let { block, publicView }: { block: Block; publicView: boolean } = $props();
  const uid = $props.id();
  const o = $derived(block.settings ?? {});
  const spec = $derived(formSpec(block));
  const words = $derived(wordsFor(formLang()));
  /** The address that takes the answers, or an email address on websites that cannot reach it. */
  const post = $derived(formPost(block.nodeId ?? ''));
  const button = $derived(o.submit || words[block.kind as 'Contact']);
  const field = 'site:w-full site:min-w-0 site:min-h-11 site:px-3 site:py-2.5 site:border site:border-current/40 site:rounded-theme site:bg-transparent site:text-inherit site:[font:inherit] site:aria-invalid:border-[color-mix(in_srgb,#cc0000_45%,currentColor)]';
  const press = 'site:inline-flex site:items-center site:min-h-11 site:px-6 site:py-2.5 site:border-0 site:rounded-press site:bg-brand site:text-on-brand site:outlines:bg-transparent site:outlines:text-inherit site:outlines:shadow-[inset_0_0_0_1.5px_currentColor] site:[font:inherit] site:no-underline site:justify-self-start site:cursor-pointer';
  const wrong = 'site:m-0 site:text-[color-mix(in_srgb,#cc0000_45%,currentColor)] site:empty:hidden';
  const types = { short: 'text', email: 'email', phone: 'tel', date: 'date' } as const;
  const fills = { email: 'email', phone: 'tel', short: 'on' } as const;
  function attach(node: HTMLFormElement) {
    return form(node, publicView ? (values) => submitAnswers(spec, values) : post ? undefined : 'preview');
  }
</script>

<h2>{block.heading}</h2>
{#if block.text}<p class="site:whitespace-pre-wrap">{block.text}</p>{/if}
{#if post.startsWith('mailto:')}
  <p class="site:m-0"><a class={press} href={post + '?subject=' + encodeURIComponent(block.heading)}>{words.write}</a></p>
{:else}
  <form class="site:grid site:gap-4.5" data-form data-post={post || undefined} novalidate use:attach>
    {#each spec.questions as q (q.id)}
      {@const id = uid + '-' + q.id}
      <div class="site:grid site:gap-1.5" data-question={q.id} data-kind={q.kind} data-required={q.required ? '' : undefined}>
        <label class="site:text-inherit site:text-[length:inherit]" for={id}>{q.label}{#if !q.required}<span class="site:opacity-75">{' (' + words.optional + ')'}</span>{/if}</label>
        {#if q.kind === 'long'}<textarea class={field} {id} name={q.id} rows="5" maxlength={limits.long} required={q.required} aria-describedby={id + '-wrong'}></textarea>
        {:else if q.kind === 'choice'}<select class={field} {id} name={q.id} required={q.required} aria-describedby={id + '-wrong'}>
            <option value="">{words.choose}</option>
            {#each q.choices ?? [] as choice (choice)}<option>{choice}</option>{/each}
          </select>
        {:else}<input
            class={field}
            {id}
            name={q.id}
            type={types[q.kind]}
            maxlength={q.kind === 'date' ? undefined : limits[q.kind]}
            autocomplete={q.id === 'name' ? 'name' : q.kind === 'date' ? 'off' : fills[q.kind]}
            required={q.required}
            aria-describedby={id + '-wrong'}
          />{/if}
        <p class={wrong} id={id + '-wrong'} role="alert" data-wrong></p>
      </div>
    {/each}
    {#if spec.consent}<div class="site:grid site:gap-1.5" data-consent>
        <label class="site:text-inherit site:text-[length:inherit] site:flex site:items-start site:gap-2.5"><input class="site:mt-1 site:size-4.5 site:flex-none" type="checkbox" required aria-describedby={uid + '-agree'} />{o.consent || 'I agree to submit my information.'}</label>
        <p class={wrong} id={uid + '-agree'} role="alert" data-wrong></p>
      </div>{/if}
    <!-- People never see this field. Programs that fill in every field do. -->
    <div class="site:sr-only" aria-hidden="true"><label>Website<input type="text" name="website-address" tabindex="-1" autocomplete="off" data-trap /></label></div>
    <p class="site:m-0 site:hidden site:noscript:block">{words.script}</p>
    <button class={press} type="submit">{button}</button>
    <p class="site:m-0 site:empty:hidden" role="alert" data-note></p>
  </form>
  <div class="site:rounded-theme site:bg-current/6 site:p-7" role="status" tabindex="-1" hidden data-thanks>
    <p class="site:m-0 site:whitespace-pre-wrap">{o.success || words.thanks}</p>
  </div>
{/if}

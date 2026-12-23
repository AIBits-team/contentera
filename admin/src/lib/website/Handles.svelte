<script lang="ts">
  import type { Appearance } from './responsive';
  let { value, save }: { value: Appearance; save: (patch: Appearance) => void } = $props();
  let hint = $state('');
  function start(e: PointerEvent, key: string) {
    e.stopPropagation();
    e.preventDefault();
    const button = e.currentTarget as HTMLElement,
      box = button.closest('section')!,
      parent = box.parentElement!;
    const zoom = parent.getBoundingClientRect().width / parent.offsetWidth;
    const pad =
      value.padding ??
      ['Top', 'Right', 'Bottom', 'Left'].map((side) =>
        Math.min(
          160,
          Math.round(
            parseFloat(
              getComputedStyle(box.querySelector('.inside')!).getPropertyValue(
                'padding-' + side.toLowerCase()
              )
            ) || 0
          )
        )
      );
    const prop = key === 'width' ? 'width' : key === 'margin' ? 'margin-top' : '--inner';
    let patch: Appearance | null = null;
    button.setPointerCapture(e.pointerId);
    function move(ev: PointerEvent) {
      const dx = (ev.clientX - e.clientX) / zoom,
        dy = (ev.clientY - e.clientY) / zoom;
      const step = ev.altKey ? 1 : 8;
      let n: number;
      if (key === 'width') {
        const raw = (value.width ?? 100) + (100 * dx) / parent.offsetWidth;
        n = Math.max(
          10,
          Math.min(100, Math.round(ev.altKey ? raw : (Math.round((raw * 12) / 100) * 100) / 12))
        );
        patch = { width: n };
        box.style.width = n + '%';
      } else {
        const i = ['top', 'right', 'bottom', 'left'].indexOf(key);
        const delta = i < 0 ? dy : [dy, -dx, -dy, dx][i];
        n = Math.max(
          0,
          Math.min(160, step * Math.round(((i < 0 ? (value.space ?? 0) : pad[i]) + delta) / step))
        );
        if (i < 0) {
          patch = { space: n };
          box.style.marginTop = n + 'px';
        } else {
          const padding = [...pad];
          padding[i] = n;
          patch = { padding };
          box.style.setProperty('--inner', padding.map((x) => x + 'px').join(' '));
        }
      }
      hint = key + ' ' + n + (key === 'width' ? '%' : 'px');
    }
    button.onpointermove = move;
    button.onlostpointercapture = () => {
      button.onpointermove = null;
      box.style.removeProperty(prop);
      hint = '';
      if (patch) save(patch);
    };
    button.onpointercancel = () => {
      patch = null;
    };
  }

  const FLAT = 'left-1/2 h-2.5 w-5 cursor-ns-resize';
  const TALL = 'top-1/2 h-5 w-2.5 cursor-ew-resize';
  const PLACE: Record<string, string> = {
    width: `${TALL} left-full`,
    margin: `${FLAT} top-0`,
    top: `${FLAT} top-4`,
    bottom: `${FLAT} top-[calc(100%_-_16px)]`,
    left: `${TALL} left-4`,
    right: `${TALL} left-[calc(100%_-_16px)]`
  };
</script>

{#each Object.keys(PLACE) as key (key)}
  <button
    class={['absolute z-6 min-h-0 -translate-1/2 touch-none border-2 border-white bg-accent p-0 shadow-[0_0_0_1px_var(--color-accent-active)]', PLACE[key]]}
    aria-label={'Drag ' + key + (key === 'width' || key === 'margin' ? '' : ' padding')}
    title="Drag to adjust · Alt for free movement"
    onpointerdown={(e) => start(e, key)}
  ></button>
{/each}
{#if hint}<div class="pointer-events-none absolute inset-y-0 right-0 left-1/2 z-7 border-l border-dashed border-l-accent"><output class="absolute top-[42%] rounded-[6px] bg-accent p-1.5 whitespace-nowrap text-white">{hint}</output></div>{/if}

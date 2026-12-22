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
</script>

{#each ['width', 'margin', 'top', 'bottom', 'left', 'right'] as key (key)}
  <button
    class={'handle ' + key}
    aria-label={'Drag ' + key + (key === 'width' || key === 'margin' ? '' : ' padding')}
    title="Drag to adjust · Alt for free movement"
    onpointerdown={(e) => start(e, key)}
  ></button>
{/each}
{#if hint}<div class="guide"><output>{hint}</output></div>{/if}

<style>
  button.handle {
    position: absolute;
    z-index: 6;
    background: var(--editor-accent);
    border: 2px solid white;
    box-shadow: 0 0 0 1px var(--accent-active);
    width: 20px;
    height: 10px;
    padding: 0;
    min-height: 0;
    touch-action: none;
    cursor: ns-resize;
    left: 50%;
    transform: translate(-50%, -50%);
  }
  .margin {
    top: 0;
  }
  .top {
    top: 16px;
  }
  .bottom {
    top: calc(100% - 16px);
  }
  button.left,
  button.right,
  button.width {
    top: 50%;
    width: 10px;
    height: 20px;
    cursor: ew-resize;
  }
  button.left {
    left: 16px;
  }
  button.right {
    left: calc(100% - 16px);
  }
  button.width {
    left: 100%;
  }
  .guide {
    position: absolute;
    inset: 0 0 0 50%;
    border-left: 1px dashed var(--editor-accent);
    pointer-events: none;
    z-index: 7;
  }
  output {
    position: absolute;
    top: 42%;
    background: var(--editor-accent);
    color: white;
    padding: 6px;
    white-space: nowrap;
    border-radius: 6px;
  }
</style>

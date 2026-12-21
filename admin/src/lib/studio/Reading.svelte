<script lang="ts">
  import { marker, sanitize } from './content.ts';
  let { value }: { value: string } = $props();
  function render(element: HTMLElement, content: string) {
    function update(next: string) {
      const root = sanitize(next.slice(marker.length));
      element.replaceChildren(...root.childNodes);
    }
    update(content);
    return { update };
  }
</script>

<div class="prose" use:render={value}></div>

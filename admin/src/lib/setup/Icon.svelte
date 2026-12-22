<script lang="ts" module>
  const PATHS = {
    doc: 'M7 3h7l5 5v13H7zM14 3v5h5M10 13h6M10 17h6',
    bag: 'M5 8h14l-1 12H6zM9 8V6a3 3 0 0 1 6 0v2',
    calendar: 'M7 5h10a3 3 0 0 1 3 3v9a3 3 0 0 1-3 3H7a3 3 0 0 1-3-3V8a3 3 0 0 1 3-3zM8 3v4M16 3v4M4 10h16',
    person: 'M8 8a4 4 0 1 0 8 0 4 4 0 1 0-8 0M4.5 20a7.5 7.5 0 0 1 15 0',
    question:
      'M5 5h14a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-6l-5 4v-4H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zM10 9.5a2 2 0 1 1 3 1.7c-.7.4-1 .8-1 1.5M12 14.5v.01',
    plus: 'M12 5v14M5 12h14',
    db: 'M5 6a7 3 0 1 0 14 0 7 3 0 1 0-14 0M5 6v12c0 1.7 3.1 3 7 3s7-1.3 7-3V6M5 12c0 1.7 3.1 3 7 3s7-1.3 7-3',
    open: 'M9 6l6 6-6 6',
    right: 'M5 12h14M13 6l6 6-6 6',
    left: 'M19 12H5M11 6l-6 6 6 6',
    check: 'M5 12.5l4.5 4.5L19 7.5',
    up: 'M6 14l6-6 6 6',
    down: 'M6 10l6 6 6-6',
    trash: 'M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13',
    search: 'M5 11a6 6 0 1 0 12 0 6 6 0 1 0-12 0M20 20l-4-4'
  };
  export type SetupIcon = keyof typeof PATHS;
</script>

<script lang="ts">
  let { name }: { name: SetupIcon } = $props();
</script>

<svg class="i" viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d={PATHS[name]} /></svg>

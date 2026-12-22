import { hydrate } from 'svelte';
import Page from '../src/lib/website/Page.svelte';
import { useSnapshot } from './snapshot.mjs';
const { props, paths, data } = JSON.parse(document.querySelector('#contentera-data').textContent);
useSnapshot(data);
hydrate(Page, { target: document.querySelector('#site'), props: { ...props, href: (id) => paths[id] } });

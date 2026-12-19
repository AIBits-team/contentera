import { mount } from 'svelte';
import Articles from './Articles.svelte';

const target = document.getElementById('app');
if (!target) throw new Error('Missing app container');
mount(Articles, { target: target });

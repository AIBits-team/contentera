import { componentize } from '@bytecodealliance/componentize-js';
import { writeFileSync } from 'node:fs';

const { component } = await componentize({
  sourcePath: 'plugin.js',
  witPath: 'wit',
  worldName: 'plugin',
  disableFeatures: ['random', 'stdio', 'clocks', 'http', 'fetch-event']
});
writeFileSync('dist/plugin.wasm', component);

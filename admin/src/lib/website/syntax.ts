/** Finds mistakes in JavaScript without running it. Studio loads this only when it is needed. */
import { parse } from 'acorn';
import { jsLimit } from './element';

const options = { ecmaVersion: 'latest', allowAwaitOutsideFunction: true, allowReturnOutsideFunction: true } as const;
/** What is wrong with the code, with its line, or nothing. In the Code widget there is no `element`. */
export function jsFault(js: string, box = false): string {
  const long = jsLimit(js);
  if (long) return long;
  try {
    // First alone, so that it cannot end the function around it.
    parse(js, options);
    if (!box) parse('async function run(element, event) {' + js + '\n}', options);
    return '';
  } catch (e) {
    const { message, loc } = e as Error & { loc?: { line: number } };
    const says = message.replace(/ \(\d+:\d+\)$/, '');
    const line = Math.min(loc?.line ?? 1, js.split('\n').length);
    const word = /^Identifier '(.+)' has already been declared$/.exec(says)?.[1];
    return (
      'Line ' + line + ': ' +
      (word
        ? word + ' exists already. Choose another name.'
        : /^Unterminated (string|template)/.test(says)
          ? 'the text has no closing quote.'
          : says === 'Unexpected token'
            ? 'something is missing here or does not belong here, such as a bracket or a comma.'
            : says[0].toLowerCase() + says.slice(1) + '.')
    );
  }
}

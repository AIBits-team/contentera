import { createHash } from 'node:crypto';
/**
 * The file of a Code widget. The page shows it in a closed frame, and the server sends it with rules of its
 * own (policy.mjs), so its code sees nothing of the website. All it can do is tell the page its height.
 */
const name = (prefix, text, ext) => prefix + '-' + createHash('sha256').update(text).digest('hex').slice(0, 16) + '.' + ext;
const escape = (s) => s.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('"', '&quot;');
/** Hosts without those rules could show the file by itself, with access to the website. So it stops there. */
const alone = 'if(self===top){stop();location.replace("/")}';
const height =
  'addEventListener("DOMContentLoaded",function(){new ResizeObserver(function(){parent.postMessage({box:document.documentElement.getBoundingClientRect().height},"*")}).observe(document.documentElement)});';
/** The visitor chose the light or the dark version of the website. */
const follows =
  'addEventListener("message",function(e){if(e.source===parent&&/^(light|dark)$/.test(e.data.look))document.documentElement.dataset.look=e.data.look});';
export function boxFile({ html = '', js = '', css, name: title, lang, test, flips }) {
  const sheet = name('site', css, 'css');
  const before =
    '<!doctype html><html lang="' + lang + '"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta name="robots" content="noindex"><title>' +
    escape(title) +
    '</title><script>' +
    alone +
    height +
    (flips ? follows : '');
  const after = '</script><link rel="stylesheet" href="/' + sheet + '"></head><body>\n' + html + '\n';
  // Lines count from the start of the file, and people count them in their JavaScript.
  const line = after.split('\n').length;
  const report = test
    ? 'addEventListener("error",function(e){parent.postMessage({boxError:e.message?e.message.replace(/^Uncaught /,""):"A file could not be loaded.",line:e.lineno-' + line + '},"*")},true);addEventListener("load",function(){parent.postMessage({ready:true,box:document.documentElement.getBoundingClientRect().height},"*")});'
    : '';
  const text = before + report + after + (js ? '<script>\n' + js + '\n</script>' : '') + '</body></html>';
  const file = name('box', text, 'html');
  return { name: file, files: { [file]: Buffer.from(text).toString('base64'), [sheet]: Buffer.from(css).toString('base64') } };
}

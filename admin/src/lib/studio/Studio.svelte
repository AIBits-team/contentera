<script lang="ts">
  import Icon from '../components/Icon.svelte';
  import { onMount } from 'svelte';
  import { Editor, type JSONContent } from '@tiptap/core';
  import StarterKit from '@tiptap/starter-kit';
  import { TableKit } from '@tiptap/extension-table';
  import DragHandle from '@tiptap/extension-drag-handle';
  import Placeholder from '@tiptap/extension-placeholder';
  import Image from '@tiptap/extension-image';
  import Media from './Media.svelte';
  import { isRich, unpack, pack, sanitize, imageSource, type Picture } from './content.ts';

  let {
    cover = $bindable(null),
    value,
    change,
    id,
    label,
    disabled,
    media,
    error,
    required
  }: {
    cover: Picture | null;
    value: string;
    change: (s: string) => void;
    id: string;
    label: string;
    disabled: boolean;
    media: Media | undefined;
    error?: string;
    required: boolean;
  } = $props();

  let host: HTMLDivElement;
  let editor = $state.raw<Editor>();
  export function removeCover() {
    cover = null;
    if (editor) sync(editor);
  }
  let menu = $state(false);
  let selection = $state<{ top: number; left: number } | null>(null);
  let inTable = $state(false);
  let activeLink = $state(false);
  let notice = $state('');

  const picture = Image.extend({
    addAttributes() {
      return {
        src: { default: null, parseHTML: (node) => node.querySelector('img')?.getAttribute('src') },
        alt: { default: '', parseHTML: (node) => node.querySelector('img')?.alt ?? '' },
        caption: { default: '', parseHTML: (node) => node.querySelector('figcaption')?.textContent ?? '' }
      };
    },
    parseHTML() {
      return [
        {
          tag: 'figure',
          getAttrs: (node) => (imageSource(node.querySelector('img')?.getAttribute('src')) ? {} : false)
        }
      ];
    },
    renderHTML({ node }) {
      const { src, alt, caption } = node.attrs;
      return ['figure', {}, ['img', { src, alt }], ['figcaption', {}, String(caption ?? '')]];
    }
  });

  function sync(ed: Editor) {
    const json = ed.getJSON();
    const simple = json.content?.every(
      (n) => n.type === 'paragraph' && n.content?.every((t) => t.type === 'text' && !t.marks?.length) !== false
    );
    const text = ed.getText({ blockSeparator: '\n' });
    if (!cover && (simple || ed.isEmpty) && !isRich(text)) change(text);
    else change(pack(ed.getHTML(), cover));
  }

  export function insert(image: Picture, where: 'cover' | 'body' | 'replace') {
    if (!editor || disabled) return;
    if (where === 'cover') {
      cover = image;
      sync(editor);
    } else if (where === 'replace')
      editor
        .chain()
        .focus()
        .updateAttributes('image', { ...image })
        .run();
    else
      editor
        .chain()
        .focus()
        .insertContent({ type: 'image', attrs: { ...image } })
        .run();
  }

  function link() {
    if (!editor) return;
    const url = window.prompt(
      'Enter a web address, or leave blank to remove the link.',
      editor.getAttributes('link').href ?? 'https://'
    );
    if (url === null) return;
    notice = '';
    if (!url) editor.chain().focus().extendMarkRange('link').unsetLink().run();
    else if (/^https?:\/\//i.test(url))
      editor.chain().focus().extendMarkRange('link').setLink({ href: url }).run();
    else notice = 'Use a link starting with https:// or http://.';
  }

  function place(ed: Editor) {
    inTable = ed.isActive('table');
    activeLink = ed.isActive('link');
    const { from, to } = ed.state.selection;
    if (from === to || ed.isActive('image') || !ed.isFocused) {
      selection = null;
      return;
    }
    const point = ed.view.coordsAtPos(from);
    const rect = host.getBoundingClientRect();
    selection = {
      left: Math.max(0, Math.min(rect.width - 210, point.left - rect.left)),
      top: point.top - rect.top - 52
    };
  }

  onMount(() => {
    const rich = Boolean(isRich(value));
    const parts = unpack(value);
    cover = parts.cover;
    const content: JSONContent | string = rich
      ? parts.body
      : {
          type: 'doc',
          content: value
            .split('\n')
            .map((line) => ({ type: 'paragraph', content: line ? [{ type: 'text', text: line }] : [] }))
        };
    const ed = new Editor({
      element: host,
      content,
      editable: !disabled,
      extensions: [
        StarterKit.configure({
          heading: { levels: [2, 3] },
          link: { openOnClick: false, autolink: false, linkOnPaste: false }
        }),
        TableKit,
        picture,
        Placeholder.configure({ placeholder: 'Write your story, or type / to insert a block…' }),
        DragHandle.configure({
          render: () => {
            const grip = document.createElement('span');
            grip.className = 'studio-grip';
            grip.textContent = '⠿';
            grip.title = 'Drag to move this block';
            return grip;
          }
        })
      ],
      editorProps: {
        attributes: { id, role: 'textbox', 'aria-label': label, 'aria-multiline': 'true', class: 'prose' },
        transformPastedHTML: (html) => sanitize(html).innerHTML,
        handleKeyDown(view, event) {
          if (event.key === 'Escape') {
            menu = false;
            return false;
          }
          if (event.key === '/' && !view.state.selection.$from.parent.textContent && !inTable) {
            menu = true;
            return true;
          }
          menu = false;
          return false;
        },
        handleDrop(view, event, _slice, moved) {
          if (moved) return false;
          const file = event.dataTransfer?.files[0],
            key = event.dataTransfer?.getData('application/x-contentera-media');
          if (!file && !key) return false;
          event.preventDefault();
          const pos = view.posAtCoords({ left: event.clientX, top: event.clientY });
          if (pos) editor?.commands.setTextSelection(pos.pos);
          if (file) media?.file(file);
          else if (key) media?.select(key);
          return true;
        },
        handlePaste(_view, event) {
          const file = event.clipboardData?.files[0];
          if (!file) return false;
          media?.file(file);
          return true;
        },
        handleClickOn(_view, _pos, node, nodePos) {
          if (node.type.name !== 'image' || disabled) return false;
          editor?.commands.setNodeSelection(nodePos);
          media?.show('replace', node.attrs as Picture);
          return true;
        }
      },
      onSelectionUpdate: ({ editor }) => place(editor),
      onBlur: () => {
        selection = null;
      },
      onUpdate: ({ editor }) => {
        sync(editor);
        place(editor);
      }
    });
    editor = ed;
    return () => ed.destroy();
  });
  $effect(() => {
    editor?.setEditable(!disabled, false);
  });
</script>

{#snippet formatting(ed: Editor)}
  <button
    type="button"
    onmousedown={(e) => e.preventDefault()}
    aria-label="Bold"
    onclick={() => ed.chain().focus().toggleBold().run()}
  >
    <b>B</b>
  </button>
  <button
    type="button"
    onmousedown={(e) => e.preventDefault()}
    aria-label="Italic"
    onclick={() => ed.chain().focus().toggleItalic().run()}
  >
    <i>I</i>
  </button>
  <button
    type="button"
    onmousedown={(e) => e.preventDefault()}
    aria-label="Underline"
    onclick={() => ed.chain().focus().toggleUnderline().run()}
  >
    <u>U</u>
  </button>
  <button type="button" onmousedown={(e) => e.preventDefault()} class:active={activeLink} onclick={link}>
    Link
  </button>
{/snippet}

<div class="studio">
  <div class="head">
    <strong>{label.replaceAll('_', ' ')}{required ? ' *' : ''}</strong>
  </div>
  {#if editor}
    {@const ed = editor}
    <fieldset {disabled}>
      <div class="tools" role="group" aria-label="Formatting">
        <button type="button" aria-label="Undo" onclick={() => ed.chain().focus().undo().run()}><Icon name="undo" size={18} /></button>
        <button type="button" aria-label="Redo" onclick={() => ed.chain().focus().redo().run()}><span class="redo"><Icon name="undo" size={18} /></span></button>
        {@render formatting(ed)}
        <button type="button" onclick={() => media?.show()}>Image</button>
        <button type="button" aria-expanded={menu} onclick={() => (menu = !menu)}><Icon name="add" size={16} />Insert</button>
      </div>
      {#if menu}
        <div class="tools choices" role="group" aria-label="Insert block">
          <button
            type="button"
            onclick={() => {
              menu = false;
              ed.view.focus();
              ed.chain().focus().setParagraph().run();
            }}
          >
            Paragraph
          </button>
          <button
            type="button"
            onclick={() => {
              menu = false;
              ed.view.focus();
              ed.chain().focus().toggleHeading({ level: 2 }).run();
            }}
          >
            Heading
          </button>
          <button
            type="button"
            onclick={() => {
              menu = false;
              ed.view.focus();
              ed.chain().focus().toggleHeading({ level: 3 }).run();
            }}
          >
            Subheading
          </button>
          <button
            type="button"
            onclick={() => {
              menu = false;
              ed.view.focus();
              ed.chain().focus().toggleBulletList().run();
            }}
          >
            Bullet list
          </button>
          <button
            type="button"
            onclick={() => {
              menu = false;
              ed.view.focus();
              ed.chain().focus().toggleOrderedList().run();
            }}
          >
            Numbered list
          </button>
          <button
            type="button"
            onclick={() => {
              menu = false;
              ed.view.focus();
              ed.chain().focus().toggleBlockquote().run();
            }}
          >
            Quote
          </button>
          <button
            type="button"
            onclick={() => {
              menu = false;
              ed.view.focus();
              ed.chain().focus().insertTable({ rows: 3, cols: 2 }).run();
            }}
          >
            Table
          </button>
          <button
            type="button"
            onclick={() => {
              menu = false;
              ed.view.focus();
              ed.chain().focus().setHorizontalRule().run();
            }}
          >
            Divider
          </button>
          <button
            type="button"
            onclick={() => {
              menu = false;
              media?.show();
            }}
          >
            Choose image
          </button>
        </div>
      {/if}
      {#if inTable}
        <div class="tools">
          <button type="button" onclick={() => ed.chain().focus().addRowAfter().run()}><Icon name="add" size={16} />Row</button>
          <button type="button" onclick={() => ed.chain().focus().addColumnAfter().run()}><Icon name="add" size={16} />Column</button>
          <button type="button" onclick={() => ed.chain().focus().deleteTable().run()}>Remove table</button>
        </div>
      {/if}
    </fieldset>
  {/if}
  <div style="position:relative;min-width:0">
    {#if editor}
      {@const ed = editor}
      {#if selection}
        <div
          class="tools floating"
          style:top={selection.top + 'px'}
          style:left={selection.left + 'px'}
          role="group"
          aria-label="Selected text"
        >
          {@render formatting(ed)}
        </div>
      {/if}
    {/if}
    <div class="host" bind:this={host}></div>
  </div>
  {#if error || notice}<span role="alert">{error || notice}</span>{/if}
</div>

<style>
  .studio {
    display: contents;
  }
  .head,
  .tools {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px;
  }
  .head {
    justify-content: space-between;
    margin-bottom: -14px;
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
  strong::first-letter {
    text-transform: uppercase;
  }
  fieldset {
    order: -1;
    position: sticky;
    top: 70px;
    z-index: 1;
    border: 0;
    padding: 0;
    margin: 0;
    min-width: 0;
  }
  .tools {
    background: var(--surface-2);
    padding: 6px;
    border-radius: 12px;
  }
  .choices {
    margin-top: 6px;
    border: 1px solid var(--border);
  }
  button {
    border: 0;
    padding: 7px 10px;
    background: transparent;
    font-size: 14px;
    font-weight: 550;
  }
  button:hover:not(:disabled),
  button.active {
    background: var(--surface);
    color: var(--link);
  }
  .redo {
    display: block;
    transform: scaleX(-1);
  }
  .host {
    margin: 0;
    min-width: 0;
  }
  .host :global(.tiptap) {
    min-height: 230px;
    outline: none;
    padding: 0 6px 0 26px;
  }
  .host :global(p.is-editor-empty:first-child::before) {
    content: attr(data-placeholder);
    color: var(--text-muted);
    pointer-events: none;
    float: left;
    height: 0;
  }
  .host :global(.studio-grip) {
    cursor: grab;
    font-size: 22px;
    color: var(--text-muted);
    padding-right: 6px;
  }
  .floating {
    position: absolute;
    z-index: 4;
    box-shadow: var(--shadow);
    border: 1px solid var(--border);
  }
  [role='alert'] {
    color: var(--danger-fg);
  }
</style>

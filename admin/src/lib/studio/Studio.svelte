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
  export function passage() {
    const ed = editor;
    if (!ed) return;
    const { doc, selection } = ed.state;
    const { $from: start, $to: end, empty } = selection;
    if (!start.sameParent(end) || !start.parent.isTextblock) return;
    const from = empty ? start.start() : selection.from,
      to = empty ? end.end() : selection.to;
    let safe = true;
    doc.nodesBetween(from, to, (n) => {
      if (n.isLeaf && !n.isText) safe = false;
    });
    if (!safe) return;
    return {
      text: doc.textBetween(from, to),
      label: empty ? 'Paragraph' : 'Selection',
      apply(value: string) {
        if (ed.isDestroyed || ed.state.doc !== doc) throw Error('Select the passage again.');
        ed.view.dispatch(ed.state.tr.insertText(value, from, to));
        const changed = ed.state.doc;
        return () => {
          if (ed.isDestroyed || ed.state.doc !== changed) throw Error('The story has changed.');
          ed.view.dispatch(ed.state.tr.replaceWith(0, changed.content.size, doc.content));
        };
      }
    };
  }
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

  const buttonClass =
    'border-0 bg-transparent px-2.5 py-1.75 text-control font-label hover:not-disabled:bg-panel hover:not-disabled:text-link';
  const toolsClass = 'flex flex-wrap items-center gap-1 rounded-md bg-page p-1.5';
</script>

{#snippet formatting(ed: Editor)}
  <button class={buttonClass}
    type="button"
    onmousedown={(e) => e.preventDefault()}
    aria-label="Bold"
    onclick={() => ed.chain().focus().toggleBold().run()}
  >
    <b>B</b>
  </button>
  <button class={buttonClass}
    type="button"
    onmousedown={(e) => e.preventDefault()}
    aria-label="Italic"
    onclick={() => ed.chain().focus().toggleItalic().run()}
  >
    <i>I</i>
  </button>
  <button class={buttonClass}
    type="button"
    onmousedown={(e) => e.preventDefault()}
    aria-label="Underline"
    onclick={() => ed.chain().focus().toggleUnderline().run()}
  >
    <u>U</u>
  </button>
  <button class="border-0 bg-transparent px-2.5 py-1.75 text-control font-label hover:not-disabled:bg-panel hover:not-disabled:text-link [&.active]:bg-panel [&.active]:text-link" type="button" onmousedown={(e) => e.preventDefault()} class:active={activeLink} onclick={link}>
    Link
  </button>
{/snippet}

<div class="contents">
  <div class="-mb-3.5 flex flex-wrap items-center justify-between gap-1 text-sm text-muted">
    <strong class="first-letter:uppercase">{label.replaceAll('_', ' ')}{required ? ' *' : ''}</strong>
  </div>
  {#if editor}
    {@const ed = editor}
    <fieldset class="sticky top-17.5 z-1 -order-1 m-0 min-w-0 border-0 p-0" {disabled}>
      <div class={['tools', toolsClass]} role="group" aria-label="Formatting">
        <button class={buttonClass} type="button" aria-label="Undo" onclick={() => ed.chain().focus().undo().run()}><Icon name="undo" size={18} /></button>
        <button class={buttonClass} type="button" aria-label="Redo" onclick={() => ed.chain().focus().redo().run()}><span class="block transform-[scaleX(-1)]"><Icon name="undo" size={18} /></span></button>
        {@render formatting(ed)}
        <button class={buttonClass} type="button" onclick={() => media?.show()}>Image</button>
        <button class={buttonClass} type="button" aria-expanded={menu} onclick={() => (menu = !menu)}><Icon name="add" size={16} />Insert</button>
      </div>
      {#if menu}
        <div class="tools mt-1.5 flex flex-wrap items-center gap-1 rounded-md border border-line bg-page p-1.5" role="group" aria-label="Insert block">
          <button class={buttonClass}
            type="button"
            onclick={() => {
              menu = false;
              ed.view.focus();
              ed.chain().focus().setParagraph().run();
            }}
          >
            Paragraph
          </button>
          <button class={buttonClass}
            type="button"
            onclick={() => {
              menu = false;
              ed.view.focus();
              ed.chain().focus().toggleHeading({ level: 2 }).run();
            }}
          >
            Heading
          </button>
          <button class={buttonClass}
            type="button"
            onclick={() => {
              menu = false;
              ed.view.focus();
              ed.chain().focus().toggleHeading({ level: 3 }).run();
            }}
          >
            Subheading
          </button>
          <button class={buttonClass}
            type="button"
            onclick={() => {
              menu = false;
              ed.view.focus();
              ed.chain().focus().toggleBulletList().run();
            }}
          >
            Bullet list
          </button>
          <button class={buttonClass}
            type="button"
            onclick={() => {
              menu = false;
              ed.view.focus();
              ed.chain().focus().toggleOrderedList().run();
            }}
          >
            Numbered list
          </button>
          <button class={buttonClass}
            type="button"
            onclick={() => {
              menu = false;
              ed.view.focus();
              ed.chain().focus().toggleBlockquote().run();
            }}
          >
            Quote
          </button>
          <button class={buttonClass}
            type="button"
            onclick={() => {
              menu = false;
              ed.view.focus();
              ed.chain().focus().insertTable({ rows: 3, cols: 2 }).run();
            }}
          >
            Table
          </button>
          <button class={buttonClass}
            type="button"
            onclick={() => {
              menu = false;
              ed.view.focus();
              ed.chain().focus().setHorizontalRule().run();
            }}
          >
            Divider
          </button>
          <button class={buttonClass}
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
        <div class={['tools', toolsClass]}>
          <button class={buttonClass} type="button" onclick={() => ed.chain().focus().addRowAfter().run()}><Icon name="add" size={16} />Row</button>
          <button class={buttonClass} type="button" onclick={() => ed.chain().focus().addColumnAfter().run()}><Icon name="add" size={16} />Column</button>
          <button class={buttonClass} type="button" onclick={() => ed.chain().focus().deleteTable().run()}>Remove table</button>
        </div>
      {/if}
    </fieldset>
  {/if}
  <div style="position:relative;min-width:0">
    {#if editor}
      {@const ed = editor}
      {#if selection}
        <div
          class="tools floating absolute z-4 flex flex-wrap items-center gap-1 rounded-md border border-line bg-page p-1.5 shadow-card"
          style:top={selection.top + 'px'}
          style:left={selection.left + 'px'}
          role="group"
          aria-label="Selected text"
        >
          {@render formatting(ed)}
        </div>
      {/if}
    {/if}
    <div class="min-w-0 [&_.studio-grip]:cursor-grab [&_.studio-grip]:pr-1.5 [&_.studio-grip]:text-[22px] [&_.studio-grip]:text-muted [&_.tiptap]:min-h-57.5 [&_.tiptap]:py-0 [&_.tiptap]:pr-1.5 [&_.tiptap]:pl-6.5 [&_.tiptap]:outline-none [&_p.is-editor-empty:first-child]:before:pointer-events-none [&_p.is-editor-empty:first-child]:before:[float:left] [&_p.is-editor-empty:first-child]:before:h-0 [&_p.is-editor-empty:first-child]:before:text-muted [&_p.is-editor-empty:first-child]:before:content-[attr(data-placeholder)]" bind:this={host}></div>
  </div>
  {#if error || notice}<span class="text-danger-fg" role="alert">{error || notice}</span>{/if}
</div>

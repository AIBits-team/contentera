/**
 * Conversations with the assistant, kept in this browser so that Home can list them and a person
 * can reopen one.
 *
 * No server stores conversations, and nothing secret is written here: an entry holds the person's
 * message, the agent's reply (its text, the tool traces it showed and the change set it proposed)
 * or a problem line. Agent tokens never appear in a transcript.
 */
import type { KeyValueStore } from './connection';
import type { AgentReply } from './runner';

const KEY = 'contentera.agent-conversations';

/** Most conversations kept; the oldest are dropped. */
export const MAX_CONVERSATIONS = 20;
/** Most entries kept per conversation; the oldest are dropped. */
export const MAX_ENTRIES = 60;
/** Longest title, in characters. */
export const MAX_TITLE = 80;

export type StoredEntry =
  | { kind: 'me'; text: string }
  | { kind: 'agent'; reply: AgentReply }
  | { kind: 'problem'; text: string; code?: string };

export interface Conversation {
  id: string;
  /** The signed-in person who held it. A browser profile may be shared, so nobody else sees it. */
  ownerId: string;
  /** The agent the conversation was held with, so reopening it selects that agent again. */
  agentId: string;
  title: string;
  /** ISO timestamp of the last exchange. */
  updatedAt: string;
  entries: StoredEntry[];
}

function defaultStore(): KeyValueStore | null {
  try {
    return typeof localStorage === 'undefined' ? null : localStorage;
  } catch {
    return null;
  }
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);

function validEntry(v: unknown): StoredEntry | null {
  if (!isObj(v)) return null;
  if (v.kind === 'me' && typeof v.text === 'string') return { kind: 'me', text: v.text };
  if (v.kind === 'problem' && typeof v.text === 'string') {
    return { kind: 'problem', text: v.text, ...(typeof v.code === 'string' ? { code: v.code } : {}) };
  }
  if (v.kind === 'agent' && isObj(v.reply) && typeof v.reply.text === 'string') {
    const reply = v.reply as unknown as AgentReply;
    return { kind: 'agent', reply: { ...reply, actions: Array.isArray(reply.actions) ? reply.actions : [] } };
  }
  return null;
}

function validConversation(v: unknown): Conversation | null {
  if (!isObj(v)) return null;
  if (typeof v.id !== 'string' || typeof v.agentId !== 'string' || typeof v.title !== 'string') return null;
  if (typeof v.ownerId !== 'string' || typeof v.updatedAt !== 'string' || !Array.isArray(v.entries)) return null;
  const entries = v.entries.map(validEntry).filter((e): e is StoredEntry => e !== null);
  return { id: v.id, ownerId: v.ownerId, agentId: v.agentId, title: v.title, updatedAt: v.updatedAt, entries };
}

const byNewest = (a: Conversation, b: Conversation) => b.updatedAt.localeCompare(a.updatedAt);

function read(store: KeyValueStore | null): Conversation[] {
  try {
    const raw = store?.getItem(KEY);
    if (!raw) return [];
    const parsed: unknown = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed.map(validConversation).filter((c): c is Conversation => c !== null).sort(byNewest);
  } catch {
    // Unreadable or corrupt storage: start again rather than break the screens that list it.
    return [];
  }
}

function write(list: Conversation[], store: KeyValueStore | null): void {
  try {
    store?.setItem(KEY, JSON.stringify(list));
  } catch {
    /* storage full or unavailable: the conversation stays in memory for this page only */
  }
}

/** A title for a conversation: the first line of its first message, cut to {@link MAX_TITLE}. */
export function titleOf(text: string): string {
  const line = text.trim().split('\n')[0]?.trim() ?? '';
  return line.length > MAX_TITLE ? `${line.slice(0, MAX_TITLE - 1)}…` : line;
}

/** A new conversation id. */
export function newConversationId(): string {
  const uuid = globalThis.crypto?.randomUUID?.();
  return uuid ?? `c-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

/** The conversations of one person, newest first. Without an owner, every stored conversation. */
export function loadConversations(ownerId?: string, store: KeyValueStore | null = defaultStore()): Conversation[] {
  const list = read(store);
  return ownerId === undefined ? list : list.filter((c) => c.ownerId === ownerId);
}

export function getConversation(id: string, store: KeyValueStore | null = defaultStore()): Conversation | null {
  return read(store).find((c) => c.id === id) ?? null;
}

/** Insert or replace a conversation, keep the list newest first and capped, and return the new list. */
export function saveConversation(
  conversation: Conversation,
  store: KeyValueStore | null = defaultStore()
): Conversation[] {
  const firstMessage = conversation.entries.find((e) => e.kind === 'me');
  const trimmed: Conversation = {
    ...conversation,
    title: titleOf(conversation.title || (firstMessage?.kind === 'me' ? firstMessage.text : '')),
    entries: conversation.entries.slice(-MAX_ENTRIES)
  };
  const list = [trimmed, ...read(store).filter((c) => c.id !== trimmed.id)].sort(byNewest).slice(0, MAX_CONVERSATIONS);
  write(list, store);
  return list;
}

export function removeConversation(id: string, store: KeyValueStore | null = defaultStore()): Conversation[] {
  const list = read(store).filter((c) => c.id !== id);
  write(list, store);
  return list;
}

/** Forget every conversation. Called on sign-out, so nothing is left for the next person on this browser. */
export function clearConversations(store: KeyValueStore | null = defaultStore()): void {
  try {
    store?.removeItem(KEY);
  } catch {
    /* nothing to clear */
  }
}

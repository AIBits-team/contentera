/**
 * Conversations with the assistant, kept in this browser so that Home can list them and a person
 * can reopen one.
 *
 * No server stores conversations, and nothing secret is written here: an entry holds the person's
 * message, the agent's reply (its text, the tool traces it showed and the change set it proposed)
 * or a problem line, the answers to its questions and its plan with what it used. Agent tokens never appear in a transcript.
 */
import type { KeyValueStore } from './connection';
import { isReaction, type Answer, type PlanStep } from './dialogue';
import type { Estimate, Limit, Spent } from './estimate';
import type { Billing } from './models';
import type { AgentReply } from './runner';

const KEY = 'contentera.agent-conversations';

/** Most conversations kept; the oldest are dropped. */
export const MAX_CONVERSATIONS = 20;
/** Most entries kept per conversation; the oldest are dropped. */
export const MAX_ENTRIES = 60;
/** Longest title, in characters. */
export const MAX_TITLE = 80;

/** A plan as it went: what was agreed, how far it came and what it used. */
export interface PlanRecord {
  title: string;
  steps: (PlanStep & { tokens: number })[];
  /** The step that runs now, from 0. Those before it are done. */
  at: number;
  started: boolean;
  /** Tokens used before the plan was started. */
  planning: number;
  used: Spent;
  model?: { name: string; billing: Billing; currency: string };
  estimate?: Estimate;
  limit?: Limit;
  /** How it ended. `waiting`: somebody still has to approve a change. */
  outcome?: 'done' | 'waiting' | 'stopped';
}

export type StoredEntry =
  /** `aside`: a wish about the plan, inside a request that was already running. */
  | { kind: 'me'; text: string; aside?: boolean; reaction?: string }
  | { kind: 'agent'; reply: AgentReply; reaction?: string }
  | { kind: 'answers'; answers: Answer[] }
  | { kind: 'plan'; record: PlanRecord }
  | { kind: 'proposal'; changeSet: string }
  | { kind: 'problem'; text: string; code?: string };

export interface Conversation {
  id: string;
  /** The signed-in person who held it. A browser profile may be shared, so nobody else sees it. */
  ownerId: string;
  /** The agent the conversation was held with, so reopening it selects that agent again. */
  agentId: string;
  title: string;
  /** Held with the agent service, which remembers it under `id`. */
  service?: boolean;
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

const isNum = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v);
const isSpent = (v: unknown): v is Spent => isObj(v) && isNum(v.tokens) && (v.cost === null || isNum(v.cost));
const isRange = (v: unknown): boolean => Array.isArray(v) && v.length === 2 && v.every(isNum);

function validPlan(v: unknown): PlanRecord | null {
  if (!isObj(v) || typeof v.title !== 'string' || !isNum(v.at) || !isNum(v.planning) || !isSpent(v.used)) return null;
  // A plan that was never started was only an offer.
  if (v.started !== true || !Array.isArray(v.steps) || v.steps.length === 0) return null;
  if (!v.steps.every((s) => isObj(s) && typeof s.title === 'string' && typeof s.detail === 'string' && isNum(s.tokens))) return null;
  const { estimate, model, limit, outcome, ...plan } = v as unknown as PlanRecord;
  const known = isObj(estimate) && isRange(estimate.tokens) && (estimate.cost === null || isRange(estimate.cost));
  return {
    ...plan,
    ...(known ? { estimate } : {}),
    ...(isObj(model) && typeof model.name === 'string' && typeof model.currency === 'string' ? { model } : {}),
    ...(isObj(limit) && isNum(limit.value) ? { limit } : {}),
    // The page was closed while it ran, and with it the work.
    outcome: outcome === 'done' || outcome === 'waiting' ? outcome : 'stopped'
  };
}

function validEntry(v: unknown): StoredEntry | null {
  if (!isObj(v)) return null;
  const reaction = isReaction(v.reaction) ? { reaction: v.reaction } : {};
  if (v.kind === 'me' && typeof v.text === 'string') {
    return { kind: 'me', text: v.text, ...(v.aside === true ? { aside: true } : {}), ...reaction };
  }
  if (v.kind === 'answers' && Array.isArray(v.answers)) {
    const answers = v.answers.filter(isObj).filter((a) => typeof a.question === 'string' && typeof a.answer === 'string');
    return { kind: 'answers', answers: answers as unknown as Answer[] };
  }
  if (v.kind === 'plan') {
    const record = validPlan(v.record);
    return record && { kind: 'plan', record };
  }
  if (v.kind === 'proposal' && typeof v.changeSet === 'string') return { kind: 'proposal', changeSet: v.changeSet };
  if (v.kind === 'problem' && typeof v.text === 'string') {
    return { kind: 'problem', text: v.text, ...(typeof v.code === 'string' ? { code: v.code } : {}) };
  }
  if (v.kind === 'agent' && isObj(v.reply) && typeof v.reply.text === 'string') {
    const reply = v.reply as unknown as AgentReply;
    return { kind: 'agent', reply: { ...reply, actions: Array.isArray(reply.actions) ? reply.actions : [] }, ...reaction };
  }
  return null;
}

function validConversation(v: unknown): Conversation | null {
  if (!isObj(v)) return null;
  if (typeof v.id !== 'string' || typeof v.agentId !== 'string' || typeof v.title !== 'string') return null;
  if (typeof v.ownerId !== 'string' || typeof v.updatedAt !== 'string' || !Array.isArray(v.entries)) return null;
  const entries = v.entries.map(validEntry).filter((e): e is StoredEntry => e !== null);
  return { id: v.id, ownerId: v.ownerId, agentId: v.agentId, title: v.title, updatedAt: v.updatedAt, ...(v.service === true ? { service: true } : {}), entries };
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

/** A new conversation id: a version 4 UUID. `randomUUID` is missing on pages without HTTPS. */
export function newConversationId(): string {
  if (typeof crypto.randomUUID === 'function') return crypto.randomUUID();
  const b = crypto.getRandomValues(new Uint8Array(16));
  b[6] = (b[6] & 0x0f) | 0x40;
  b[8] = (b[8] & 0x3f) | 0x80;
  return [...b].map((x, i) => ([4, 6, 8, 10].includes(i) ? '-' : '') + x.toString(16).padStart(2, '0')).join('');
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

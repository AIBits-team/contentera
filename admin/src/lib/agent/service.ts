/**
 * The Contentera agent: an agent that runs in a service of its own, behind this server (`/agent/service`).
 * It remembers the conversation, chooses its tools and counts its own tokens; this runner only sends what the
 * person says and shows what comes back, in the same questions, plan and approval cards as `McpHttpRunner`.
 */
import { eventData, sessionFetch } from '../api/events';
import type { FetchLike } from '../api/client';
import { isReaction, parsePlan, parseQuestions } from './dialogue';
import { McpError } from './mcp';
import { changeSetRef, type AgentReply, type AgentRunner, type AgentUi, type RunnerContext, type ToolTrace } from './runner';

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
const text = (v: unknown): string => (typeof v === 'string' ? v : '');
const number = (v: unknown): number => (typeof v === 'number' && Number.isFinite(v) ? v : 0);

/** Longest note or answer the service reads. */
const MAX_NOTE = 4000;
/** After a stop the service finishes the call it is in. Until then it answers "busy". */
const BUSY_TRIES = 40;
const BUSY_WAIT_MS = 1000;

/** Whether an administrator has connected the service to this server. A server from before it says 404. */
export async function serviceAvailable(signal: AbortSignal): Promise<boolean> {
  const res = await sessionFetch('/agent/service', { signal });
  if (!res.ok) return false;
  const body: unknown = await res.json();
  return isObj(body) && isObj(body.data) && body.data.available === true;
}

export interface ServiceOptions {
  /** This server, without a slash at the end. */
  baseUrl: string;
  /** The agent token. The server hands it to the service, which acts with it. */
  token: string;
  /** The conversation, a UUID. The service remembers it under this name. */
  thread: string;
  fetch?: FetchLike;
  busyWaitMs?: number;
}

type Input = { message: string } | { continue: true } | { wait: string; answer: unknown };

const refused = async (res: Response): Promise<{ code: string; error: McpError }> => {
  const body: unknown = await res.json().catch(() => null);
  const error = isObj(body) && isObj(body.error) ? body.error : {};
  return { code: text(error.code), error: new McpError(text(error.message) || `The agent did not answer (HTTP ${res.status}).`, res.status) };
};

export class ServiceRunner implements AgentRunner {
  readonly name = 'Contentera agent';
  readonly description = 'The agent service connected to this server.';
  readonly #options: ServiceOptions;

  constructor(options: ServiceOptions) {
    this.#options = options;
  }

  async run(message: string, { ui, signal, onText }: RunnerContext): Promise<AgentReply> {
    if (!ui) throw new Error('The Contentera agent needs a person to talk to.');
    const actions: ToolTrace[] = [];
    let input: Input = { message };
    for (;;) {
      await ui.ready();
      const pause = ui.pause;
      const connection = new AbortController();
      const response = await this.#send(input, signal ? AbortSignal.any([signal, connection.signal]) : connection.signal);
      const end = await this.#follow(response, ui, actions, pause, onText);
      connection.abort();
      if (end === 'paused') {
        input = { continue: true };
      } else if (end.type === 'done') {
        const changeSet = isObj(end.change_set) ? changeSetRef(end.change_set) : undefined;
        return { text: text(end.text), actions, ...(changeSet && { changeSet }) };
      } else {
        const wait = isObj(end.wait) ? end.wait : {};
        input = { wait: text(wait.id), answer: await answer(wait, ui) };
      }
    }
  }

  /** Not ended by a pause: once the service has the request, `continue` goes on with it. */
  async #send(input: Input, signal: AbortSignal): Promise<Response> {
    const { baseUrl, token, thread, fetch: send = fetch, busyWaitMs = BUSY_WAIT_MS } = this.#options;
    for (let tries = 1; ; tries++) {
      const response = await send(`${baseUrl}/agent/service/threads/${thread}/${'message' in input ? 'messages' : 'resume'}`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${token}` },
        body: JSON.stringify(input),
        signal
      });
      if (response.ok) return response;
      const { code, error } = await refused(response);
      if (code !== 'busy' || tries >= BUSY_TRIES) throw error;
      await new Promise((resolve) => setTimeout(resolve, busyWaitMs));
      signal.throwIfAborted();
    }
  }

  /** Shows the events up to the one that ends the stream, or up to a pause. The caller then closes the connection, which stops the service. */
  async #follow(
    response: Response, ui: AgentUi, actions: ToolTrace[], pause: AbortSignal, onText?: (delta: string) => void
  ): Promise<Record<string, unknown> | 'paused'> {
    const events = eventData(response);
    const paused = new Promise<'paused'>((resolve) => {
      if (pause.aborted) resolve('paused');
      pause.addEventListener('abort', () => resolve('paused'), { once: true });
    });
    for (;;) {
      const next = events.next();
      const got = await Promise.race([next, paused]);
      if (got === 'paused') {
        next.catch(() => {});
        return got;
      }
      if (got.done) throw new Error('The connection to the agent was lost before it was done. Ask it to go on.');
      const event: unknown = JSON.parse(got.value);
      if (!isObj(event)) continue;
      switch (event.type) {
        case 'text': onText?.(text(event.delta)); break;
        case 'say': ui.say(text(event.text)); break;
        case 'step': ui.step(number(event.step)); break;
        case 'react': if (isReaction(event.emoji)) ui.react(event.emoji); break;
        case 'usage': ui.used({ input: number(event.input), cached: number(event.cached), output: number(event.output) }); break;
        case 'tool':
          actions.push({
            tool: text(event.tool), arguments: isObj(event.arguments) ? event.arguments : {}, ok: event.ok === true, summary: text(event.problem)
          });
          break;
        case 'error': throw new Error(text(event.message) || 'The agent could not finish.');
        case 'waiting':
        case 'done': return event;
      }
    }
  }
}

/** Asks the person what the service waits for. */
async function answer(wait: Record<string, unknown>, ui: AgentUi): Promise<unknown> {
  if (wait.kind === 'questions') {
    const questions = parseQuestions(wait);
    if (questions) return { answers: cut(await ui.ask(questions)) };
  }
  if (wait.kind === 'plan') {
    const plan = parsePlan(isObj(wait.plan) ? wait.plan : {});
    if (plan) {
      const decision = await ui.plan(plan);
      if (decision.start) return { start: true };
      return { start: false, note: decision.note.slice(0, MAX_NOTE), ...(decision.answers && { answers: cut(decision.answers) }) };
    }
  }
  if (wait.kind === 'change_set') {
    const set = changeSetRef(isObj(wait.change_set) ? wait.change_set : {});
    if (set) {
      const decision = await ui.proposed(set);
      return decision.outcome === 'changes' ? { ...decision, note: decision.note.slice(0, MAX_NOTE) } : decision;
    }
  }
  throw new Error('The agent asked for something this version of the admin cannot show.');
}

const cut = (answers: { question: string; answer: string }[]) => answers.map((a) => ({ ...a, answer: a.answer.slice(0, MAX_NOTE) }));

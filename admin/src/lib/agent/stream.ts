import { eventData } from '../api/events';
import { amount } from './models';
import type { ModelTurn, ModelToolCall, TurnUsage } from './runner';

function object(value: unknown): Record<string, unknown> {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) {
    throw new Error('Invalid model response.');
  }
  return value as Record<string, unknown>;
}

const size = (v: unknown): number => (typeof v === 'number' && v >= 0 ? v : 0);

/** Usage as the provider counts it: input from its cache is reported apart. Undefined when it reports none. */
function countedUsage(u: Record<string, unknown>): TurnUsage | undefined {
  const cached = size(u.cache_read_input_tokens);
  const input = size(u.input_tokens) + size(u.cache_creation_input_tokens) + cached;
  const output = size(u.output_tokens);
  return input + output > 0 ? { input, cached, output } : undefined;
}

/** Parse a Messages stream. Never run tool arguments from a partial or interrupted reply. */
export async function readTurn(response: Response, onText?: (text: string) => void): Promise<ModelTurn> {
  let text = '';
  // Some local models encode an initial thinking block as text, split across tokens.
  let prefix = '';
  let starting = true;
  const calls: ModelToolCall[] = [];
  let active: { index: unknown; call: ModelToolCall; json: string } | undefined;
  // Kept exactly as they arrive: the provider needs them back with the results of this turn's tools.
  const thinking: Record<string, unknown>[] = [];
  let thought: { index: unknown; block: Record<string, unknown> } | undefined;
  let usage: TurnUsage | undefined;
  /** Counts are running totals, so the last one seen of each kind stands. */
  const counted: Record<string, unknown> = {};
  for await (const frame of eventData(response)) {
    const event = object(JSON.parse(frame));
    switch (event.type) {
      case 'message_start':
        Object.assign(counted, object(event.message ?? {}).usage);
        break;
      case 'content_block_start': {
        const block = object(event.content_block);
        if (block.type === 'tool_use') {
          if (active || typeof block.id !== 'string' || typeof block.name !== 'string') throw new Error('Invalid tool call.');
          active = { index: event.index, call: { id: block.id, name: block.name, arguments: object(block.input) }, json: '' };
        }
        if (block.type === 'thinking' || block.type === 'redacted_thinking') {
          thought = { index: event.index, block: { ...block } };
          thinking.push(thought.block);
        }
        break;
      }
      case 'content_block_delta': {
        const delta = object(event.delta);
        if (thought && thought.index === event.index) {
          const { block } = thought;
          if (delta.type === 'thinking_delta') block.thinking = String(block.thinking ?? '') + String(delta.thinking ?? '');
          if (delta.type === 'signature_delta') block.signature = String(block.signature ?? '') + String(delta.signature ?? '');
        }
        if (delta.type === 'text_delta' && typeof delta.text === 'string') {
          let chunk = delta.text;
          if (starting) {
            prefix += chunk;
            const candidate = prefix.trimStart();
            if ('<think>'.startsWith(candidate)) break;
            if (candidate.startsWith('<think>')) {
              const end = candidate.indexOf('</think>');
              if (end < 0) break;
              chunk = candidate.slice(end + '</think>'.length).trimStart();
            } else chunk = prefix;
            starting = false;
            prefix = '';
          }
          text += chunk;
          if (chunk) onText?.(chunk);
        }
        if (delta.type === 'input_json_delta') {
          if (!active || active.index !== event.index || typeof delta.partial_json !== 'string') throw new Error('Invalid tool input.');
          active.json += delta.partial_json;
        }
        break;
      }
      case 'content_block_stop':
        if (active && active.index === event.index) {
          if (active.json) active.call.arguments = object(JSON.parse(active.json));
          calls.push(active.call);
          active = undefined;
        }
        break;
      case 'message_delta': {
        Object.assign(counted, event.usage);
        const reason = object(event.delta).stop_reason;
        if (reason === 'max_tokens') throw new Error('Reply too long. Try a narrower request.');
        if (reason === 'refusal') throw new Error('The model declined this request. Try to word it differently, or choose another model.');
        break;
      }
      // Contentera's own count, sent just before the end. Its cost is what limits and reports use.
      case 'contentera_usage':
        usage = {
          input: size(event.input_tokens),
          cached: size(event.cached_input_tokens),
          output: size(event.output_tokens),
          cost: amount(event.cost)
        };
        break;
      case 'message_stop':
        if (active) throw new Error('Incomplete tool input.');
        if (!text.trim() && !calls.length) throw new Error('The model returned an empty reply.');
        return { text, toolCalls: calls, thinking, usage: usage ?? countedUsage(counted) };
      case 'error':
        throw new Error('The model could not finish this reply. Check Reviews before retrying.');
    }
  }
  throw new Error('Stream interrupted. Check Reviews before retrying.');
}

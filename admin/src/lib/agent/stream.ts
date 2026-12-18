import { eventData } from '../api/events';
import type { ModelTurn, ModelToolCall } from './runner';

function object(value: unknown): Record<string, unknown> {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) {
    throw new Error('Invalid model response.');
  }
  return value as Record<string, unknown>;
}

/** Parse a Messages stream. Never run tool arguments from a partial or interrupted reply. */
export async function readTurn(response: Response, onText?: (text: string) => void): Promise<ModelTurn> {
  let text = '';
  // Some local models encode an initial thinking block as text, split across tokens.
  let prefix = '';
  let starting = true;
  const calls: ModelToolCall[] = [];
  let active: { index: unknown; call: ModelToolCall; json: string } | undefined;
  for await (const frame of eventData(response)) {
    const event = object(JSON.parse(frame));
    switch (event.type) {
      case 'content_block_start': {
        const block = object(event.content_block);
        if (block.type === 'tool_use') {
          if (active || typeof block.id !== 'string' || typeof block.name !== 'string') throw new Error('Invalid tool call.');
          active = { index: event.index, call: { id: block.id, name: block.name, arguments: object(block.input) }, json: '' };
        }
        break;
      }
      case 'content_block_delta': {
        const delta = object(event.delta);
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
      case 'message_delta':
        if (object(event.delta).stop_reason === 'max_tokens') throw new Error('Reply too long. Try a narrower request.');
        break;
      case 'message_stop':
        if (active) throw new Error('Incomplete tool input.');
        if (!text.trim() && !calls.length) throw new Error('The model returned an empty reply.');
        return { text, toolCalls: calls };
      case 'error':
        throw new Error('The model could not finish this reply. Check Change sets before retrying.');
    }
  }
  throw new Error('Stream interrupted. Check Change sets before retrying.');
}

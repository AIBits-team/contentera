import { sessionFetch } from '../api/events';
import { readTurn } from './stream';
import type { ModelAdapter, ModelMessage } from './runner';

export async function availableModel(signal: AbortSignal): Promise<string | null> {
  const res = await sessionFetch('/agent/model', { signal });
  if (!res.ok) return null;
  const { model } = await res.json();
  return typeof model === 'string' ? model : null;
}

// Parallel tool results belong to a single user turn, immediately after their tool_use blocks.
export function conversation(history: ModelMessage[]) {
  const messages: { role: string; content: object[] }[] = [];
  for (const msg of history) {
    const last = messages.at(-1);
    if (msg.role === 'tool') {
      const block = { type: 'tool_result', tool_use_id: msg.toolCallId, content: JSON.stringify(msg.result) };
      if (last?.role === 'user') last.content.push(block);
      else messages.push({ role: 'user', content: [block] });
    } else {
      const content: object[] = msg.role === 'assistant' ? [...(msg.thinking ?? [])] : [];
      if (msg.text) content.push({ type: 'text', text: msg.text });
      if (msg.role === 'assistant') {
        for (const call of msg.toolCalls ?? []) {
          content.push({ type: 'tool_use', id: call.id, name: call.name, input: call.arguments });
        }
      }
      messages.push({ role: msg.role, content });
    }
  }
  return messages;
}

/** What went wrong before the model answered. The server words these for people. */
async function refusal(res: Response): Promise<Error> {
  const body: unknown = await res.json().catch(() => null);
  const error = (body as { error?: { code?: unknown; message?: unknown } } | null)?.error;
  const known = typeof error?.code === 'string' && error.code.startsWith('ai_') && typeof error.message === 'string';
  return new Error(known ? String(error.message) : 'The AI model is not available. Check your access and its connection.');
}

/** A model of the server's list by its id; without one the server's default answers. */
export function serverModel(id = ''): ModelAdapter {
  return {
    async complete({ system, messages, tools, signal, onText }) {
      const res = await sessionFetch('/agent/model', {
        method: 'POST', signal,
        headers: { 'Content-Type': 'application/json', Accept: 'text/event-stream' },
        body: JSON.stringify({
          ...(id ? { model: id } : {}),
          system, messages: conversation(messages),
          tools: tools.map(tool => ({
            name: tool.name, description: tool.description ?? '',
            input_schema: tool.inputSchema ?? { type: 'object', properties: {} }
          }))
        })
      });
      if (!res.ok) throw await refusal(res);
      return readTurn(res, onText);
    }
  };
}

export const localModel = serverModel();

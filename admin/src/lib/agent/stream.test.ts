import { expect, it, vi } from 'vitest';
import { conversation } from './local';
import { readTurn } from './stream';
import { McpHttpRunner, type ModelAdapter } from './runner';
import { McpClient } from './mcp';

function stream(...frames: unknown[]) {
  const bytes = new TextEncoder().encode(': keep-alive\r\n\r\n' + frames.map(f => 'data: ' + JSON.stringify(f) + '\r\n\r\n').join(''));
  return new Response(new ReadableStream({
    start(c) {
      for (const byte of bytes) c.enqueue(Uint8Array.of(byte));
      c.close();
    }
  }), { headers: { 'Content-Type': 'text/event-stream' } });
}

const start = { type: 'content_block_start', index: 1, content_block: { type: 'tool_use', id: 't', name: 'describe_collection', input: {} } };
const arg = (partial_json: string) => ({ type: 'content_block_delta', index: 1, delta: { type: 'input_json_delta', partial_json } });
const end = { type: 'message_stop' };

it('streams split UTF-8 text and assembles complete tool arguments', async () => {
  const onText = vi.fn();
  const turn = await readTurn(stream(
    { type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text: 'Chào' } },
    start, arg('{"collection":'), arg('"posts"}'), { type: 'content_block_stop', index: 1 }, end
  ), onText);
  expect(onText).toHaveBeenCalledWith('Chào');
  expect(turn.toolCalls).toEqual([{ id: 't', name: 'describe_collection', arguments: { collection: 'posts' } }]);
});

it('rejects truncated and failed turns before dispatch', async () => {
  await expect(readTurn(stream(start, arg('{')))).rejects.toThrow('interrupted');
  await expect(readTurn(stream(start, end))).rejects.toThrow('Incomplete');
  await expect(readTurn(stream({ type: 'error' }))).rejects.toThrow('finish');
});

function setup(complete: ModelAdapter['complete']) {
  const mcp = new McpClient({ url: '/mcp', token: 'test' });
  vi.spyOn(mcp, 'listTools').mockResolvedValue([{ name: 'describe_collection' }]);
  vi.spyOn(mcp, 'callTool').mockResolvedValue({ ok: true, value: { field: 'title' } });
  return { mcp, runner: new McpHttpRunner({ model: { complete } }) };
}

it('feeds MCP results back to the model and resets conversation history', async () => {
  const seen: number[] = [];
  const { mcp, runner } = setup(async ({ messages }) => {
    seen.push(messages.length);
    if (seen.length === 1) return { toolCalls: [{ id: 'id', name: 'describe_collection', arguments: { collection: 'posts' } }] };
    if (seen.length === 2) expect(messages.at(-1)).toMatchObject({ role: 'tool', result: { field: 'title' } });
    return { text: 'Title' };
  });
  await runner.run('Inspect posts', { mcp });
  await runner.run('And?', { mcp });
  runner.reset();
  await runner.run('Hello', { mcp });
  expect(seen).toEqual([1, 3, 3, 1]);
});

it('prevents new calls after cancellation or a fabricated tool name', async () => {
  const { runner, mcp } = setup(async () => ({ toolCalls: [{ id: 'bad', name: 'unlisted', arguments: {} }] }));
  await expect(runner.run('test', { mcp })).rejects.toThrow('does not offer');
  await expect(runner.run('test', { mcp, signal: AbortSignal.abort() })).rejects.toThrow();
  expect(mcp.callTool).not.toHaveBeenCalled();
});

it('keeps a split local thinking block out of both the stream and history', async () => {
  const frames = ['<thi', 'nk>internal', '</thi', 'nk>Answer'].map(text => ({
    type: 'content_block_delta', delta: { type: 'text_delta', text }
  }));
  const sink = vi.fn();
  expect((await readTurn(stream(...frames, end), sink)).text).toBe('Answer');
  expect(sink.mock.calls).toEqual([['Answer']]);
});

it('reads the use, and lets the count of the server win', async () => {
  const text = { type: 'content_block_delta', index: 0, delta: { type: 'text_delta', text: 'Hi' } };
  const counted = [
    { type: 'message_start', message: { usage: { input_tokens: 100, cache_read_input_tokens: 40, cache_creation_input_tokens: 10, output_tokens: 1 } } },
    text, { type: 'message_delta', delta: { stop_reason: 'end_turn' }, usage: { output_tokens: 7 } }
  ];
  expect((await readTurn(stream(...counted, end))).usage).toEqual({ input: 150, cached: 40, output: 7 });
  const own = { type: 'contentera_usage', model: 'm', input_tokens: 151, cached_input_tokens: 40, output_tokens: 8, cost: '0.0125' };
  expect((await readTurn(stream(...counted, own, end))).usage).toEqual({ input: 151, cached: 40, output: 8, cost: 0.0125 });
  expect((await readTurn(stream(...counted, { ...own, cost: null }, end))).usage?.cost).toBeNull();
  expect((await readTurn(stream(text, end))).usage).toBeUndefined();
});

it('hands reasoning back first and unchanged, and never shows it', async () => {
  const sink = vi.fn();
  const turn = await readTurn(stream(
    { type: 'content_block_start', index: 0, content_block: { type: 'thinking', thinking: '', signature: '' } },
    { type: 'content_block_delta', index: 0, delta: { type: 'thinking_delta', thinking: 'Let me ' } },
    { type: 'content_block_delta', index: 0, delta: { type: 'thinking_delta', thinking: 'see' } },
    { type: 'content_block_delta', index: 0, delta: { type: 'signature_delta', signature: 'abc' } },
    { type: 'content_block_stop', index: 0 },
    { type: 'content_block_start', index: 2, content_block: { type: 'redacted_thinking', data: 'xyz' } },
    start, arg('{}'), { type: 'content_block_stop', index: 1 }, end
  ), sink);
  expect(sink).not.toHaveBeenCalled();
  expect(conversation([{ role: 'assistant', ...turn }])[0].content).toEqual([
    { type: 'thinking', thinking: 'Let me see', signature: 'abc' },
    { type: 'redacted_thinking', data: 'xyz' },
    { type: 'tool_use', id: 't', name: 'describe_collection', input: {} }
  ]);
});

it('says when the model declined', async () => {
  await expect(readTurn(stream({ type: 'message_delta', delta: { stop_reason: 'refusal' } }, end))).rejects.toThrow('declined');
});

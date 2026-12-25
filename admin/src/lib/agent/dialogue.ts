/**
 * What the assistant can do in the chat itself: ask questions, show a plan, say which step it is on and
 * react to a message. The model reaches these as tools, but they never leave the browser: they change
 * the screen, not the CMS. What a model sends is checked here before anything is shown.
 */
import type { McpTool } from './mcp';

export const MAX_QUESTIONS = 3;
export const MAX_OPTIONS = 6;
export const MAX_STEPS = 10;

/** The only emoji either side can react with. */
export const REACTIONS = [
  { emoji: '👍', name: 'Thumbs up' },
  { emoji: '❤️', name: 'Heart' },
  { emoji: '🎉', name: 'Celebrate' },
  { emoji: '😄', name: 'Smile' },
  { emoji: '🤔', name: 'Not sure' },
  { emoji: '👎', name: 'Thumbs down' }
] as const;

export const isReaction = (v: unknown): v is string => REACTIONS.some((r) => r.emoji === v);
export const reactionName = (emoji: string): string => REACTIONS.find((r) => r.emoji === emoji)?.name ?? '';

export interface Question {
  question: string;
  help: string;
  multiple: boolean;
  /** `website`: a design to look at, as a website document whose first page is shown. Only the agent service sends it. */
  options: { label: string; help: string; website?: unknown }[];
}

export interface Answer {
  question: string;
  /** What the person chose or wrote. Empty: the assistant decides. */
  answer: string;
}

export type StepSize = 'small' | 'medium' | 'large';

export interface PlanStep {
  title: string;
  detail: string;
  size: StepSize;
  /** The person has to approve here before the work goes on. */
  approval: boolean;
}

export interface Plan {
  title: string;
  steps: PlanStep[];
}

const text = { type: 'string' };

export const CHAT_TOOLS: McpTool[] = [
  {
    name: 'ask_questions',
    description:
      'Ask the person up to 3 short questions when their request leaves a choice open that changes the result. Give 2 to 6 options each; they can also answer in their own words. Ask everything at once and never ask what you can read with a tool. An empty answer means: you decide.',
    inputSchema: {
      type: 'object',
      properties: {
        questions: {
          type: 'array',
          minItems: 1,
          maxItems: MAX_QUESTIONS,
          items: {
            type: 'object',
            properties: {
              question: text,
              help: text,
              multiple: { type: 'boolean', description: 'More than one option may be chosen.' },
              options: {
                type: 'array',
                minItems: 2,
                maxItems: MAX_OPTIONS,
                items: { type: 'object', properties: { label: text, help: text }, required: ['label'] }
              }
            },
            required: ['question', 'options']
          }
        }
      },
      required: ['questions']
    }
  },
  {
    name: 'show_plan',
    description:
      'Show your plan before you change anything, and wait until the person starts it. Use plain words, no tool names. Mark a step with needs_approval where a person has to approve a proposed change. size is how much you will read and write in that step.',
    inputSchema: {
      type: 'object',
      properties: {
        title: text,
        steps: {
          type: 'array',
          minItems: 1,
          maxItems: MAX_STEPS,
          items: {
            type: 'object',
            properties: {
              title: text,
              detail: text,
              size: { type: 'string', enum: ['small', 'medium', 'large'] },
              needs_approval: { type: 'boolean' }
            },
            required: ['title', 'size']
          }
        }
      },
      required: ['title', 'steps']
    }
  },
  {
    name: 'start_step',
    description:
      'Say which step of the plan you begin now, counted from 1. Call it together with the first tool call of that step. Steps before it are shown as done.',
    inputSchema: { type: 'object', properties: { step: { type: 'integer', minimum: 1 } }, required: ['step'] }
  },
  {
    name: 'react',
    description: "React to the person's last message with one emoji. Only when it fits, at most once for each message.",
    inputSchema: {
      type: 'object',
      properties: { emoji: { type: 'string', enum: REACTIONS.map((r) => r.emoji) } },
      required: ['emoji']
    }
  }
];

export const isChatTool = (name: string): boolean => CHAT_TOOLS.some((t) => t.name === name);

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
const line = (v: unknown, max: number): string => (typeof v === 'string' ? v.trim().slice(0, max) : '');

/** The questions in a tool call, or null when the model has to correct them. */
export function parseQuestions(args: Record<string, unknown>): Question[] | null {
  if (!Array.isArray(args.questions) || args.questions.length < 1 || args.questions.length > MAX_QUESTIONS) return null;
  const questions = args.questions.filter(isObj).map((q) => ({
    question: line(q.question, 200),
    help: line(q.help, 300),
    multiple: q.multiple === true,
    options: (Array.isArray(q.options) ? q.options.filter(isObj) : [])
      .map((o) => ({ label: line(o.label, 120), help: line(o.help, 200), ...(isObj(o.website) && { website: o.website }) }))
      .filter((o) => o.label)
      .slice(0, MAX_OPTIONS)
  }));
  return questions.length === args.questions.length && questions.every((q) => q.question && q.options.length > 1)
    ? questions
    : null;
}

export function parsePlan(args: Record<string, unknown>): Plan | null {
  const title = line(args.title, 120);
  if (!title || !Array.isArray(args.steps) || args.steps.length < 1 || args.steps.length > MAX_STEPS) return null;
  const steps = args.steps.filter(isObj).map((s): PlanStep => ({
    title: line(s.title, 160),
    detail: line(s.detail, 300),
    size: s.size === 'medium' || s.size === 'large' ? s.size : 'small',
    approval: s.needs_approval === true
  }));
  return steps.length === args.steps.length && steps.every((s) => s.title) ? { title, steps } : null;
}

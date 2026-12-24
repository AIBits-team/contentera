/**
 * How many tokens a plan may still need, before it runs.
 *
 * A model reads the whole conversation again on every turn, so the cost grows with the number of turns
 * and with what each turn adds. Nobody knows those in advance: the low end is a plan that goes straight
 * through, the high end one where the assistant looks things up and corrects itself.
 */
import type { PlanStep, StepSize } from './dialogue';
import { requestCost, type ModelOption, type Tokens } from './models';

interface Course {
  /** Requests for each step. */
  turns: number;
  /** Tokens a tool result adds to the conversation. */
  result: number;
  /** Tokens the model writes in a step. */
  output: Record<StepSize, number>;
}

const LOW: Course = { turns: 1, result: 200, output: { small: 100, medium: 300, large: 1500 } };
const HIGH: Course = { turns: 2, result: 1500, output: { small: 800, medium: 2500, large: 8000 } };
/** The closing message. */
const CLOSING = 250;

/** The requests a course of the plan takes, when the conversation already holds `context` tokens. */
export function requests(steps: PlanStep[], context: number, course: Course): Tokens[] {
  const list: Tokens[] = [];
  let input = context;
  for (const step of steps) {
    if (step.approval) continue;
    const output = Math.round(course.output[step.size] / course.turns);
    for (let turn = 0; turn < course.turns; turn++) {
      list.push({ input, cached: 0, output });
      input += output + course.result;
    }
  }
  return [...list, { input, cached: 0, output: CLOSING }];
}

export interface Estimate {
  tokens: [number, number];
  /** Null when the model has no price for each token, or an unknown one. */
  cost: [number, number] | null;
}

export interface Spent {
  tokens: number;
  /** Null when a part of it has no known price. */
  cost: number | null;
}

/** The whole request: what was used so far and what the rest of the plan may take with this model. */
export function estimatePlan(steps: PlanStep[], context: number, spent: Spent, model: Pick<ModelOption, 'billing' | 'price'>): Estimate {
  const courses = [LOW, HIGH].map((course) => requests(steps, context, course));
  const tokens = courses.map((list) => spent.tokens + list.reduce((sum, r) => sum + r.input + r.output, 0));
  const { price } = model;
  const cost =
    price && spent.cost !== null
      ? courses.map((list) => spent.cost! + list.reduce((sum, r) => sum + requestCost(price, r), 0))
      : null;
  return { tokens: [tokens[0], tokens[1]], cost: cost && [cost[0], cost[1]] };
}

/** Tokens in a text, roughly: about four Latin letters each, fewer for other scripts. */
export function textTokens(text: string): number {
  const other = text.match(/[^\u0020-\u007e\s]/g)?.length ?? 0;
  return Math.ceil((text.length - other) / 4 + other / 1.5);
}

export type Limit = { kind: 'money' | 'tokens'; value: number };

/** The most a plan should use before the person is asked: the high end of the estimate. */
export function limitFor(estimate: Estimate): Limit {
  return estimate.cost
    ? { kind: 'money', value: Math.max(0.01, Math.ceil(estimate.cost[1] * 100) / 100) }
    : { kind: 'tokens', value: Math.ceil(estimate.tokens[1] / 1000) * 1000 };
}

export const over = (limit: Limit, spent: Spent): boolean =>
  limit.kind === 'money' ? (spent.cost ?? 0) >= limit.value : spent.tokens >= limit.value;

/** Half of the first limit more, from what is spent now. */
export function raise(limit: Limit, spent: Spent): Limit {
  const used = limit.kind === 'money' ? (spent.cost ?? 0) : spent.tokens;
  const more = limit.value / 2;
  const next = Math.max(used, limit.value) + more;
  return limit.kind === 'money'
    ? { kind: 'money', value: Math.ceil(next * 100) / 100 }
    : { kind: 'tokens', value: Math.ceil(next / 1000) * 1000 };
}

/**
 * One conversation on the Assistant screen: what was said, and what the assistant is waiting for.
 * The runner drives it through `AgentUi`; the screen only shows this state and answers for the person.
 */
import type { ChangeSet } from '../api/types';
import type { McpClient } from './mcp';
import { reactionName, type Answer, type Plan, type Question } from './dialogue';
import { estimatePlan, limitFor, over, raise, type Estimate, type Limit, type Spent } from './estimate';
import { MAX_ENTRIES, type PlanRecord, type StoredEntry } from './history';
import { requestCost, type ModelOption } from './models';
import type { AgentReply, AgentRunner, AgentUi, Decision, ModelAdapter, PlanDecision, TurnUsage } from './runner';

export type Phase = 'idle' | 'thinking' | 'questions' | 'plan' | 'working' | 'approval' | 'paused';
export type Mood = 'rest' | 'listening' | 'thinking' | 'working' | 'waiting' | 'done' | 'stuck';
export type Entry = StoredEntry & { id: number };

/** What the person picked for one question; `own` is their own wording. */
export interface Pick {
  options: number[];
  own: string;
  skipped: boolean;
}

export interface Quiz {
  questions: Question[];
  picks: Pick[];
  at: number;
}

export type WatchedSet = { set: ChangeSet } | { failed: string };

export interface ChatRun {
  runner: AgentRunner;
  mcp: McpClient;
  model: ModelOption | null;
  adapter: (option: ModelOption) => ModelAdapter;
}

export interface ChatHost {
  /** Reads a change set again and returns it, or null when it cannot be seen. */
  watch(id: string): Promise<ChangeSet | null>;
  /** Tokens to count against the agent's own daily budget. */
  report(tokens: number): void;
  /** Something was added that is worth keeping. */
  added(): void;
  /** Show what is new. `follow`: only text was added, so do not pull back someone who reads further up. */
  moved(follow?: boolean): void;
}

const EMPTY = { tokens: 0, cost: 0 as number | null };

export function answerOf(question: Question, pick: Pick): Answer {
  const chosen = pick.skipped ? [] : [...pick.options].sort((a, b) => a - b).map((i) => question.options[i].label);
  return { question: question.question, answer: [...chosen, pick.skipped ? '' : pick.own.trim()].filter(Boolean).join(', ') };
}

/** The mood a conversation rests in, from its newest entry. */
export function restingMood(entries: StoredEntry[]): Mood {
  const last = entries.at(-1);
  if (!last) return 'listening';
  if (last.kind === 'problem') return 'stuck';
  const plan = entries.findLast((e) => e.kind === 'plan');
  const since = entries.findLastIndex((e) => e.kind === 'me');
  if (plan && entries.indexOf(plan) > since && plan.record.outcome) {
    return { done: 'done', waiting: 'waiting', stopped: 'stuck' }[plan.record.outcome] as Mood;
  }
  return 'rest';
}

export class Chat {
  entries = $state<Entry[]>([]);
  phase = $state<Phase>('idle');
  /** The reply that is being written. */
  partial = $state('');
  quiz = $state<Quiz | null>(null);
  /** The change set the person has to decide on now. */
  deciding = $state<string | null>(null);
  /** Why the work is paused. */
  paused = $state<'stop' | 'limit' | null>(null);
  /** The model of the current request; the person may choose another one with the plan. */
  model = $state<ModelOption | null>(null);
  /** Used by the request that runs now, or ran last. */
  run = $state<Spent>({ ...EMPTY });
  /** Used by the whole conversation. */
  total = $state<Spent>({ ...EMPTY });
  /** Size of the conversation the model read last, for the next estimate. */
  context = $state(0);

  readonly busy = $derived(this.phase !== 'idle');
  /** The plan the newest request made, if any. */
  readonly plan = $derived.by((): PlanRecord | null => {
    const since = this.entries.findLastIndex((e) => e.kind === 'me' && !e.aside);
    const entry = this.entries.findLast((e, i) => i > since && e.kind === 'plan');
    return entry?.kind === 'plan' ? entry.record : null;
  });
  readonly mood = $derived.by((): Mood => {
    switch (this.phase) {
      case 'idle': return restingMood(this.entries);
      case 'thinking': return 'thinking';
      case 'questions': return 'listening';
      case 'plan': return 'rest';
      case 'working': return 'working';
      case 'approval': return 'waiting';
      case 'paused': return 'stuck';
    }
  });

  #host: ChatHost;
  #nextId = 0;
  #active: AbortController | null = null;
  #turn = new AbortController();
  #limit: Limit | null = null;
  #quizDone: ((answers: Answer[]) => void) | null = null;
  #planDone: ((decision: PlanDecision) => void) | null = null;
  #decided: ((decision: Decision) => void) | null = null;
  #resume: (() => void) | null = null;
  /** The questions of this request, to go back to from the plan. */
  #answered: Quiz | null = null;
  #adapter: ChatRun['adapter'] | null = null;

  constructor(host: ChatHost) {
    this.#host = host;
  }

  /** Forget everything, or show an earlier conversation. */
  reset(entries: StoredEntry[] = []) {
    const active = this.#active;
    this.#active = null;
    active?.abort();
    this.entries = entries.map((e) => ({ ...e, id: this.#nextId++ }));
    this.partial = '';
    this.run = { ...EMPTY };
    this.total = { ...EMPTY };
    this.context = 0;
    this.#answered = null;
    this.#settle('idle');
  }

  #add(entry: StoredEntry) {
    this.entries.push({ ...entry, id: this.#nextId++ } as Entry);
    this.#host.added();
    this.#host.moved();
  }

  #settle(phase: Phase) {
    this.phase = phase;
    if (phase !== 'questions') this.quiz = null;
    if (phase !== 'approval') this.deciding = null;
    if (phase !== 'paused') this.paused = null;
  }

  /** Waits for the person. Ending the conversation ends the wait. */
  #wait<T>(open: (resolve: (value: T) => void) => void): Promise<T> {
    const signal = this.#active!.signal;
    this.#host.moved();
    return new Promise<T>((resolve, reject) => {
      signal.throwIfAborted();
      const stop = () => reject(signal.reason);
      signal.addEventListener('abort', stop, { once: true });
      open((value) => {
        signal.removeEventListener('abort', stop);
        resolve(value);
      });
    });
  }

  get #working(): Phase {
    return this.plan?.outcome === undefined && this.plan?.started ? 'working' : 'thinking';
  }

  /* ------------------------------------------------------------------ one request */

  async send(text: string, { runner, mcp, model, adapter }: ChatRun): Promise<{ error?: unknown; reply?: AgentReply }> {
    const active = new AbortController();
    this.#active = active;
    this.#turn = new AbortController();
    this.#limit = null;
    this.#answered = null;
    this.#adapter = adapter;
    this.model = model;
    this.run = { ...EMPTY };
    const reacted = this.#unreadReaction();
    this.#add({ kind: 'me', text });
    this.#settle('thinking');
    try {
      const reply = await runner.run(reacted ? `${text}\n\n(I reacted to your last reply with ${reacted}.)` : text, {
        mcp,
        signal: active.signal,
        model: model ? adapter(model) : undefined,
        ui: this.#ui(),
        onText: (delta) => {
          if (active.signal.aborted) return;
          this.partial += delta;
          this.#host.moved(true);
        }
      });
      active.signal.throwIfAborted();
      this.#close(reply.error ? 'stopped' : 'done');
      this.#add({ kind: 'agent', reply });
      return { reply };
    } catch (error) {
      // Another conversation took over: this one has nothing left to say.
      if (this.#active !== active) return {};
      this.#close('stopped');
      if (!active.signal.aborted) return { error };
      this.#add({ kind: 'problem', code: 'stopped', text: 'Stopped. Check Reviews for any proposal already sent.' });
      return {};
    } finally {
      if (this.#active === active) {
        this.#active = null;
        this.partial = '';
        this.#settle('idle');
      }
    }
  }

  problem(text: string, code?: string) {
    this.#add({ kind: 'problem', text, ...(code ? { code } : {}) });
  }

  /** The person's reaction to the last reply, told to the assistant once with the next message. */
  #unreadReaction(): string {
    const last = this.entries.findLast((e) => e.kind === 'agent');
    return last?.kind === 'agent' && last.reaction ? `${last.reaction} (${reactionName(last.reaction)})` : '';
  }

  #ui(): AgentUi {
    // The runner reads `pause` again for every request, and `this` changes inside an object literal.
    const turn = () => this.#turn.signal;
    return {
      ask: (questions) => {
        this.partial = '';
        this.quiz = { questions, at: 0, picks: questions.map(() => ({ options: [], own: '', skipped: false })) };
        this.phase = 'questions';
        return this.#wait<Answer[]>((resolve) => (this.#quizDone = resolve));
      },
      plan: (plan) => {
        this.partial = '';
        this.#showPlan(plan);
        this.#settle('plan');
        return this.#wait<PlanDecision>((resolve) => (this.#planDone = resolve));
      },
      step: (step) => this.#goTo(step - 1),
      react: (emoji) => {
        const mine = this.entries.findLast((e) => e.kind === 'me' && !e.aside);
        if (mine?.kind === 'me') mine.reaction = emoji;
      },
      proposed: async ({ id }) => {
        this.#add({ kind: 'proposal', changeSet: id });
        const set = await this.#host.watch(id);
        const plan = this.plan;
        if (plan && set?.status === 'proposed') {
          const gate = plan.steps.findIndex((s, i) => s.approval && i >= plan.at);
          if (gate >= 0) this.#goTo(gate);
        }
        if (set?.status === 'applied') return { outcome: 'live' };
        if (set && set.status !== 'proposed') return { outcome: 'refused' };
        // Somebody else has to look at it, which can take days: the assistant does not hold its breath.
        if (!set?.abilities?.approve.allowed) return { outcome: 'waiting' };
        this.#settle('approval');
        this.deciding = id;
        return this.#wait<Decision>((resolve) => (this.#decided = resolve));
      },
      say: (text) => {
        this.partial = '';
        this.#add({ kind: 'agent', reply: { text, actions: [] } });
      },
      used: (usage) => this.#count(usage),
      ready: async () => {
        while (this.#turn.signal.aborted || (this.#limit && over(this.#limit, this.run))) {
          const why = this.#turn.signal.aborted ? 'stop' : 'limit';
          this.partial = '';
          this.#settle('paused');
          this.paused = why;
          await this.#wait<void>((resolve) => (this.#resume = resolve));
        }
        this.#settle(this.#working);
      },
      get pause() {
        return turn();
      }
    };
  }

  #count(usage: TurnUsage | undefined) {
    if (!usage) return;
    const tokens = usage.input + usage.output;
    const model = this.model;
    // Without a word from the server, the price list gives the amount. Models without a price per token cost nothing extra.
    const cost =
      model?.billing !== 'per_token' ? 0 : usage.cost !== undefined ? usage.cost : model.price ? requestCost(model.price, usage) : null;
    const add = (s: Spent): Spent => ({ tokens: s.tokens + tokens, cost: s.cost === null || cost === null ? null : s.cost + cost });
    this.run = add(this.run);
    this.total = add(this.total);
    this.context = usage.input + usage.output;
    const plan = this.plan;
    if (plan?.started) {
      const step = plan.steps[Math.min(plan.at, plan.steps.length - 1)];
      step.tokens += tokens;
      plan.used = { ...this.run };
    }
    this.#host.report(tokens);
  }

  /* --------------------------------------------------------------------- questions */

  get #pick(): Pick | null {
    return this.quiz ? this.quiz.picks[this.quiz.at] : null;
  }

  choose(option: number) {
    const pick = this.#pick;
    if (!this.quiz || !pick) return;
    pick.skipped = false;
    if (!this.quiz.questions[this.quiz.at].multiple) {
      pick.options = [option];
      pick.own = '';
    } else {
      pick.options = pick.options.includes(option) ? pick.options.filter((o) => o !== option) : [...pick.options, option];
    }
  }

  write(own: string) {
    const pick = this.#pick;
    if (!this.quiz || !pick) return;
    pick.own = own;
    pick.skipped = false;
    if (own && !this.quiz.questions[this.quiz.at].multiple) pick.options = [];
  }

  back() {
    if (this.quiz && this.quiz.at > 0) this.quiz.at--;
  }

  /** The next question; after the last one the answers go to the assistant. */
  next(skipped = false) {
    const quiz = this.quiz;
    const pick = this.#pick;
    if (!quiz || !pick) return;
    if (skipped) Object.assign(pick, { skipped: true, options: [], own: '' });
    if (quiz.at < quiz.questions.length - 1) {
      quiz.at++;
      return;
    }
    const answers = quiz.questions.map((q, i) => answerOf(q, quiz.picks[i]));
    const again = this.#answered !== null && this.#planDone !== null;
    this.#answered = $state.snapshot(quiz);
    this.#answered.at = 0;
    if (again) {
      const old = this.entries.findLast((e) => e.kind === 'answers');
      if (old?.kind === 'answers') old.answers = answers;
      this.#replan({ start: false, note: 'I changed my answers.', answers });
      return;
    }
    this.#add({ kind: 'answers', answers });
    this.#settle('thinking');
    const done = this.#quizDone;
    this.#quizDone = null;
    done?.(answers);
  }

  /** From the plan back to the questions. */
  get canChangeAnswers(): boolean {
    return this.phase === 'plan' && this.#answered !== null;
  }

  changeAnswers() {
    if (!this.canChangeAnswers || !this.#answered) return;
    this.quiz = structuredClone($state.snapshot(this.#answered)) as Quiz;
    this.phase = 'questions';
    this.#host.moved();
  }

  /* -------------------------------------------------------------------------- plan */

  #showPlan(plan: Plan) {
    this.#dropPlan();
    this.#add({
      kind: 'plan',
      record: {
        title: plan.title,
        steps: plan.steps.map((s) => ({ ...s, tokens: 0 })),
        at: 0,
        started: false,
        planning: this.run.tokens,
        used: { ...this.run }
      }
    });
  }

  /** A plan that was not started makes room for the next one, with the words that introduced it. */
  #dropPlan() {
    const offered = (e: Entry | undefined) => e?.kind === 'plan' && !e.record.started;
    this.entries = this.entries.filter((e, i) => !offered(e) && !(e.kind === 'agent' && offered(this.entries[i + 1])));
  }

  /** What the plan may take with this model, the tokens used so far included. */
  estimate(model: ModelOption): Estimate {
    return estimatePlan(this.plan?.steps ?? [], this.context, this.run, model);
  }

  start(model: ModelOption | null, capped: boolean) {
    const plan = this.plan;
    const done = this.#planDone;
    if (!plan || !done) return;
    if (model && model.id !== this.model?.id) this.model = model;
    if (model) {
      const estimate = this.estimate(model);
      plan.estimate = estimate;
      plan.model = { name: model.name, billing: model.billing, currency: model.price?.currency ?? 'USD' };
      this.#limit = capped ? limitFor(estimate) : null;
      plan.limit = this.#limit ?? undefined;
    }
    plan.started = true;
    this.#planDone = null;
    this.#settle('working');
    this.#host.moved();
    done({ start: true, model: model && this.#adapter ? this.#adapter(model) : undefined });
  }

  /** Ask for another plan, in the person's own words. */
  changePlan(note: string) {
    if (this.phase !== 'plan') return;
    this.#add({ kind: 'me', text: note, aside: true });
    this.#replan({ start: false, note });
  }

  #replan(decision: PlanDecision) {
    const done = this.#planDone;
    this.#planDone = null;
    this.#dropPlan();
    this.#settle('thinking');
    done?.(decision);
  }

  #goTo(index: number) {
    const plan = this.plan;
    // Forward only: a step that was shown as done stays done.
    if (plan?.started) plan.at = Math.max(plan.at, Math.min(index, plan.steps.length));
  }

  #close(outcome: 'done' | 'stopped') {
    const plan = this.plan;
    if (!plan || plan.outcome) return;
    if (!plan.started) {
      this.#dropPlan();
      return;
    }
    const held = plan.steps[plan.at]?.approval === true;
    // The last step ends with the closing message. Steps the assistant never reached stay open.
    if (outcome === 'done' && plan.at === plan.steps.length - 1 && !held) plan.at++;
    plan.outcome = outcome === 'done' && held ? 'waiting' : outcome;
    plan.used = { ...this.run };
  }

  /* ---------------------------------------------------------------------- approval */

  /** A change set was read again: go on when it was the one the assistant waits for. */
  settled(set: ChangeSet, note = '') {
    if (set.status === 'proposed') return;
    const gate = this.plan;
    const waiting = gate?.outcome === 'waiting' && this.entries.some((e) => e.kind === 'proposal' && e.changeSet === set.id);
    if (set.status === 'applied' && gate && (this.deciding === set.id || waiting) && gate.steps[gate.at]?.approval) gate.at++;
    if (waiting) gate!.outcome = gate!.at >= gate!.steps.length ? 'done' : 'stopped';
    if (this.deciding !== set.id) return;
    const done = this.#decided;
    this.#decided = null;
    this.#settle('working');
    done?.(set.status === 'applied' ? { outcome: 'live' } : note ? { outcome: 'changes', note } : { outcome: 'refused' });
  }

  /* ---------------------------------------------------------------- stop and go on */

  /** Pause after what is being sent now. Nothing that was already proposed is lost. */
  stop() {
    this.#turn.abort();
  }

  get limit(): Limit | null {
    return this.plan?.limit ?? null;
  }

  /** The limit after "allow more". */
  get raised(): Limit | null {
    return this.limit && raise(this.limit, this.run);
  }

  resume() {
    const done = this.#resume;
    if (!done) return;
    if (this.paused === 'limit' && this.plan) {
      this.#limit = this.raised;
      this.plan.limit = this.#limit ?? undefined;
    }
    this.#resume = null;
    this.#turn = new AbortController();
    this.#settle(this.#working);
    done();
  }

  /** End the request here. */
  finish() {
    this.#active?.abort();
  }

  react(entry: Entry, emoji: string) {
    if (entry.kind !== 'agent') return;
    entry.reaction = entry.reaction === emoji ? undefined : emoji;
  }

  /** What to keep of the conversation. */
  stored(): StoredEntry[] {
    return $state.snapshot(this.entries).slice(-MAX_ENTRIES);
  }
}

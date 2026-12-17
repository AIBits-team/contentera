/**
 * Toasts: short, non-blocking notices ("Saved", "Token revoked"). The <Toaster /> in the root
 * layout renders them in a live region. Errors stay until dismissed; others leave on their own.
 * Use an inline <Alert> instead when the message belongs to a form or must not be missed.
 */

export type ToastTone = 'info' | 'ok' | 'warn' | 'danger';

export interface Toast {
  id: number;
  tone: ToastTone;
  message: string;
}

export interface ToastOptions {
  tone?: ToastTone;
  /** Milliseconds before it leaves; 0 keeps it until dismissed. Default 5 s, 0 for `danger`. */
  timeout?: number;
}

/** At most this many at once; the oldest leaves first. */
export const MAX_TOASTS = 4;

class ToastStore {
  items = $state<Toast[]>([]);
  #next = 1;
  #timers = new Map<number, ReturnType<typeof setTimeout>>();

  push(message: string, opts: ToastOptions = {}): number {
    const tone = opts.tone ?? 'info';
    const timeout = opts.timeout ?? (tone === 'danger' ? 0 : 5000);
    const id = this.#next++;
    this.items = [...this.items, { id, tone, message }];
    while (this.items.length > MAX_TOASTS) this.dismiss(this.items[0].id);
    if (timeout > 0) this.#timers.set(id, setTimeout(() => this.dismiss(id), timeout));
    return id;
  }

  ok(message: string, opts: Omit<ToastOptions, 'tone'> = {}) {
    return this.push(message, { ...opts, tone: 'ok' });
  }

  error(message: string, opts: Omit<ToastOptions, 'tone'> = {}) {
    return this.push(message, { ...opts, tone: 'danger' });
  }

  dismiss(id: number) {
    const timer = this.#timers.get(id);
    if (timer) clearTimeout(timer);
    this.#timers.delete(id);
    this.items = this.items.filter((t) => t.id !== id);
  }

  clear() {
    for (const t of this.items) this.dismiss(t.id);
  }
}

export const toasts = new ToastStore();

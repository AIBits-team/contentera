/** Error body of a failed API call: `{error: {code, message, details?}}`. */
export interface ErrorBody {
  code: string;
  message: string;
  details?: unknown;
}

/**
 * The server answered with a non-2xx status. `status` is the HTTP status and `code` the
 * machine-readable `error.code` from the body (for example `token_expired`, `not_found`,
 * `validation_error`). Responses that are not Contentera error JSON (proxy pages, for example)
 * get the code `http_error`.
 *
 * `status` is `0` for errors the client raises itself before or without a response
 * (for example `no_refresh_token`, `invalid_response`).
 */
export class ContenteraError extends Error {
  override readonly name: string = 'ContenteraError';
  readonly status: number;
  readonly code: string;
  readonly details: unknown;

  constructor(
    init: { status: number; code: string; message: string; details?: unknown },
    options?: ErrorOptions
  ) {
    super(init.message, options);
    this.status = init.status;
    this.code = init.code;
    this.details = init.details;
  }
}

/** The request never produced an HTTP response (DNS, connection reset, CORS, offline, ...). */
export class NetworkError extends Error {
  override readonly name: string = 'NetworkError';
}

/** The request exceeded the configured `timeout`. A `NetworkError` subclass. */
export class TimeoutError extends NetworkError {
  override readonly name: string = 'TimeoutError';
  /** The timeout that elapsed, in milliseconds. */
  readonly timeout: number;
  constructor(timeout: number, options?: ErrorOptions) {
    super(`Request timed out after ${timeout} ms`, options);
    this.timeout = timeout;
  }
}

export function isContenteraError(value: unknown): value is ContenteraError {
  return value instanceof ContenteraError;
}

export function isNetworkError(value: unknown): value is NetworkError {
  return value instanceof NetworkError;
}

/** Build an `ContenteraError` from a non-2xx response body (already parsed JSON, or undefined). */
export function errorFromResponse(
  status: number,
  statusText: string,
  body: unknown,
  options?: ErrorOptions
): ContenteraError {
  if (typeof body === 'object' && body !== null && 'error' in body) {
    const err = (body).error;
    if (typeof err === 'object' && err !== null) {
      const { code, message, details } = err as Partial<ErrorBody>;
      return new ContenteraError(
        {
          status,
          code: typeof code === 'string' ? code : 'http_error',
          message: typeof message === 'string' ? message : fallbackMessage(status, statusText),
          details
        },
        options
      );
    }
  }
  return new ContenteraError(
    { status, code: 'http_error', message: fallbackMessage(status, statusText) },
    options
  );
}

function fallbackMessage(status: number, statusText: string): string {
  return statusText ? `HTTP ${status} ${statusText}` : `HTTP ${status}`;
}

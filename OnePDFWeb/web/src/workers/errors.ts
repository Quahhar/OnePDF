/** Errors as they cross between a worker and the page. */

/**
 * A worker stopped: it hit an unrecoverable error or could not start.
 * Everything it held is gone; the next call starts a fresh one.
 */
export class WorkerCrashedError extends Error {
  override readonly name = "WorkerCrashedError";
}

/** An error as it crosses from a worker. */
export interface SerializedError {
  name: string;
  message: string;
  /** The WebAssembly export that raised it, when it says. */
  origin: string | null;
  stack: string | null;
}

export function serializeError(error: unknown): SerializedError {
  if (error instanceof Error) {
    const origin = (error as { function?: unknown }).function;
    return {
      name: error.name,
      message: error.message,
      origin: typeof origin === "string" ? origin : null,
      stack: error.stack ?? null,
    };
  }
  return { name: "Error", message: String(error), origin: null, stack: null };
}

/** Turns a crossed error back into an `Error`; each worker's client knows its own kinds. */
export type Reviver = (error: SerializedError, method: string) => Error;

export const reviveGeneric: Reviver = (error, method) => {
  const revived = new Error(`${method}: ${error.message}`);
  revived.name = error.name;
  if (error.stack) revived.stack = error.stack;
  return revived;
};

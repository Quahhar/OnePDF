/**
 * Calls into a dedicated worker, and the worker's side of them.
 *
 * The engine and text recognition each run in a worker of their own: both do
 * seconds of work at a time, and the page stays responsive only if none of it
 * happens on the thread that draws. A call is a request with an id; the
 * worker answers it once, and may report progress before it does.
 *
 * A worker that hits an unrecoverable error: a WebAssembly trap, which is
 * what a Rust panic becomes: says so and stops. Every call still waiting is
 * rejected with {@link WorkerCrashedError}, crash listeners are told, and the
 * next call starts a fresh worker.
 */

import { reviveGeneric, serializeError, WorkerCrashedError, type Reviver, type SerializedError } from "./errors";

interface Request {
  id: number;
  method: string;
  args: unknown[];
}

type Reply =
  | { id: number; kind: "result"; value: unknown }
  | { id: number; kind: "error"; error: SerializedError; fatal: boolean }
  | { id: number; kind: "progress"; value: unknown };

export interface CallOptions {
  /** Buffers to move into the worker instead of copying. The caller loses them. */
  transfer?: Transferable[] | undefined;
  onProgress?: ((value: unknown) => void) | undefined;
}

/**
 * What in a result can move to the other side instead of being copied: every
 * image bitmap, and the buffer of every typed array that owns its whole
 * buffer: nothing else can be looking at those.
 */
export function movable(value: unknown, found: Set<Transferable> = new Set(), depth = 0): Transferable[] {
  if (depth <= 32 && value !== null && typeof value === "object") {
    if (ArrayBuffer.isView(value)) {
      const buffer = value.buffer;
      if (buffer instanceof ArrayBuffer && value.byteOffset === 0 && value.byteLength === buffer.byteLength) {
        found.add(buffer);
      }
    } else if (typeof ImageBitmap !== "undefined" && value instanceof ImageBitmap) {
      found.add(value);
    } else {
      for (const child of Array.isArray(value) ? value : Object.values(value)) movable(child, found, depth + 1);
    }
  }
  return [...found];
}

function post(scope: DedicatedWorkerGlobalScope, reply: Reply, transfer: Transferable[]): void {
  try {
    scope.postMessage(reply, transfer);
  } catch {
    // A buffer that cannot be moved (a WebAssembly memory, say) is copied.
    scope.postMessage(reply);
  }
}

/**
 * Answer calls in a worker. `isFatal` decides which errors leave the worker
 * unusable; after one of those the worker closes itself.
 */
export function serve(
  handlers: Record<string, (args: unknown[], progress: (value: unknown) => void) => unknown>,
  isFatal: (error: unknown) => boolean,
): void {
  const scope = self as unknown as DedicatedWorkerGlobalScope;
  let dead = false;
  scope.onmessage = async (event: MessageEvent<Request>) => {
    const { id, method, args } = event.data;
    if (dead) return;
    const handler = handlers[method];
    try {
      if (!handler) throw new Error(`the worker has no method ${method}`);
      const progress = (value: unknown) => post(scope, { id, kind: "progress", value }, []);
      const value = await handler(args, progress);
      post(scope, { id, kind: "result", value }, movable(value));
    } catch (error) {
      const fatal = isFatal(error);
      post(scope, { id, kind: "error", error: serializeError(error), fatal }, []);
      if (fatal) {
        dead = true;
        scope.close();
      }
    }
  };
}

interface Pending {
  method: string;
  resolve: (value: unknown) => void;
  reject: (error: unknown) => void;
  onProgress: ((value: unknown) => void) | undefined;
}

/** The calling side: one worker at a time, restarted after a crash. */
export class WorkerClient {
  private worker: Worker | null = null;
  private nextId = 1;
  private readonly pending = new Map<number, Pending>();
  private readonly crashListeners = new Set<(error: WorkerCrashedError) => void>();

  constructor(
    private readonly start: () => Worker,
    private readonly label: string,
    private readonly revive: Reviver = reviveGeneric,
  ) {}

  call(method: string, args: unknown[], options: CallOptions = {}): Promise<unknown> {
    const worker = this.ensure();
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { method, resolve, reject, onProgress: options.onProgress });
      const request: Request = { id, method, args };
      worker.postMessage(request, options.transfer ?? []);
    });
  }

  /** Start the worker now, if it is not running, so it is loaded before the first call. */
  warm(): void {
    this.ensure();
  }

  /** Listen for crashes; returns the function that stops listening. */
  onCrash(listener: (error: WorkerCrashedError) => void): () => void {
    this.crashListeners.add(listener);
    return () => this.crashListeners.delete(listener);
  }

  terminate(): void {
    this.worker?.terminate();
    this.worker = null;
    this.failAll(new WorkerCrashedError(`${this.label} was shut down`), false);
  }

  private ensure(): Worker {
    if (this.worker) return this.worker;
    const worker = this.start();
    worker.onmessage = (event: MessageEvent<Reply>) => this.receive(event.data);
    worker.onerror = (event: ErrorEvent) => {
      event.preventDefault();
      this.crash(new WorkerCrashedError(`${this.label} stopped: ${event.message || "the worker failed to load"}`));
    };
    worker.onmessageerror = () => {
      this.crash(new WorkerCrashedError(`${this.label} sent a message that could not be read`));
    };
    this.worker = worker;
    return worker;
  }

  private receive(reply: Reply): void {
    const pending = this.pending.get(reply.id);
    if (!pending) return;
    switch (reply.kind) {
      case "progress":
        pending.onProgress?.(reply.value);
        return;
      case "result":
        this.pending.delete(reply.id);
        pending.resolve(reply.value);
        return;
      case "error": {
        this.pending.delete(reply.id);
        if (reply.fatal) {
          const crashed = new WorkerCrashedError(`${this.label} stopped in ${pending.method}: ${reply.error.message}`);
          pending.reject(crashed);
          this.crash(crashed);
        } else {
          pending.reject(this.revive(reply.error, pending.method));
        }
      }
    }
  }

  private crash(error: WorkerCrashedError): void {
    this.worker?.terminate();
    this.worker = null;
    this.failAll(error, true);
  }

  private failAll(error: WorkerCrashedError, notify: boolean): void {
    const waiting = [...this.pending.values()];
    this.pending.clear();
    for (const pending of waiting) pending.reject(error);
    if (notify) for (const listener of this.crashListeners) listener(error);
  }
}

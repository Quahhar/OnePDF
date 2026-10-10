/**
 * The engine, as the app calls it: every function in the engine's API,
 * asynchronous, running in its own worker.
 *
 * ```ts
 * const engine = createEngine();
 * const id = await engine.openDocument(bytes, "pdf", null);
 * const blocks = await engine.pdfCanvasTextBlocks(id, 0);
 * const bitmap = await engine.renderPage(id, 0, 2);
 * ```
 */

import type { WorkerCrashedError } from "../workers/errors";
import { WorkerClient, type CallOptions } from "../workers/rpc";
import { reviveEngineError } from "./errors";
import { engineFunctions, type EngineApi, type EngineFunction } from "./generated/api";
import { workerCallNames, type WorkerCalls } from "./worker-calls";

type Asynchronous<T> = {
  readonly [K in keyof T]: T[K] extends (...args: infer A) => infer R ? (...args: A) => Promise<Awaited<R>> : never;
};

export type EngineCalls = Asynchronous<EngineApi> & Asynchronous<WorkerCalls>;

export interface Engine extends EngineCalls {
  /**
   * Call with options: buffers to move rather than copy, progress. Moving a
   * document's bytes saves a copy of the whole file when the caller no longer
   * needs them.
   */
  withOptions<K extends EngineFunction>(
    name: K,
    args: Parameters<EngineApi[K]>,
    options: CallOptions,
  ): Promise<ReturnType<EngineApi[K]>>;
  /**
   * The engine stopped and was replaced: every document id from before is
   * gone. Returns the function that stops listening.
   */
  onCrash(listener: (error: WorkerCrashedError) => void): () => void;
  /**
   * Start loading now: 13 MB of WebAssembly, fetched and compiled when the
   * worker starts. Left to the first call, that wait comes after a file is
   * chosen; started early, while the person is still choosing it.
   */
  warm(): void;
  terminate(): void;
}

export function createEngine(): Engine {
  const client = new WorkerClient(
    () => new Worker(new URL("./worker.ts", import.meta.url), { type: "module", name: "OnePDF engine" }),
    "The engine",
    reviveEngineError,
  );
  const names: readonly string[] = [...engineFunctions, ...workerCallNames];
  const calls = Object.fromEntries(
    names.map((name) => [name, (...args: unknown[]) => client.call(name, args)]),
  ) as unknown as EngineCalls;
  return {
    ...calls,
    withOptions: (name, args, options) =>
      client.call(name, args, options) as Promise<ReturnType<EngineApi[typeof name]>>,
    onCrash: (listener) => client.onCrash(listener),
    warm: () => client.warm(),
    terminate: () => client.terminate(),
  };
}

/**
 * Why an engine call failed.
 *
 * The engine names its failures (`engine/src/transport.rs`); the worker
 * carries the name, message and export across, and they become one of these.
 * A crashed engine is a {@link WorkerCrashedError}.
 */

import { reviveGeneric, type Reviver } from "../workers/errors";

export { WorkerCrashedError } from "../workers/errors";

abstract class EngineCallError extends Error {
  constructor(
    message: string,
    /** The engine function that failed. */
    readonly engineFunction: string,
  ) {
    super(message);
  }
}

/** The engine refused the call; `message` is the engine's own wording. */
export class EngineError extends EngineCallError {
  override readonly name = "EngineError";
}

/** An argument could not be read as the type the engine declares. */
export class EngineArgumentError extends EngineCallError {
  override readonly name = "EngineArgumentError";
}

/** A result could not be written for JavaScript without changing it. */
export class EngineTransportError extends EngineCallError {
  override readonly name = "EngineTransportError";
}

export const reviveEngineError: Reviver = (error, method) => {
  const engineFunction = error.origin ?? method;
  switch (error.name) {
    case "EngineError":
      return new EngineError(error.message, engineFunction);
    case "EngineArgumentError":
      return new EngineArgumentError(error.message, engineFunction);
    case "EngineTransportError":
      return new EngineTransportError(error.message, engineFunction);
    default:
      return reviveGeneric(error, method);
  }
};

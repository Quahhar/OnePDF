import { describe, expect, it } from "vitest";

import { DEVICE_FILE_LIFETIME_MS, fromEndedSession } from "../../src/app/library";

describe("signed-out files last as long as the browser session", () => {
  const now = 1_800_000_000_000;

  it("keeps this session's device files", () => {
    expect(fromEndedSession({ owner: null, session: "now", openedAt: now - 60_000 }, "now", now)).toBe(false);
  });

  it("drops a device file a day after it was last opened, even in a session that has not ended", () => {
    // A phone's browser is rarely closed, so the session alone kept files
    // for weeks (TensorActivity's 08-implementation-log.md §22).
    expect(fromEndedSession({ owner: null, session: "now", openedAt: now - DEVICE_FILE_LIFETIME_MS - 1 }, "now", now)).toBe(true);
    expect(fromEndedSession({ owner: null, session: "now", openedAt: now - DEVICE_FILE_LIFETIME_MS + 60_000 }, "now", now)).toBe(false);
  });

  it("drops device files from a session that has ended, and from before sessions were kept", () => {
    expect(fromEndedSession({ owner: null, session: "before" }, "now")).toBe(true);
    // Kept before this rule: no session, and no owner at all.
    expect(fromEndedSession({}, "now")).toBe(true);
  });

  it("never touches an account's files: they are the account's, not the session's", () => {
    expect(fromEndedSession({ owner: "alice" }, "now")).toBe(false);
    expect(fromEndedSession({ owner: "alice", session: "before" }, "now")).toBe(false);
    expect(fromEndedSession({ owner: "alice", session: "now", openedAt: 0 }, "now", now)).toBe(false);
  });
});

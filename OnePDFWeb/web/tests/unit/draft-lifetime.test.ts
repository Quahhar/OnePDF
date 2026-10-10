import { describe, expect, it } from "vitest";

import { DEVICE_FILE_LIFETIME_MS } from "../../src/app/library";
import { draftExpired, draftVisibleTo } from "../../src/app/writer/draft";

// TensorActivity's 08-implementation-log.md §22: the writer's draft used to be
// kept for good and shown to whoever opened the writer next.
describe("the writer's draft is kept like a signed-out file", () => {
  const now = 1_800_000_000_000;

  it("lasts its browser session", () => {
    expect(draftExpired({ session: "now", savedAt: now - 60_000 }, "now", now)).toBe(false);
    expect(draftExpired({ session: "before", savedAt: now - 60_000 }, "now", now)).toBe(true);
  });

  it("and at most a day since it was last changed, whatever the session", () => {
    expect(draftExpired({ session: "now", savedAt: now - DEVICE_FILE_LIFETIME_MS - 1 }, "now", now)).toBe(true);
  });

  it("treats a draft from before these rules as ended", () => {
    expect(draftExpired({ savedAt: now } as { savedAt: number }, "now", now)).toBe(true);
  });
});

describe("a draft is never shown to another account", () => {
  it("shows a person their own", () => {
    expect(draftVisibleTo({ owner: "alice" }, "alice")).toBe(true);
    expect(draftVisibleTo({ owner: null }, null)).toBe(true);
  });

  it("carries one written signed out over to whoever signs in mid-way", () => {
    expect(draftVisibleTo({ owner: null }, "alice")).toBe(true);
  });

  it("hides one account's from the next person, signed in or not", () => {
    expect(draftVisibleTo({ owner: "alice" }, "bob")).toBe(false);
    expect(draftVisibleTo({ owner: "alice" }, null)).toBe(false);
  });
});

import { describe, expect, it } from "vitest";

import { editsLanded, editsPending, trackEdit } from "../../src/app/pendingEdits";

const later = <T>(value: T, ms: number) => new Promise<T>((resolve) => setTimeout(() => resolve(value), ms));

describe("edits on their way to the engine", () => {
  it("a save waits for an edit still fetching its faces", async () => {
    const order: string[] = [];
    void trackEdit(1, later("edit", 30).then((what) => order.push(what)));
    expect(editsPending(1)).toBe(true);
    await editsLanded(1);
    order.push("save");
    expect(order).toEqual(["edit", "save"]);
    expect(editsPending(1)).toBe(false);
  });

  it("waits for an edit begun while it was waiting", async () => {
    const order: string[] = [];
    void trackEdit(2, later("first", 10).then((what) => {
      order.push(what);
      void trackEdit(2, later("second", 10).then((next) => order.push(next)));
    }));
    await editsLanded(2);
    order.push("save");
    expect(order).toEqual(["first", "second", "save"]);
  });

  it("a refused edit does not hold a save up, and another document's edits are not waited for", async () => {
    void trackEdit(3, Promise.reject(new Error("refused"))).catch(() => {});
    void trackEdit(4, later("slow", 200));
    const started = Date.now();
    await editsLanded(3);
    expect(Date.now() - started).toBeLessThan(150);
    expect(editsPending(3)).toBe(false);
    expect(editsPending(4)).toBe(true);
    await editsLanded(4);
  });

  it("answers at once when nothing is on its way", async () => {
    await editsLanded(99);
    expect(editsPending(99)).toBe(false);
  });
});

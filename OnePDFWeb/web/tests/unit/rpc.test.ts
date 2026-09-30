import { describe, expect, it } from "vitest";

import { movable } from "../../src/workers/rpc";

describe("what a worker's result can move instead of copy", () => {
  it("takes whole buffers, however deep", () => {
    const pixels = new Uint8Array(16);
    const bytes = new Uint8Array(4);
    const found = movable({ page: { pixels }, list: [bytes, bytes], count: 3, name: "x", none: null });
    expect(found).toHaveLength(2);
    expect(found).toContain(pixels.buffer);
    expect(found).toContain(bytes.buffer);
  });

  it("leaves views onto part of a buffer, which something else may be using", () => {
    const shared = new ArrayBuffer(64);
    expect(movable({ part: new Uint8Array(shared, 8, 16) })).toEqual([]);
  });

  it("stops at absurd depth rather than recursing forever", () => {
    let deep: unknown = new Uint8Array(1);
    for (let i = 0; i < 100; i++) deep = { deep };
    expect(movable(deep)).toEqual([]);
  });
});

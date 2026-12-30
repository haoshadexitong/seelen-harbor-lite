import { deepEqual, equal } from "node:assert/strict";
import { test } from "node:test";
import { VisibilityGatedBuffer } from "./visibility_gate.ts";

function createFakeVisibility(initial = false) {
  let visible = initial;
  const subs = new Set<(v: boolean) => void>();
  return {
    source: {
      isVisible: () => visible,
      onVisibilityChange: (cb: (v: boolean) => void) => {
        subs.add(cb);
        return () => subs.delete(cb);
      },
    },
    setVisible(next: boolean) {
      visible = next;
      subs.forEach((cb) => cb(next));
    },
  };
}

test("buffers updates while hidden and flushes only the latest snapshot on show()", () => {
  const vis = createFakeVisibility(false);
  const committed: number[] = [];
  const gate = new VisibilityGatedBuffer<number>((v) => committed.push(v), vis.source);

  gate.push(1);
  gate.push(2);
  gate.push(3);
  equal(committed.length, 0);
  equal(gate.pending, true);

  vis.setVisible(true);
  deepEqual(committed, [3]);
  equal(gate.pending, false);

  // While visible, updates pass through immediately.
  gate.push(4);
  deepEqual(committed, [3, 4]);

  // Hiding again resumes buffering; hiding without updates causes no extra commits on next show.
  vis.setVisible(false);
  vis.setVisible(true);
  deepEqual(committed, [3, 4]);

  gate.dispose();
});

test("dispose() detaches visibility subscription and clears pending state", () => {
  const vis = createFakeVisibility(false);
  const committed: string[] = [];
  const gate = new VisibilityGatedBuffer<string>((v) => committed.push(v), vis.source);

  gate.push("stale");
  equal(gate.pending, true);
  gate.dispose();
  equal(gate.pending, false);

  vis.setVisible(true);
  deepEqual(committed, []);
});

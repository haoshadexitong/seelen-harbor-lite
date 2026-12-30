import { equal, notEqual } from "node:assert/strict";
import { test } from "node:test";
import { BoundedLruCache } from "./lru.ts";
import {
  clearCompiledSandboxCache,
  compileSandboxed,
  getCompiledSandboxCacheSize,
  SANDBOX_COMPILE_CACHE_MAX,
} from "./sandbox.ts";

test("compileSandboxed reuses cached executor and enforces SANDBOX_COMPILE_CACHE_MAX LRU cap", () => {
  clearCompiledSandboxCache();

  const first = compileSandboxed('open("C:\\\\Windows\\\\explorer.exe")');
  const second = compileSandboxed('open("C:\\\\Windows\\\\explorer.exe")');
  equal(first !== null, true);
  equal(first, second);
  equal(getCompiledSandboxCacheSize(), 1);

  // Fill beyond 128 distinct expressions -> size must stay strictly capped at 128
  for (let i = 0; i < SANDBOX_COMPILE_CACHE_MAX + 25; i++) {
    const fn = compileSandboxed(`return ${i} + 1`);
    equal(fn !== null, true);
  }
  equal(getCompiledSandboxCacheSize(), SANDBOX_COMPILE_CACHE_MAX);

  // Recompiling an evicted oldest entry allocates a fresh executor without exceeding cap
  const recompiled = compileSandboxed('open("C:\\\\Windows\\\\explorer.exe")');
  notEqual(recompiled, first);
  equal(getCompiledSandboxCacheSize(), SANDBOX_COMPILE_CACHE_MAX);

  clearCompiledSandboxCache();
});

test("BoundedLruCache enforces maxSize (e.g. 48 JumpLists) and prunes closed transient apps", () => {
  const cache = new BoundedLruCache<string, number>(48);
  for (let i = 1; i <= 60; i++) {
    cache.set(`app-${i}`, i);
  }
  equal(cache.size, 48);
  // Oldest 12 entries (app-1..app-12) must be evicted
  equal(cache.has("app-1"), false);
  equal(cache.has("app-12"), false);
  equal(cache.has("app-13"), true);
  equal(cache.has("app-60"), true);

  // Touching app-13 refreshes its recency so app-14 is evicted next
  equal(cache.get("app-13"), 13);
  const evicted = cache.set("app-61", 61);
  equal(evicted, "app-14");
  equal(cache.has("app-13"), true);
  equal(cache.has("app-14"), false);

  // Prune removes closed transient apps cleanly
  const removed = cache.prune((key) => key === "app-13" || key === "app-61");
  equal(removed, 46);
  equal(cache.size, 2);
});

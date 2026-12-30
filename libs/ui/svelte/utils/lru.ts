/**
 * Lightweight bounded LRU cache backed by ES Map insertion order.
 * Used to cap unbounded frontend state maps (e.g. Dock JumpLists) and prevent multi-hour drift.
 */
export class BoundedLruCache<K, V> {
  private readonly store = new Map<K, V>();

  constructor(public readonly maxSize: number) {
    if (maxSize < 1) {
      throw new RangeError("maxSize must be >= 1");
    }
  }

  public get size(): number {
    return this.store.size;
  }

  public has(key: K): boolean {
    return this.store.has(key);
  }

  public get(key: K): V | undefined {
    const value = this.store.get(key);
    if (value === undefined && !this.store.has(key)) {
      return undefined;
    }
    this.store.delete(key);
    this.store.set(key, value as V);
    return value;
  }

  public set(key: K, value: V): K | undefined {
    let evictedKey: K | undefined;
    if (this.store.has(key)) {
      this.store.delete(key);
    } else if (this.store.size >= this.maxSize) {
      evictedKey = this.store.keys().next().value;
      if (evictedKey !== undefined) {
        this.store.delete(evictedKey);
      }
    }
    this.store.set(key, value);
    return evictedKey;
  }

  public delete(key: K): boolean {
    return this.store.delete(key);
  }

  public prune(shouldKeep: (key: K, value: V) => boolean): number {
    let removed = 0;
    for (const [key, value] of this.store) {
      if (!shouldKeep(key, value)) {
        this.store.delete(key);
        removed++;
      }
    }
    return removed;
  }

  public forEach(cb: (value: V, key: K) => void): void {
    this.store.forEach(cb);
  }

  public clear(): void {
    this.store.clear();
  }
}

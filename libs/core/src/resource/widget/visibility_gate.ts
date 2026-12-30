/**
 * Pure, dependency-free helper for buffering event snapshots while a keep-alive popup widget
 * is hidden (`!isVisible()`), then flushing only the latest snapshot synchronously when the
 * popup becomes visible again.
 *
 * Prevents hidden keep-alive popups from triggering Svelte reactivity, DOM mutations, or layout
 * thrashing while keeping frame-1 data 100% up-to-date on open.
 */
export interface VisibilitySource {
  isVisible: () => boolean;
  onVisibilityChange: (cb: (visible: boolean) => void) => () => void;
}

export class VisibilityGatedBuffer<T> {
  private hasPending = false;
  private pendingValue: T | undefined;
  private unsubscribe: (() => void) | null = null;

  constructor(
    private readonly commit: (value: T) => void,
    private readonly source: VisibilitySource,
  ) {
    this.unsubscribe = this.source.onVisibilityChange((visible) => {
      if (visible) {
        this.flush();
      }
    });
  }

  public push(value: T): void {
    if (this.source.isVisible()) {
      this.hasPending = false;
      this.pendingValue = undefined;
      this.commit(value);
      return;
    }
    this.pendingValue = value;
    this.hasPending = true;
  }

  public flush(): void {
    if (!this.hasPending) {
      return;
    }
    const next = this.pendingValue as T;
    this.hasPending = false;
    this.pendingValue = undefined;
    this.commit(next);
  }

  public get pending(): boolean {
    return this.hasPending;
  }

  public dispose(): void {
    this.unsubscribe?.();
    this.unsubscribe = null;
    this.hasPending = false;
    this.pendingValue = undefined;
  }
}

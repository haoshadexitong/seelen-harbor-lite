/**
 * Structure done to work with async event programming
 *
 * The LazyRune double-check pattern ensures that if an event updates
 * the value during initialization, that event value won't be overwritten by
 * the stale initial fetch.
 *
 * How to use:
 *
 * 1. Create lazy rune with async initializer
 * 2. Set up event listeners that can fire anytime
 * 3. Initialize - won't overwrite if event already fired during fetch
 *
 * @example
 * ```typescript
 * // 1. Create lazy rune with async initializer
 * const colors = lazyRune(async () => (await UIColors.getAsync()).inner);
 *
 * // 2. Set up event listeners that can fire anytime
 * await UIColors.onChange(colors.setByPayload);
 *
 * // 3. Initialize - won't overwrite if event already fired
 * await colors.init();
 *
 * // 4. Use the value (will be reactive in Svelte components)
 * $effect(() => {
 *   console.log(colors.value);
 * });
 * ```
 */
export interface LazyRuneVisibilityGate {
  isVisible: () => boolean;
  onVisibilityChange: (cb: (visible: boolean) => void) => () => void;
}

export interface LazyRuneOptions {
  /**
   * Harbor Lite v3: 隐藏态更新门控。当弹窗处于隐藏状态（!isVisible()）时，仅在普通变量中缓存
   * 最新一次事件快照而不触发 Svelte 响应式重绘；在弹窗即将显示（onVisibilityChange(true)）
   * 时同步刷入，实现隐藏态 0% CPU 与 0 DOM 抖动。
   */
  pauseWhenHidden?: LazyRuneVisibilityGate;
}

export class LazyRune<T> {
  private _value = $state.raw<T>();
  private initialized = false;
  private _hasPending = false;
  private _pendingValue: T | undefined;
  private _visibilityGate: LazyRuneVisibilityGate | undefined;

  constructor(private initializer: () => Promise<T> | T, options?: LazyRuneOptions) {
    this.setByPayload = this.setByPayload.bind(this);
    this._visibilityGate = options?.pauseWhenHidden;
    this._visibilityGate?.onVisibilityChange((visible) => {
      if (visible && this._hasPending) {
        const next = this._pendingValue as T;
        this._hasPending = false;
        this._pendingValue = undefined;
        this.value = next;
      }
    });
  }

  /**
   * Gets the current value. Throws error if not initialized yet.
   * This property is reactive and will trigger updates in Svelte components.
   */
  get value(): T {
    if (!this.initialized) {
      throw new Error("LazyRune was not initialized");
    }
    return this._value as T;
  }

  /**
   * Sets the value and marks as initialized.
   * This will trigger reactivity in Svelte components.
   */
  set value(value: T) {
    this.initialized = true;
    this._value = value;
  }

  /**
   * Will call the initializer and set the value if not already set
   * via another setters.
   *
   * This uses a double-check pattern to prevent race conditions:
   * - Check if initialized
   * - Call initializer
   * - Check again after await (event may have set value during fetch)
   * - Only set if still not initialized
   */
  public async init(): Promise<void> {
    if (!this.initialized) {
      const awaited = await this.initializer();
      // double check - event may have fired during async initialization
      if (!this.initialized) {
        this.value = awaited;
      }
    }
  }

  /**
   * Utility function to be used as event handler.
   * Useful for Tauri event listeners.
   *
   * @example
   * ```typescript
   * await UIColors.onChange(colors.setByPayload);
   * ```
   */
  public setByPayload({ payload }: { payload: T }): void {
    if (this.initialized && this._visibilityGate && !this._visibilityGate.isVisible()) {
      this._pendingValue = payload;
      this._hasPending = true;
      return;
    }
    this._hasPending = false;
    this._pendingValue = undefined;
    this.value = payload;
  }

  /**
   * Checks if the rune has been initialized.
   * Useful for conditional rendering or logic.
   */
  public isInitialized(): boolean {
    return this.initialized;
  }
}

/**
 * Factory function to create a new LazyRune instance.
 *
 * @param initial - Function that returns the initial value (can be async)
 * @param options - Optional visibility-gating configuration for keep-alive popups
 * @returns A new LazyRune instance
 */
export function lazyRune<T>(initial: () => Promise<T> | T, options?: LazyRuneOptions): LazyRune<T> {
  return new LazyRune(initial, options);
}

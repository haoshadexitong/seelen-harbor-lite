import type { Point, Rect, WindowIdentity } from "@seelen-ui/types";

/**
 * Window (ms) measured from the initial focus-loss (`WM_LBUTTONDOWN` on the caller widget)
 * during which a follow-up click trigger from that same toggle button is treated as a
 * toggle-close rather than an immediate re-open (Issue #2148).
 */
export const REPEAT_CLICK_SUPPRESS_MS = 250;

/** Spatial padding (physical px) around the trigger element's `anchorRect`. */
export const ANCHOR_HIT_TOLERANCE_PX = 12;

/** Fallback hit radius (physical px) around `desiredPosition` when `anchorRect` is absent. */
export const DESIRED_POS_FALLBACK_RADIUS_PX = 40;

/**
 * Returns whether `point` (physical screen coordinates) landed on or immediately adjacent to
 * the toggle element that originally opened the popup.
 */
export function isPointNearTrigger(
  point: Point,
  anchorRect: Rect | null,
  desiredPosition: Point | null,
): boolean {
  if (anchorRect) {
    return (
      point.x >= anchorRect.left - ANCHOR_HIT_TOLERANCE_PX &&
      point.x <= anchorRect.right + ANCHOR_HIT_TOLERANCE_PX &&
      point.y >= anchorRect.top - ANCHOR_HIT_TOLERANCE_PX &&
      point.y <= anchorRect.bottom + ANCHOR_HIT_TOLERANCE_PX
    );
  }
  if (desiredPosition) {
    return (
      Math.abs(point.x - desiredPosition.x) <= DESIRED_POS_FALLBACK_RADIUS_PX &&
      Math.abs(point.y - desiredPosition.y) <= DESIRED_POS_FALLBACK_RADIUS_PX
    );
  }
  return true;
}

/**
 * Tracks focus-loss vs repeat-click races for Popup widgets (#2148):
 * - Suppresses a follow-up `WidgetTriggered` ONLY when focus moved to the same caller window
 *   AND the cursor landed on the same toggle button (`anchorRect ± 12 px`) within
 *   `REPEAT_CLICK_SUPPRESS_MS` (250 ms) of `WM_LBUTTONDOWN`.
 * - Clicking an empty gap on the toolbar or another window NEVER arms suppression, so
 *   immediate 0 ms re-opens after blur-close always succeed.
 */
export class PopupToggleGuard {
  private lastCallerWindowId: WindowIdentity | null = null;
  private lastAnchorRect: Rect | null = null;
  private lastDesiredPosition: Point | null = null;

  private focusLossSeq = 0;
  private pendingFocusLossSeq = 0;
  private pendingFocusLossCallerId: WindowIdentity | null = null;
  private pendingFocusLossStartedAt = 0;

  private lastSuppressedSeq = 0;
  private lastSuppressedCallerId: WindowIdentity | null = null;
  private lastFocusLossStartedAt = 0;

  public recordOpen(
    callerWindowId: WindowIdentity | null,
    anchorRect: Rect | null,
    desiredPosition: Point | null,
  ): void {
    this.lastCallerWindowId = callerWindowId;
    this.lastAnchorRect = anchorRect;
    this.lastDesiredPosition = desiredPosition;
    this.cancelPendingFocusLoss();
    this.clearSuppression();
  }

  public cancelPendingFocusLoss(): void {
    this.focusLossSeq++;
    this.pendingFocusLossSeq = 0;
    this.pendingFocusLossCallerId = null;
    this.pendingFocusLossStartedAt = 0;
  }

  public clearSuppression(): void {
    this.lastSuppressedSeq = 0;
    this.lastSuppressedCallerId = null;
    this.lastFocusLossStartedAt = 0;
  }

  public onFocusLostTo(
    focusedId: WindowIdentity,
    focusedOwnerId: WindowIdentity,
    now: number,
    sampleCursor: () => Promise<Point>,
  ): void {
    const caller = this.lastCallerWindowId;
    const focusedMatchesCaller =
      !!caller && (focusedId === caller || focusedOwnerId === caller);
    if (!focusedMatchesCaller) {
      this.cancelPendingFocusLoss();
      return;
    }

    const seq = ++this.focusLossSeq;
    this.pendingFocusLossSeq = seq;
    this.pendingFocusLossCallerId = caller;
    this.pendingFocusLossStartedAt = now;

    const anchor = this.lastAnchorRect;
    const desired = this.lastDesiredPosition;
    if (!anchor && !desired) {
      return;
    }

    sampleCursor()
      .then((cursor) => {
        if (isPointNearTrigger(cursor, anchor, desired)) {
          return;
        }
        // Focus moved to the same caller window (e.g. an empty gap on fancy-toolbar),
        // NOT the toggle button that opened this popup — disarm suppression.
        if (this.pendingFocusLossSeq === seq) {
          this.pendingFocusLossSeq = 0;
          this.pendingFocusLossCallerId = null;
          this.pendingFocusLossStartedAt = 0;
        }
        if (this.lastSuppressedSeq === seq) {
          this.clearSuppression();
        }
      })
      .catch(() => {
        // Conservative fallback: keep caller guard armed if cursor query fails.
      });
  }

  /**
   * Called when `hideOnFocusLoss`'s debounce fires while the popup is still visible.
   */
  public onFocusLossHideFired(): void {
    const caller = this.pendingFocusLossCallerId;
    const startedAt = this.pendingFocusLossStartedAt;
    const seq = this.pendingFocusLossSeq;

    this.pendingFocusLossSeq = 0;
    this.pendingFocusLossCallerId = null;
    this.pendingFocusLossStartedAt = 0;

    if (caller) {
      this.lastSuppressedSeq = seq;
      this.lastSuppressedCallerId = caller;
      this.lastFocusLossStartedAt = startedAt;
    }
  }

  /**
   * Returns `true` if a `WidgetTriggered` arriving right after a focus-loss hide should be
   * treated as the tail end of a repeat-click toggle-close rather than a fresh open.
   */
  public shouldSuppressReopen(callerWindowId: WindowIdentity | null, now: number): boolean {
    if (!callerWindowId || !this.lastSuppressedCallerId) {
      return false;
    }

    const elapsed = now - this.lastFocusLossStartedAt;
    const suppressed =
      this.lastSuppressedCallerId === callerWindowId &&
      elapsed >= 0 &&
      elapsed <= REPEAT_CLICK_SUPPRESS_MS;

    if (suppressed || elapsed > REPEAT_CLICK_SUPPRESS_MS) {
      this.clearSuppression();
    }
    return suppressed;
  }
}

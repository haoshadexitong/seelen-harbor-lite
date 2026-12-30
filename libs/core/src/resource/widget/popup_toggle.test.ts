import { equal } from "node:assert/strict";
import { test } from "node:test";
import { setImmediate as settle } from "node:timers/promises";
import {
  isPointNearTrigger,
  PopupToggleGuard,
  REPEAT_CLICK_SUPPRESS_MS,
} from "./popup_toggle.ts";

const TOOLBAR_ID = "0x7a04a8_31048_1000";
const OTHER_WINDOW_ID = "0x123456_9999_2000";
const QS_BUTTON_RECT = { left: 2372, top: 6, right: 2409, bottom: 42 };
const QS_DESIRED_POS = { x: 2390, y: 48 };
const QS_BUTTON_CENTER = { x: 2390, y: 24 };
const TOOLBAR_GAP_POINT = { x: 834, y: 24 };

function deferred<T>(): { promise: Promise<T>; resolve: (value: T) => void } {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((finish) => {
    resolve = finish;
  });
  return { promise, resolve };
}

test("same-button slow repeat click (#2148) suppresses reopen within 250ms, then allows next click", async () => {
  const guard = new PopupToggleGuard();
  guard.recordOpen(TOOLBAR_ID, QS_BUTTON_RECT, QS_DESIRED_POS);

  // t=1000: WM_LBUTTONDOWN on the Quick Settings button shifts focus to toolbar.
  guard.onFocusLostTo(TOOLBAR_ID, TOOLBAR_ID, 1000, () => Promise.resolve(QS_BUTTON_CENTER));
  await settle();

  // t=1100: hideOnFocusLoss 100ms debounce fires.
  guard.onFocusLossHideFired();

  // t=1180 (180ms after WM_LBUTTONDOWN): WM_LBUTTONUP fires TriggerWidget -> must suppress!
  equal(guard.shouldSuppressReopen(TOOLBAR_ID, 1180), true);

  // t=1210: User deliberately clicks again -> suppression already consumed, must open immediately!
  equal(guard.shouldSuppressReopen(TOOLBAR_ID, 1210), false);
});

test("clicking an empty toolbar gap (same HWND blur) never suppresses an immediate 0ms reopen", async () => {
  const guard = new PopupToggleGuard();
  guard.recordOpen(TOOLBAR_ID, QS_BUTTON_RECT, QS_DESIRED_POS);

  // t=2000: Blur-close clicks empty gap (834, 24) on the same fancy-toolbar HWND.
  guard.onFocusLostTo(TOOLBAR_ID, TOOLBAR_ID, 2000, () => Promise.resolve(TOOLBAR_GAP_POINT));
  await settle();

  // t=2100: hideOnFocusLoss debounce fires and hides popup.
  guard.onFocusLossHideFired();

  // t=2150 (immediately after hide): User clicks Quick Settings button -> must open!
  equal(guard.shouldSuppressReopen(TOOLBAR_ID, 2150), false);
});

test("blur to an unrelated desktop/app window never suppresses an immediate reopen", async () => {
  const guard = new PopupToggleGuard();
  guard.recordOpen(TOOLBAR_ID, QS_BUTTON_RECT, QS_DESIRED_POS);

  guard.onFocusLostTo(OTHER_WINDOW_ID, OTHER_WINDOW_ID, 3000, () => Promise.resolve(QS_BUTTON_CENTER));
  await settle();
  guard.onFocusLossHideFired();

  equal(guard.shouldSuppressReopen(TOOLBAR_ID, 3120), false);
});

test("delayed cursor sample for an empty-gap click retroactively disarms suppression", async () => {
  const guard = new PopupToggleGuard();
  guard.recordOpen(TOOLBAR_ID, QS_BUTTON_RECT, QS_DESIRED_POS);

  const cursorSample = deferred<{ x: number; y: number }>();
  guard.onFocusLostTo(TOOLBAR_ID, TOOLBAR_ID, 4000, () => cursorSample.promise);

  // Even if hideDelayed fires before cursorPosition resolves, resolving with gap coords disarms it.
  guard.onFocusLossHideFired();
  cursorSample.resolve(TOOLBAR_GAP_POINT);
  await settle();

  equal(guard.shouldSuppressReopen(TOOLBAR_ID, 4150), false);
});

test("suppression expires cleanly after REPEAT_CLICK_SUPPRESS_MS from focus loss", async () => {
  const guard = new PopupToggleGuard();
  guard.recordOpen(TOOLBAR_ID, QS_BUTTON_RECT, QS_DESIRED_POS);

  guard.onFocusLostTo(TOOLBAR_ID, TOOLBAR_ID, 5000, () => Promise.resolve(QS_BUTTON_CENTER));
  await settle();
  guard.onFocusLossHideFired();

  equal(guard.shouldSuppressReopen(TOOLBAR_ID, 5000 + REPEAT_CLICK_SUPPRESS_MS + 1), false);
});

test("isPointNearTrigger honors anchorRect tolerance and desiredPosition fallback", () => {
  equal(isPointNearTrigger(QS_BUTTON_CENTER, QS_BUTTON_RECT, QS_DESIRED_POS), true);
  equal(isPointNearTrigger({ x: 2365, y: 24 }, QS_BUTTON_RECT, QS_DESIRED_POS), true); // within 12px tolerance
  equal(isPointNearTrigger(TOOLBAR_GAP_POINT, QS_BUTTON_RECT, QS_DESIRED_POS), false);
  equal(isPointNearTrigger({ x: 2390, y: 24 }, null, QS_DESIRED_POS), true); // within 40px fallback
  equal(isPointNearTrigger(TOOLBAR_GAP_POINT, null, QS_DESIRED_POS), false);
  equal(isPointNearTrigger(TOOLBAR_GAP_POINT, null, null), true); // keyboard/unpositioned trigger
});

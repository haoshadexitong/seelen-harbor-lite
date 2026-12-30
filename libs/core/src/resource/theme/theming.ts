import { UIColors } from "../../system_state/ui_colors.ts";
import { RuntimeStyleSheet } from "../../utils/DOM.ts";
import { Settings } from "../../state/settings/mod.ts";
import { ThemeList } from "./mod.ts";
import { registerPerformanceStyles } from "../widget/performance.ts";

export interface ThemingVisibilityOptions {
  isVisible?: () => boolean;
  onVisibilityChange?: (cb: (visible: boolean) => void) => () => void;
}

/**
 * This will apply the active themes for this widget, and automatically update
 * when the themes or settings change. Also will add the systehm ui colors to the document.
 */
export async function startThemingTool(options: ThemingVisibilityOptions = {}): Promise<void> {
  let settings = await Settings.getAsync();
  let themes = await ThemeList.getAsync();

  await ThemeList.onChange((newThemes) => {
    themes = newThemes;
    themes.applyToDocument(settings.activeThemes, settings.byTheme);
  });

  await Settings.onChange((newSettings) => {
    settings = newSettings;
    themes.applyToDocument(settings.activeThemes, settings.byTheme);
  });

  registerPerformanceStyles();
  startDateCssVariables(options);

  (await UIColors.getAsync()).setAsCssVariables();
  await UIColors.onChange((colors) => colors.setAsCssVariables());

  themes.applyToDocument(settings.activeThemes, settings.byTheme);
}

let cachedLocale = "";
let cachedWeekdayFmt: Intl.DateTimeFormat | null = null;
let cachedMonthFmt: Intl.DateTimeFormat | null = null;
let lastDateSignature = "";

function startDateCssVariables(options: ThemingVisibilityOptions): void {
  const shouldUpdate = (): boolean => !options.isVisible || options.isVisible();

  // Set initial values immediately if visible (or always for non-visibility-tracked widgets)
  if (shouldUpdate()) {
    updateDateCssVariables();
  }

  // Harbor Lite v3: 隐藏状态的常驻弹窗跳过每分钟 <style> DOM 写入，显式打开时立即补刷一次。
  options.onVisibilityChange?.((visible) => {
    if (visible) {
      updateDateCssVariables();
    }
  });

  // Update every minute (60000ms) to avoid overhead from seconds
  setInterval(() => {
    if (shouldUpdate()) {
      updateDateCssVariables();
    }
  }, 60000);
}

function updateDateCssVariables(): void {
  const now = new Date();
  const locale = navigator.language;

  if (locale !== cachedLocale || !cachedWeekdayFmt || !cachedMonthFmt) {
    cachedLocale = locale;
    cachedWeekdayFmt = new Intl.DateTimeFormat(locale, { weekday: "long" });
    cachedMonthFmt = new Intl.DateTimeFormat(locale, { month: "long" });
  }

  // Time values
  const hour = now.getHours(); // 0-23
  const minute = now.getMinutes(); // 0-59
  const dayOfMonth = now.getDate(); // 1-31
  const monthNumber = now.getMonth() + 1; // 1-12
  const year = now.getFullYear(); // 2025, etc.

  const signature = `${locale}|${year}-${monthNumber}-${dayOfMonth}|${hour}:${minute}`;
  if (signature === lastDateSignature) {
    return;
  }
  lastDateSignature = signature;

  // Date name values using cached Intl formatters
  const dayName = cachedWeekdayFmt.format(now);
  const monthName = cachedMonthFmt.format(now);

  const styleSheet = new RuntimeStyleSheet("@runtime/date-variables");

  // Time variables
  styleSheet.addVariable("--date-hour", String(hour));
  styleSheet.addVariable("--date-minute", String(minute));

  // Date name variables (localized)
  styleSheet.addVariable("--date-day-name", dayName);
  styleSheet.addVariable("--date-month-name", monthName);

  // Date numeric variables
  styleSheet.addVariable("--date-day", String(dayOfMonth));
  styleSheet.addVariable("--date-month", String(monthNumber));
  styleSheet.addVariable("--date-year", String(year));

  styleSheet.applyToDocument();
}

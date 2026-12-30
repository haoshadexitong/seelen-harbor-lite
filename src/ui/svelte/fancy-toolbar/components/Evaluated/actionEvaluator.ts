import { Alignment, FancyToolbarSide, type WidgetId } from "@seelen-ui/lib/types";
import { toPhysicalPixels } from "libs/ui/react/utils/index.ts";
import { invoke, SeelenCommand } from "@seelen-ui/lib";
import { settingsState } from "../../state/settings.svelte.ts";
import { evalSanboxed, type SanboxedEval } from "libs/ui/svelte/utils/sandbox.ts";

const ALLOWED_COMMANDS = [
  SeelenCommand.SwitchWorkspace,
  SeelenCommand.SetVolumeLevel,
  SeelenCommand.OpenFile,
  SeelenCommand.MediaPrev,
  SeelenCommand.MediaNext,
  SeelenCommand.MediaTogglePlayPause,
  SeelenCommand.SendSystemTrayIconAction,
  // Harbor Lite: 原生三屏 Dock 锁定/解锁、弹窗收起、配置读取与安全退出命令
  SeelenCommand.WegToggleDockLock,
  SeelenCommand.WegSetDockLock,
  SeelenCommand.WegGetDockLock,
  SeelenCommand.WegGetDockLockStatus,
  SeelenCommand.DismissWidget,
  SeelenCommand.GetHarborLiteConfig,
  SeelenCommand.AppExit,
];

const ActionsScope = {
  SeelenCommand,
  invoke(command: SeelenCommand, args?: any) {
    if (!ALLOWED_COMMANDS.includes(command)) {
      console.warn(`Trying to execute command that is not allowed: "${command}"`);
      return;
    }
    (invoke as any)(command, args);
  },
  /** Harbor Lite 原生三屏 Dock 显隐/锁定切换（不依赖外部 HarborDockToggle.exe） */
  toggleDockLock() {
    invoke(SeelenCommand.WegToggleDockLock).catch(console.error);
  },
  /** Harbor Lite 原生三屏 Dock 显式设置锁定状态 */
  setDockLock(locked: boolean) {
    invoke(SeelenCommand.WegSetDockLock, { locked: Boolean(locked) }).catch(console.error);
  },
  /** Harbor Lite v3: 显式关闭指定弹窗组件（与 trigger(widgetId) 对称） */
  dismiss(widgetId: WidgetId) {
    if (typeof widgetId !== "string") return;
    invoke(SeelenCommand.DismissWidget, { id: widgetId }).catch(console.error);
  },
  open(path: string) {
    if (typeof path === "string") {
      const normalized = path.replaceAll("/", "\\").toLowerCase();
      // 透明拦截旧版 Harbor 3.0 的 HarborDockToggle.exe 插件调用，无缝切换为原生三屏 Dock 锁定
      if (normalized.includes("harbordocktoggle.exe")) {
        invoke(SeelenCommand.WegToggleDockLock).catch(console.error);
        return;
      }
      // 防御性拦截：避免未改写的旧版 Store Quit.lnk 或直接 open(.ps1) 误触发 Store 退出/记事本打开
      if (
        normalized.endsWith("\\seelen-harbor\\actions\\quit.lnk") ||
        normalized.endsWith("\\quit-harborlite.ps1")
      ) {
        invoke(SeelenCommand.AppExit).catch(console.error);
        return;
      }
    }
    invoke(SeelenCommand.OpenFile, { path }).catch(console.error);
  },
  // trigger is added on other step but is present too
};

export function evalActionSanboxed(
  parentItemId: string,
  executor: SanboxedEval | null,
  scope: Record<string, any>,
) {
  evalSanboxed(executor, {
    ...scope,
    ...ActionsScope,
    trigger(widgetId: WidgetId) {
      triggerWidget(widgetId, parentItemId);
    },
  });
}

function triggerWidget(widgetId: WidgetId, itemId: string): void {
  if (typeof widgetId !== "string") {
    return;
  }

  const { left: windowX, top: windowY } = settingsState.widgetRect;

  const element = document.getElementById(itemId);
  if (!element) {
    console.error(`Element with id ${itemId} not found`);
    return;
  }

  const domRect = element.getBoundingClientRect();
  const x = windowX + toPhysicalPixels(domRect.left + domRect.width / 2);

  const rootRect = document.getElementById("root")!.getBoundingClientRect();
  const isTopPosition = settingsState.position === FancyToolbarSide.Top;

  const y = isTopPosition ? windowY + toPhysicalPixels(rootRect.bottom) : windowY + toPhysicalPixels(rootRect.top);
  // Harbor Lite (#2148 空间限定): 传入触发按钮的物理像素矩形，仅在重复点击同一按钮时启用防抖抑制，
  // 点击顶栏空白区失焦关闭后可 0ms 立即重新打开弹层。
  const anchorRect = {
    left: Math.round(windowX + toPhysicalPixels(domRect.left)),
    top: Math.round(windowY + toPhysicalPixels(domRect.top)),
    right: Math.round(windowX + toPhysicalPixels(domRect.right)),
    bottom: Math.round(windowY + toPhysicalPixels(domRect.bottom)),
  };

  invoke(SeelenCommand.TriggerWidget, {
    payload: {
      id: widgetId,
      desiredPosition: { x, y },
      alignX: Alignment.Center,
      alignY: isTopPosition ? Alignment.Start : Alignment.End,
      anchorRect,
    },
  });
}

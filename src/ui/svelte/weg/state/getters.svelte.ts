import { invoke, PluginList, SeelenCommand, SeelenEvent, Settings, subscribe, Widget } from "@seelen-ui/lib";
import { HideMode, type UserAppWindowColors } from "@seelen-ui/lib/types";
import { lazyRune } from "libs/ui/svelte/utils";

export const currentMonitorId = Widget.getCurrent().decoded.monitorId!;

export const virtualDesktops = lazyRune(() => invoke(SeelenCommand.StateGetVirtualDesktops));
subscribe(SeelenEvent.VirtualDesktopsChanged, virtualDesktops.setByPayload);

export const monitors = lazyRune(() => invoke(SeelenCommand.SystemGetMonitors));
subscribe(SeelenEvent.SystemMonitorsChanged, monitors.setByPayload);

export const players = lazyRune(() => invoke(SeelenCommand.GetMediaSessions));
subscribe(SeelenEvent.MediaSessions, players.setByPayload);

export const notifications = lazyRune(() => invoke(SeelenCommand.GetNotifications));
subscribe(SeelenEvent.Notifications, notifications.setByPayload);

export const mousePos = lazyRune(async () => {
  const [x, y] = await invoke(SeelenCommand.GetMousePosition);
  return { x, y };
});

export const settings = lazyRune(() => Settings.getAsync());
Settings.onChange((s) => (settings.value = s));

export const dockLocked = lazyRune(() => invoke(SeelenCommand.WegGetDockLock).catch(() => false));
subscribe(SeelenEvent.WegDockLockChanged, dockLocked.setByPayload);

export const selfWinId = lazyRune(() => invoke(SeelenCommand.GetSelfWindowId));

export const interactables = lazyRune(() => invoke(SeelenCommand.GetUserAppWindows));
subscribe(SeelenEvent.UserAppWindowsChanged, interactables.setByPayload);

// Harbor Lite v3: 移除已废弃的 GetUserAppWindowsPreviews / UserAppWindowsPreviewsChanged 订阅
// （预览已由独立 @seelen/weg-preview 承担），彻底消除 Dock WebView 内多 MB Base64 WebP 堆漂移。

export const windowsColors = lazyRune<Record<string, UserAppWindowColors>>(
  () => invoke(SeelenCommand.GetUserAppWindowsColors),
);
subscribe(SeelenEvent.UserAppWindowsColorsChanged, windowsColors.setByPayload);

export const focused = lazyRune(() => invoke(SeelenCommand.GetFocusedApp));

export const widgetStatuses = lazyRune(() => invoke(SeelenCommand.DebugGetWidgetsStatuses));
subscribe(SeelenEvent.WidgetDebugInfoChanged, widgetStatuses.setByPayload);

export const wegItems = lazyRune(() => invoke(SeelenCommand.StateGetWegItems));

export const plugins = lazyRune(async () => (await PluginList.getAsync()).forCurrentWidget());
PluginList.onChange((list) => {
  plugins.value = list.forCurrentWidget();
});

await Promise.all([
  virtualDesktops.init(),
  monitors.init(),
  players.init(),
  notifications.init(),
  mousePos.init(),
  settings.init(),
  dockLocked.init(),
  selfWinId.init(),
  interactables.init(),
  windowsColors.init(),
  focused.init(),
  widgetStatuses.init(),
  wegItems.init(),
  plugins.init(),
]);

// Harbor Lite v3: 仅在 Dock 未锁定且启用自动隐藏时动态订阅 GlobalMouseMove，
// 锁定状态或常显模式下完全退订高频鼠标事件流，大幅削减共享渲染器 CPU 与 V8 GC 压力。
$effect.root(() => {
  $effect(() => {
    const hideMode = settings.value.byWidget["@seelen/weg"].hideMode;
    const needsMouseTracking = !dockLocked.value && hideMode !== HideMode.Never;
    if (!needsMouseTracking) {
      return;
    }

    let disposed = false;
    let unsub: (() => void) | null = null;
    subscribe(SeelenEvent.GlobalMouseMove, ({ payload: [x, y] }) => {
      mousePos.value = { x, y };
    })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unsub = fn;
        }
      })
      .catch(console.error);

    return () => {
      disposed = true;
      unsub?.();
      unsub = null;
    };
  });
});

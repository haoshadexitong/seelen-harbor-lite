import { invoke, PluginList, SeelenCommand, SeelenEvent, Settings, subscribe, Widget } from "@seelen-ui/lib";
import { HideMode, type UserAppWindowColors } from "@seelen-ui/lib/types";
import { lazyRune } from "libs/ui/svelte/utils";

export const currentMonitorId = Widget.getCurrent().decoded.monitorId!;

// Harbor Lite v3: 合并原本重复的两路 StateGetVirtualDesktops / VirtualDesktopsChanged 订阅
export const virtualDesktops = lazyRune(() => invoke(SeelenCommand.StateGetVirtualDesktops));
subscribe(SeelenEvent.VirtualDesktopsChanged, virtualDesktops.setByPayload);

export const virtualDesktop = {
  get value() {
    return virtualDesktops.value.monitors[currentMonitorId];
  },
};

export const monitors = lazyRune(() => invoke(SeelenCommand.SystemGetMonitors));
subscribe(SeelenEvent.SystemMonitorsChanged, monitors.setByPayload);

export const mousePos = lazyRune(() => invoke(SeelenCommand.GetMousePosition));

export const settings = lazyRune(() => Settings.getAsync());
Settings.onChange((s) => (settings.value = s));

export const interactables = lazyRune(() => invoke(SeelenCommand.GetUserAppWindows));
subscribe(SeelenEvent.UserAppWindowsChanged, interactables.setByPayload);

export const windowsColors = lazyRune<Record<string, UserAppWindowColors>>(
  () => invoke(SeelenCommand.GetUserAppWindowsColors),
);
subscribe(SeelenEvent.UserAppWindowsColorsChanged, windowsColors.setByPayload);

export const focused = lazyRune(() => invoke(SeelenCommand.GetFocusedApp));
subscribe(SeelenEvent.GlobalFocusChanged, focused.setByPayload);

export const widgetStatuses = lazyRune(() => invoke(SeelenCommand.DebugGetWidgetsStatuses));
subscribe(SeelenEvent.WidgetDebugInfoChanged, widgetStatuses.setByPayload);

export const toolbarItems = lazyRune(() => invoke(SeelenCommand.StateGetToolbarItems));

export const plugins = lazyRune(async () => (await PluginList.getAsync()).forCurrentWidget());
PluginList.onChange((list) => {
  plugins.value = list.forCurrentWidget();
});

await Promise.all([
  virtualDesktops.init(),
  monitors.init(),
  mousePos.init(),
  settings.init(),
  interactables.init(),
  windowsColors.init(),
  focused.init(),
  widgetStatuses.init(),
  toolbarItems.init(),
  plugins.init(),
]);

// Harbor Lite v3: 顶栏常显（hideMode === HideMode.Never）时完全退订 GlobalMouseMove，
// 消除每像素鼠标移动产生的 WebSocket JSON 解析与共享渲染器 V8 堆抖动。
$effect.root(() => {
  $effect(() => {
    const hideMode = settings.value.byWidget["@seelen/fancy-toolbar"].hideMode;
    if (hideMode === HideMode.Never) {
      return;
    }

    let disposed = false;
    let unsub: (() => void) | null = null;
    subscribe(SeelenEvent.GlobalMouseMove, mousePos.setByPayload)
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

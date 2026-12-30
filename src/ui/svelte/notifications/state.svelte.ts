import { invoke, SeelenCommand, SeelenEvent, Settings, subscribe, Widget } from "@seelen-ui/lib";
import type { AppNotification, NotificationsMode } from "@seelen-ui/lib/types";
import { locale } from "./i18n/index.ts";
import { lazyRune } from "libs/ui/svelte/utils/LazyRune.svelte.ts";

const widget = Widget.getCurrent();
const pauseWhenHidden = {
  isVisible: () => widget.visible,
  onVisibilityChange: (cb: (visible: boolean) => void) => widget.onVisibilityChange(cb),
};

const settings = lazyRune(() => Settings.getAsync());
Settings.onChange((s) => (settings.value = s));
await settings.init();

$effect.root(() => {
  $effect(() => {
    locale.set(settings.value.language);
  });
});

let notifications = lazyRune(() => invoke(SeelenCommand.GetNotifications), { pauseWhenHidden });
subscribe(SeelenEvent.Notifications, notifications.setByPayload);
await notifications.init();

let notificationsMode = lazyRune(() => invoke(SeelenCommand.GetNotificationsMode), { pauseWhenHidden });
subscribe(SeelenEvent.NotificationsModeChanged, notificationsMode.setByPayload);
await notificationsMode.init();

class State {
  get notifications(): AppNotification[] {
    return notifications.value;
  }

  get focusAssistMode(): NotificationsMode {
    return notificationsMode.value;
  }
}

export const globalState = new State();

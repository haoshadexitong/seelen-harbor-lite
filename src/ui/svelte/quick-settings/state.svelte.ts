import { invoke, SeelenCommand, SeelenEvent, Settings, subscribe, Widget } from "@seelen-ui/lib";
import type { Hotspot, MediaDevice, PhysicalMonitor, RadioDevice } from "@seelen-ui/lib/types";
import { lazyRune } from "libs/ui/svelte/utils";
import { locale } from "./i18n/index.ts";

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

// Initialize visibility-gated lazy signals (zero hidden DOM churn while pre-warmed)
const mediaDevices = lazyRune(async () => {
  const [inputs, outputs] = await invoke(SeelenCommand.GetMediaDevices);
  return { inputs, outputs };
}, { pauseWhenHidden });
subscribe(SeelenEvent.MediaDevices, ({ payload: [inputs, outputs] }) => {
  mediaDevices.setByPayload({ payload: { inputs, outputs } });
});

const radios = lazyRune(() => invoke(SeelenCommand.GetRadios), { pauseWhenHidden });
subscribe(SeelenEvent.RadiosChanged, radios.setByPayload);

const hotspot = lazyRune(() => invoke(SeelenCommand.GetNetworkHotspot), { pauseWhenHidden });
subscribe(SeelenEvent.NetworkHotspotChanged, hotspot.setByPayload);

const monitors = lazyRune(() => invoke(SeelenCommand.SystemGetMonitors), { pauseWhenHidden });
subscribe(SeelenEvent.SystemMonitorsChanged, monitors.setByPayload);

const darkMode = lazyRune(() => invoke(SeelenCommand.SystemGetDarkMode), { pauseWhenHidden });
subscribe(SeelenEvent.DarkModeChanged, darkMode.setByPayload);

const nightLightEnabled = lazyRune(() => invoke(SeelenCommand.SystemGetNightLightEnabled));

// Refresh Night Light status when reopening the pre-warmed panel (in case OS toggled it externally)
widget.onVisibilityChange((visible) => {
  if (visible) {
    invoke(SeelenCommand.SystemGetNightLightEnabled)
      .then((enabled) => {
        nightLightEnabled.value = enabled;
      })
      .catch(console.error);
  }
});

await Promise.all([
  mediaDevices.init(),
  radios.init(),
  hotspot.init(),
  monitors.init(),
  darkMode.init(),
  nightLightEnabled.init(),
]);

class State {
  get mediaInputs(): MediaDevice[] {
    return mediaDevices.value.inputs;
  }
  get mediaOutputs(): MediaDevice[] {
    return mediaDevices.value.outputs;
  }
  get radios(): RadioDevice[] {
    return radios.value;
  }
  get hotspot(): Hotspot | null {
    return hotspot.value;
  }
  get monitors(): PhysicalMonitor[] {
    return monitors.value;
  }
  get darkMode(): boolean {
    return darkMode.value;
  }
  get nightLightEnabled(): boolean {
    return nightLightEnabled.value;
  }
  set nightLightEnabled(value: boolean) {
    nightLightEnabled.value = value;
  }
}
export const state = new State();

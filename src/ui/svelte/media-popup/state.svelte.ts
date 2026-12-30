import { invoke, SeelenCommand, SeelenEvent, Settings, subscribe, Widget } from "@seelen-ui/lib";
import type { MediaDevice, MediaPlayer } from "@seelen-ui/lib/types";
import { locale } from "./i18n/index.ts";
import { lazyRune } from "libs/ui/svelte/utils/LazyRune.svelte.ts";

let widget = Widget.getCurrent();
const pauseWhenHidden = {
  isVisible: () => widget.visible,
  onVisibilityChange: (cb: (visible: boolean) => void) => widget.onVisibilityChange(cb),
};

let isVisible = $state(widget.visible);
let currentView = $state<"main" | "mixer">("main");
let selectedDeviceId = $state<string | null>(null);

widget.onVisibilityChange((visible) => {
  isVisible = visible;
  if (!visible) {
    currentView = "main";
    selectedDeviceId = null;
  }
});

const settings = lazyRune(() => Settings.getAsync());
Settings.onChange((s) => (settings.value = s));
await settings.init();

$effect.root(() => {
  $effect(() => {
    locale.set(settings.value.language);
  });
});

let mediaDevices = lazyRune(() => invoke(SeelenCommand.GetMediaDevices), { pauseWhenHidden });
subscribe(SeelenEvent.MediaDevices, mediaDevices.setByPayload);

let mediaSessions = lazyRune(() => invoke(SeelenCommand.GetMediaSessions), { pauseWhenHidden });
subscribe(SeelenEvent.MediaSessions, mediaSessions.setByPayload);

await Promise.all([mediaDevices.init(), mediaSessions.init()]);

widget.window.onFocusChanged((e) => {
  if (!e.payload) {
    // Reset state when popup loses focus
    currentView = "main";
    selectedDeviceId = null;
  }
});

class State {
  get visible(): boolean {
    return isVisible;
  }

  get inputs(): MediaDevice[] {
    return mediaDevices.value[0];
  }

  get outputs(): MediaDevice[] {
    return mediaDevices.value[1];
  }

  get sessions(): MediaPlayer[] {
    return mediaSessions.value;
  }

  get defaultInput(): MediaDevice | undefined {
    return this.inputs.find((d) => d.isDefaultMultimedia);
  }

  get defaultOutput(): MediaDevice | undefined {
    return this.outputs.find((d) => d.isDefaultMultimedia);
  }

  get view() {
    return currentView;
  }

  set view(value: "main" | "mixer") {
    currentView = value;
  }

  get selectedDeviceId() {
    return selectedDeviceId;
  }

  set selectedDeviceId(value: string | null) {
    selectedDeviceId = value;
  }

  get selectedDevice(): MediaDevice | undefined {
    if (!selectedDeviceId) return undefined;
    return (
      this.inputs.find((d) => d.id === selectedDeviceId) ||
      this.outputs.find((d) => d.id === selectedDeviceId)
    );
  }
}

export const globalState = new State();

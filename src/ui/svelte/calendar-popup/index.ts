import { mount } from "svelte";
import App from "./app.svelte";
import { Widget } from "@seelen-ui/lib";
// Harbor Lite v3: 仅引入中文字库（英文为 moment 内置默认），裁剪 ~140 份未用 locale（省 ~300 KB JS）
import "moment/locale/zh-cn";
import "moment/locale/zh-tw";

import "@seelen-ui/lib/styles/reset.css";

const root = document.getElementById("root")!;

const widget = Widget.getCurrent();
await widget.init({
  autoSizeByContent: root,
});

mount(App, {
  target: root,
});

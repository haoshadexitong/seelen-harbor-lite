import { invoke, SeelenCommand, SeelenEvent, subscribe } from "@seelen-ui/lib";
import type { AppJumpList, Relaunch } from "@seelen-ui/lib/types";
import { BoundedLruCache } from "libs/ui/svelte/utils/lru.ts";
import type { AppOrFileWegItem } from "../types.ts";

interface JumpListApp {
  path: string | null;
  umid: string | null;
  relaunch: Relaunch | null;
}

/** Harbor Lite v3: 限制 Dock JumpList 缓存上限为 48 条 LRU，避免长时间运行累积历史已关闭应用。 */
export const JUMPLIST_CACHE_MAX = 48;

/** Jump Lists of the dock apps, by app. Loaded in background so the context menu never waits. */
const jumpLists = new BoundedLruCache<string, AppJumpList>(JUMPLIST_CACHE_MAX);
const apps = new BoundedLruCache<string, JumpListApp>(JUMPLIST_CACHE_MAX);

function appOf(item: AppOrFileWegItem): JumpListApp {
  return { path: item.path || null, umid: item.umid ?? null, relaunch: item.relaunch ?? null };
}

function keyOf(app: JumpListApp): string {
  return JSON.stringify(app);
}

async function fetchJumpList(key: string, app: JumpListApp) {
  const list = await invoke(SeelenCommand.GetAppJumpList, app).catch(console.error);
  if (list && apps.has(key)) {
    jumpLists.set(key, list);
  }
}

subscribe(SeelenEvent.JumpListsChanged, () => {
  apps.forEach((app, key) => fetchJumpList(key, app));
});

export const jumpListsState = {
  /** Starts loading the item's Jump List, once per app (later changes come from the backend). */
  load(item: AppOrFileWegItem) {
    const app = appOf(item);
    const key = keyOf(app);
    if (apps.has(key)) {
      apps.get(key); // 刷新 LRU 顺序
      return;
    }
    const evicted = apps.set(key, app);
    if (evicted !== undefined) {
      jumpLists.delete(evicted);
    }
    fetchJumpList(key, app);
  },
  /** Reads the item's Jump List again, resolving once it's up to date. */
  async reload(item: AppOrFileWegItem) {
    const app = appOf(item);
    const key = keyOf(app);
    const evicted = apps.set(key, app);
    if (evicted !== undefined) {
      jumpLists.delete(evicted);
    }
    await fetchJumpList(key, app);
  },
  get(item: AppOrFileWegItem): AppJumpList | undefined {
    return jumpLists.get(keyOf(appOf(item)));
  },
  /** Prunes cached jump lists for transient apps that are no longer pinned or open. */
  pruneTo(activeItems: AppOrFileWegItem[]) {
    const activeKeys = new Set(activeItems.map((item) => keyOf(appOf(item))));
    apps.prune((key) => activeKeys.has(key));
    jumpLists.prune((key) => activeKeys.has(key));
  },
};

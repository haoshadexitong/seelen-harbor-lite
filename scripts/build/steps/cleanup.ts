// Cleanup utilities

import fs from "fs";
import path from "path";
import { DIST_DIR } from "../config.ts";

/**
 * 仅清理前端构建子目录，绝不删除可能被正在运行的便携版锁定的
 * `.exe` / `.dll` / `SHA256SUMS*` / `static` 文件（零停机安全保障）。
 */
const FRONTEND_SUBDIRS = ["icons", "react", "svelte", "vanilla", "src", "assets"] as const;

/**
 * Cleans only frontend build output subdirectories inside `DIST_DIR`.
 * Only runs on production builds — dev builds skip this so incremental copies
 * can reuse existing artifacts.
 */
export function cleanDist(): void {
  console.info(`Cleaning frontend artifacts in ${DIST_DIR}...`);
  fs.mkdirSync(DIST_DIR, { recursive: true });
  for (const subdir of FRONTEND_SUBDIRS) {
    const target = path.join(DIST_DIR, subdir);
    if (fs.existsSync(target)) {
      fs.rmSync(target, { recursive: true, force: true });
    }
  }
}

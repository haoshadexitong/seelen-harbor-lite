// Custom esbuild plugins

import type esbuild from "esbuild";
import fs, { promises as fsp } from "fs";
import path from "path";
import { DIST_DIR } from "../config.ts";

/**
 * Harbor Lite: 仅打包运行时需要的简体中文、繁体中文与英文回退语言包
 * （剔除其余 69 种未用语言及仅构建期使用的 hash.yml）。
 */
const ALLOWED_TRANSLATION_FILES = new Set(["en.yml", "zh-CN.yml", "zh-TW.yml"]);

async function copyDirIncremental(
  src: string,
  dest: string,
  fileFilter?: (fileName: string) => boolean,
): Promise<void> {
  await fsp.mkdir(dest, { recursive: true });
  const entries = await fsp.readdir(src, { withFileTypes: true });
  await Promise.all(
    entries.map(async (entry) => {
      const srcPath = path.join(src, entry.name);
      const destPath = path.join(dest, entry.name);
      if (entry.isDirectory()) {
        await copyDirIncremental(srcPath, destPath, fileFilter);
      } else {
        if (fileFilter && !fileFilter(entry.name)) {
          return;
        }
        const srcMtime = (await fsp.stat(srcPath)).mtimeMs;
        const destMtime = await fsp.stat(destPath).then((s) => s.mtimeMs).catch(() => 0);
        if (srcMtime > destMtime) {
          await fsp.copyFile(srcPath, destPath);
        }
      }
    }),
  );
}

/**
 * Custom plugin to handle post-build operations:
 * - Copies public folders for each widget
 * - Copies pruned runtime translations (`en`, `zh-CN`, `zh-TW`) for Svelte widgets only
 *   (skips `react/settings` since its translations are bundled into JS)
 * - Moves nested dist folders to root
 * - Cleans up temporary directories
 */
export function createCopyPublicPlugin(appFolders: string[]): esbuild.Plugin {
  return {
    name: "copy-public-by-entry",
    setup(build) {
      build.onEnd(async () => {
        try {
          await Promise.all(
            appFolders.map(async (folder) => {
              const copies: Promise<void>[] = [];
              const normalizedFolder = folder.replaceAll("\\", "/");

              const publicSrc = path.join("src/ui", folder, "public");
              if (fs.existsSync(publicSrc)) {
                copies.push(copyDirIncremental(publicSrc, path.join(DIST_DIR, folder)));
              }

              // Eythan: I did this to avoid doing a pr moving all the translations files to public folders.
              // Harbor Lite: `react/settings` 已将语言包静态打包进 index.js，不再重复复制到 dist；
              // 其余组件仅复制 en / zh-CN / zh-TW，剔除多余语言及 hash.yml。
              const translationsSrc = path.join("src/ui", folder, "i18n/translations");
              if (normalizedFolder !== "react/settings" && fs.existsSync(translationsSrc)) {
                copies.push(
                  copyDirIncremental(
                    translationsSrc,
                    path.join(DIST_DIR, folder, "translations"),
                    (fileName) => ALLOWED_TRANSLATION_FILES.has(fileName),
                  ),
                );
              }

              await Promise.all(copies);
            }),
          );

          // Move nested folders to root
          const distSrcPath = path.join(DIST_DIR, "src/ui");
          if (fs.existsSync(distSrcPath)) {
            const nested = await fsp.readdir(distSrcPath);
            await Promise.all(
              nested.map((folder) =>
                copyDirIncremental(path.join(distSrcPath, folder), path.join(DIST_DIR, folder))
              ),
            );
            await fsp.rm(path.join(DIST_DIR, "src"), { recursive: true, force: true });
          }
        } catch (error) {
          console.error("Error in copy-public-by-entry plugin:", error);
        }
      });
    },
  };
}

/**
 * Logger plugin to track build lifecycle events
 * - Logs build start with framework name
 * - Logs build completion with timing and result status
 * - Logs errors and warnings if any occur
 */
export function createLoggerPlugin(
  frameworkName: string,
  entryPointsCount: number,
  isWatchMode: boolean,
): esbuild.Plugin {
  let startTime = 0;

  return {
    name: "logger",
    setup(build) {
      build.onStart(() => {
        startTime = Date.now();
        const mode = isWatchMode ? "watch" : "build";
        console.info(
          `⚙  ${frameworkName}: Starting ${mode} for ${entryPointsCount} app${entryPointsCount !== 1 ? "s" : ""}...`,
        );
      });

      build.onEnd((result) => {
        const duration = Date.now() - startTime;
        const hasErrors = result.errors.length > 0;
        const hasWarnings = result.warnings.length > 0;

        if (hasErrors) {
          console.error(
            `✗ ${frameworkName}: Build failed with ${result.errors.length} error${
              result.errors.length !== 1 ? "s" : ""
            } (${duration}ms)`,
          );
          return;
        }

        if (hasWarnings) {
          console.warn(
            `⚠ ${frameworkName}: Built with ${result.warnings.length} warning${
              result.warnings.length !== 1 ? "s" : ""
            } (${duration}ms)`,
          );
        }

        if (isWatchMode) {
          console.info(`✓ ${frameworkName}: Watching for changes (${duration}ms)`);
        } else {
          console.info(`✓ ${frameworkName}: Build completed (${duration}ms)`);
        }
      });
    },
  };
}

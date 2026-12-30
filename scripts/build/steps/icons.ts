// Icon extraction step

import fs from "fs";
import path from "path";
// preact-render-to-string doesn't work here: react-icons emits real React elements
// ($$typeof: Symbol(react.element)), not Preact VNodes, so we need the real React SSR renderer.
import { renderToStaticMarkup } from "real-react-dom/server";
import { ICONS_DIR, NODE_MODULES_DIR } from "../config.ts";

/**
 * Harbor Lite: 完整保留的图标家族（`lu` = Lucide，共 ~1,541 个图标，约 0.56 MB 原始体积），
 * 方便用户后续自定义 Harbor 顶栏 `state.yml` / 插件时自由挑选 Lucide 图标而无需重新编译。
 */
const FULL_KEEP_FAMILIES = new Set<string>(["lu"]);

/**
 * Harbor Lite: 显式保底的动态拼接图标及 Harbor 核心图标
 * （例如 `CgToolbar${side}` 动态模板字面量拼接出的 4 个方向图标）。
 */
const EXPLICIT_KEEP_ICONS = new Set<string>([
  "CgToolbarTop",
  "CgToolbarBottom",
  "CgToolbarLeft",
  "CgToolbarRight",
  "BsGpuCard",
  "FaMemory",
]);

const SCAN_ROOTS = ["./src/ui", "./libs/ui", "./libs/core/src", "./src/static", "./src/background"];
const SCAN_EXTENSIONS = new Set([".ts", ".tsx", ".svelte", ".js", ".yml", ".yaml", ".json", ".css", ".rs"]);
const SKIP_SCAN_DIRS = new Set(["node_modules", "dist", "dist-ui", "dist-next", "target", "translations", "gen"]);

/**
 * 静态扫描仓库源码与静态资源中引用的全部 PascalCase 图标标识符（含 `src/static/**\/*.js`）。
 */
function collectReferencedIconTokens(): Set<string> {
  const tokens = new Set<string>(EXPLICIT_KEEP_ICONS);
  const tokenRe = /\b([A-Z][a-z0-9]{1,3}[A-Z][A-Za-z0-9]+)\b/g;

  function walk(dir: string): void {
    if (!fs.existsSync(dir)) return;
    for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
      const fullPath = path.join(dir, ent.name);
      if (ent.isDirectory()) {
        if (SKIP_SCAN_DIRS.has(ent.name)) continue;
        walk(fullPath);
      } else {
        const ext = path.extname(ent.name);
        if (!SCAN_EXTENSIONS.has(ext)) continue;
        const normalized = fullPath.replaceAll("\\", "/");
        if (normalized.endsWith("libs/ui/icons.ts")) continue;
        const content = fs.readFileSync(fullPath, "utf8");
        for (const match of content.matchAll(tokenRe)) {
          tokens.add(match[1]!);
        }
      }
    }
  }

  for (const root of SCAN_ROOTS) {
    walk(root);
  }
  return tokens;
}

/**
 * 从 react-icons 家族的 `index.d.ts` 中快速读取导出图标列表，避免加载未使用的庞大家族模块。
 */
function listFamilyExports(familyDir: string): string[] | null {
  const dtsPath = path.join(familyDir, "index.d.ts");
  if (!fs.existsSync(dtsPath)) return null;
  const content = fs.readFileSync(dtsPath, "utf8");
  const names: string[] = [];
  for (const match of content.matchAll(/export declare const ([A-Za-z0-9_]+):/g)) {
    names.push(match[1]!);
  }
  return names;
}

/**
 * Extracts pruned SVG icons from react-icons package and generates full TypeScript `IconName` union.
 * - Full `IconName` union is always preserved in `libs/ui/icons.ts` (zero `type-check` breakage).
 * - Only SVG files referenced by repo UI/plugins/static assets (+ explicit dynamic icons + full `lu` family)
 *   are rendered into `ICONS_DIR`, cutting embedded assets from ~49,500 SVGs (37.5 MB) to ~1,820 SVGs (~0.7 MB).
 */
export async function extractIcons(): Promise<void> {
  if (fs.existsSync(ICONS_DIR)) {
    console.info("Icons already extracted, skipping...");
    return;
  }

  console.info("Extracting Pruned Harbor Lite SVG Icons...");
  console.time("Lazy Icons");

  fs.mkdirSync(ICONS_DIR, { recursive: true });

  const referencedTokens = collectReferencedIconTokens();
  let tsFile = "// This file is generated on build, do not edit.\nexport type IconName =";
  const reactIconsPath = path.join(NODE_MODULES_DIR, "react-icons");
  const entries = fs.readdirSync(reactIconsPath).sort();

  let extractedCount = 0;
  let skippedFamilies = 0;

  for (const entry of entries) {
    const entryPath = path.join(reactIconsPath, entry);
    const isDir = fs.statSync(entryPath).isDirectory();

    if (!isDir || entry === "lib") {
      continue;
    }

    // 始终保留完整 TS 联合类型，确保 type-check 与动态类型引用零破坏
    tsFile += `\n  | keyof typeof import("react-icons/${entry}")`;

    const keepFullFamily = FULL_KEEP_FAMILIES.has(entry);
    const declaredExports = keepFullFamily ? null : listFamilyExports(entryPath);

    let neededNames: Set<string> | null = null;
    if (!keepFullFamily && declaredExports !== null) {
      const matched = declaredExports.filter((name) => referencedTokens.has(name));
      if (matched.length === 0) {
        skippedFamilies++;
        continue;
      }
      neededNames = new Set(matched);
    }

    const family = await import(`react-icons/${entry}`);
    let familyExtracted = 0;
    for (const [name, ElementConstructor] of Object.entries(family)) {
      if (typeof ElementConstructor !== "function") {
        continue;
      }
      if (!keepFullFamily) {
        if (neededNames ? !neededNames.has(name) : !referencedTokens.has(name)) {
          continue;
        }
      }
      const element = ElementConstructor({ size: "1em" });
      const svg = renderToStaticMarkup(element);
      if (!svg.startsWith("<svg")) {
        throw new Error(`Invalid SVG: ${svg}`);
      }
      fs.writeFileSync(path.join(ICONS_DIR, `${name}.svg`), svg);
      extractedCount++;
      familyExtracted++;
    }

    if (familyExtracted > 0) {
      console.info(
        `  [icons] ${entry}: ${familyExtracted} SVG${familyExtracted !== 1 ? "s" : ""}${
          keepFullFamily ? " (full family)" : ""
        }`,
      );
    }
  }

  tsFile += ";\n";
  fs.writeFileSync("./libs/ui/icons.ts", tsFile);

  console.info(
    `[Harbor Lite] Extracted ${extractedCount} SVGs (skipped ${skippedFamilies} unused families; full families: ${[...FULL_KEEP_FAMILIES].join(", ")})`,
  );
  console.timeEnd("Lazy Icons");
}

import Sandbox from "@nyariv/sandboxjs";

/** Sandbox with `CanvasRenderingContext2D` whitelisted so sandboxed code can draw on a canvas. */
function createCanvasSandbox(): Sandbox {
  const prototypeWhitelist = new Map(Sandbox.SAFE_PROTOTYPES);
  if (typeof CanvasRenderingContext2D !== "undefined") {
    prototypeWhitelist.set(CanvasRenderingContext2D, new Set());
  }
  return new Sandbox({ prototypeWhitelist });
}

const SANDBOX = createCanvasSandbox();

/**
 * Harbor Lite v3: 有界 LRU 缓存（上限 128 条），避免 system-tray / harbor-resources /
 * harbor-title 每次刷新模板时在 Button.svelte 中重复调用 SANDBOX.compile() 产生 V8 AST 堆漂移。
 */
export const SANDBOX_COMPILE_CACHE_MAX = 128;
const compiledCache = new Map<string, SanboxedEval>();

export type SanboxedEval = ReturnType<Sandbox["compile"]>;
export function compileSandboxed(source?: string | null): SanboxedEval | null {
  if (!source) return null;

  const cached = compiledCache.get(source);
  if (cached) {
    // 刷新 LRU 热度顺序
    compiledCache.delete(source);
    compiledCache.set(source, cached);
    return cached;
  }

  try {
    const compiled = SANDBOX.compile(source, true);
    if (compiledCache.size >= SANDBOX_COMPILE_CACHE_MAX) {
      const oldestKey = compiledCache.keys().next().value;
      if (oldestKey !== undefined) {
        compiledCache.delete(oldestKey);
      }
    }
    compiledCache.set(source, compiled);
    return compiled;
  } catch (e) {
    console.error("Error compiling code:", e);
    return null;
  }
}

export function getCompiledSandboxCacheSize(): number {
  return compiledCache.size;
}

export function clearCompiledSandboxCache(): void {
  compiledCache.clear();
}

export function evalSanboxed(executor: SanboxedEval | null, scope: Record<string, any>): unknown {
  if (!executor) return null;
  try {
    return executor({ ...scope }).run();
  } catch (error) {
    console.error("Error executing sandboxed code:", error);
    return null;
  }
}

export function evalToStr(content: unknown): string {
  switch (typeof content) {
    case "string":
      return content;
    case "number":
    case "boolean":
    case "bigint":
      return String(content);
    case "object":
      if (content === null) return "";
      if (Array.isArray(content)) return content.map(evalToStr).join("");
      return "";
    default:
      return "";
  }
}

export function getSystemTokens(computed: CSSStyleDeclaration) {
  return {
    accentLightestColor: computed.getPropertyValue("--system-accent-lightest-color"),
    accentLighterColor: computed.getPropertyValue("--system-accent-lighter-color"),
    accentLightColor: computed.getPropertyValue("--system-accent-light-color"),
    accentColor: computed.getPropertyValue("--system-accent-color"),
    accentDarkColor: computed.getPropertyValue("--system-accent-dark-color"),
    accentDarkerColor: computed.getPropertyValue("--system-accent-darker-color"),
    accentDarkestColor: computed.getPropertyValue("--system-accent-darkest-color"),
  };
}

export function getThemeTokens(computed: CSSStyleDeclaration) {
  return {
    foregroundColor: computed.getPropertyValue("--slu-std-fg-color"),
    foregroundSecondaryColor: computed.getPropertyValue("--slu-std-fg-secondary-color"),
    foregroundMutedColor: computed.getPropertyValue("--slu-std-fg-muted-color"),
    foregroundDisabledColor: computed.getPropertyValue("--slu-std-fg-disabled-color"),
    backgroundColor: computed.getPropertyValue("--slu-std-bg-color"),
  };
}

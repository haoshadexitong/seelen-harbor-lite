import type { SupportedLanguagesCode } from "@seelen-ui/lib";
import i18n from "i18next";
import yaml from "js-yaml";
import { initReactI18next } from "react-i18next";

i18n.use(initReactI18next).init(
  {
    lng: "en",
    fallbackLng: "en",
    interpolation: {
      escapeValue: false,
    },
    resources: {},
  },
  undefined,
);

async function loadTranslations() {
  // Harbor Lite: 仅打包英文、简体中文与繁体中文（其余未用语言统一回退至 en），
  // 减少 ~1.55 MB 冗余 JS 体积并避免启动时同步解析 72 份 YAML。
  const translations: Partial<Record<SupportedLanguagesCode, { default: string }>> = {
    en: await import("./translations/en.yml"),
    "zh-CN": await import("./translations/zh-CN.yml"),
    "zh-TW": await import("./translations/zh-TW.yml"),
  };

  for (const [key, value] of Object.entries(translations)) {
    if (!value) continue;
    i18n.addResourceBundle(key, "translation", yaml.load(value.default));
  }
}

await loadTranslations();
export default i18n;

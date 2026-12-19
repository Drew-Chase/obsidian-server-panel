import i18n from "i18next";
import LanguageDetector from "i18next-browser-languagedetector";
import { initReactI18next } from "react-i18next";
import de from "./locales/de.json";
import en from "./locales/en.json";
import es from "./locales/es.json";
import fr from "./locales/fr.json";

export const LANGUAGES = [
  { code: "en", label: "English" },
  { code: "es", label: "Español" },
  { code: "de", label: "Deutsch" },
  { code: "fr", label: "Français" },
] as const;

export const LANGUAGE_PICKER_ENABLED = false;

const RESOURCES = {
  en: { translation: en },
  es: { translation: es },
  de: { translation: de },
  fr: { translation: fr },
};

const ENABLED_LANGUAGES = LANGUAGE_PICKER_ENABLED ? LANGUAGES : LANGUAGES.slice(0, 1);

i18n.on("languageChanged", (language) => {
  document.documentElement.lang = language;
});

// Without the picker the detector stays off, so a saved choice in localStorage is neither applied nor overwritten.
if (LANGUAGE_PICKER_ENABLED) i18n.use(LanguageDetector);

void i18n.use(initReactI18next).init({
  resources: Object.fromEntries(ENABLED_LANGUAGES.map(({ code }) => [code, RESOURCES[code]])),
  supportedLngs: ENABLED_LANGUAGES.map((language) => language.code),
  lng: LANGUAGE_PICKER_ENABLED ? undefined : "en",
  fallbackLng: "en",
  load: "languageOnly",
  interpolation: { escapeValue: false },
  detection: {
    order: ["localStorage", "navigator"],
    lookupLocalStorage: "obsidian.language",
    caches: ["localStorage"],
  },
});

export default i18n;

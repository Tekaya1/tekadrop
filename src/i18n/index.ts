import { isPhone } from "@/services/transport";
import type { Language } from "@/types";
import { en, type Key } from "./en";
import { fr } from "./fr";

export type { Key };
type Params = Record<string, string | number>;
/** Keys that exist as "_one" and "_other". */
export type PluralKey = Key extends infer K ? (K extends `${infer Base}_one` ? Base : never) : never;

const locales: Record<Language, string> = { en: "en-GB", fr: "fr-FR" };
/** The texts speak of a computer; on a phone they speak of a phone. */
const onPhone = (table: Record<Key, string>): Record<Key, string> =>
  Object.fromEntries(
    Object.entries(table).map(([key, text]) => [
      key,
      text.replace(/this computer/g, "this phone").replace(/cet ordinateur/g, "ce téléphone").replace(/Cet ordinateur/g, "Ce téléphone"),
    ]),
  ) as Record<Key, string>;
const texts: Record<Language, Record<Key, string>> = isPhone ? { en: onPhone(en), fr: onPhone(fr) } : { en, fr };

export function translator(language: Language) {
  const locale = locales[language];
  const table = texts[language];
  const plural = new Intl.PluralRules(locale);
  const number = new Intl.NumberFormat(locale, { maximumFractionDigits: 1 });
  const whole = new Intl.NumberFormat(locale, { maximumFractionDigits: 0 });
  const time = new Intl.DateTimeFormat(locale, { hour: "2-digit", minute: "2-digit" });
  const date = new Intl.DateTimeFormat(locale, { day: "numeric", month: "short", year: "numeric" });

  const fill = (text: string, params: Params) =>
    text.replace(/\{(\w+)\}/g, (all, name: string) => String(params[name] ?? all));
  const t = (key: Key, params: Params = {}) => fill(table[key], params);

  return {
    t,
    /** Picks the singular or plural text and formats the number. */
    n(key: PluralKey, count: number) {
      const form = plural.select(count) === "one" ? "one" : "other";
      return fill(table[`${key}_${form}` as Key], { count: number.format(count) });
    },
    bytes(value: number) {
      const units = language === "fr" ? ["o", "Ko", "Mo", "Go", "To"] : ["B", "KB", "MB", "GB", "TB"];
      let unit = 0;
      while (value >= 1024 && unit < units.length - 1) {
        value /= 1024;
        unit++;
      }
      return `${(unit === 0 || value >= 100 ? whole : number).format(value)}\u00a0${units[unit]}`;
    },
    /** "8 s", "3 min 20 s", "2 h 5 min". */
    duration(seconds: number) {
      const s = Math.max(0, Math.round(seconds));
      if (s < 60) return t("time.seconds", { s });
      if (s < 3600) return t("time.minutes", { m: Math.floor(s / 60), s: s % 60 });
      return t("time.hours", { h: Math.floor(s / 3600), m: Math.floor((s % 3600) / 60) });
    },
    /** "14:05" today, "Yesterday 14:05", or a date. */
    when(ms: number, now = new Date()) {
      const at = new Date(ms);
      const midnight = new Date(now.getFullYear(), now.getMonth(), now.getDate());
      const before = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
      if (at >= midnight) return time.format(at);
      if (at >= before) return `${t("common.yesterday")} ${time.format(at)}`;
      return date.format(at);
    },
  };
}
export type I18n = ReturnType<typeof translator>;

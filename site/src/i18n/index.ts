// Page languages: the same eight as the README and the app.
// A new language = a file here with every key of `en.ts` + a row in `locales`.
import en from "./en";
import ru from "./ru";
import de from "./de";
import es from "./es";
import fr from "./fr";
import ptBR from "./pt-BR";
import zhCN from "./zh-CN";
import ja from "./ja";

export type Strings = typeof en;

/** `path` is the URL segment; English lives at the root. */
export const locales = [
    { tag: "en", path: "", name: "English", strings: en },
    { tag: "ru", path: "ru", name: "Русский", strings: ru },
    { tag: "de", path: "de", name: "Deutsch", strings: de },
    { tag: "es", path: "es", name: "Español", strings: es },
    { tag: "fr", path: "fr", name: "Français", strings: fr },
    { tag: "pt-BR", path: "pt-br", name: "Português (Brasil)", strings: ptBR },
    { tag: "zh-CN", path: "zh-cn", name: "简体中文", strings: zhCN },
    { tag: "ja", path: "ja", name: "日本語", strings: ja },
] satisfies { tag: string; path: string; name: string; strings: Strings }[];

export type Locale = (typeof locales)[number];

export const localeUrl = (l: Locale) => (l.path ? `/${l.path}/` : "/");

const NBSP = "\u00a0";
/** Places where a line must not break: after short Russian words and in «что-то»,
 *  before French punctuation. */
const typography: Record<string, (s: string) => string> = {
    ru: (s) => s.replace(/(?<=^|[\s«])([вксуоиая]|на|по|за|из|не|до|от|со|для|под|при) /giu, `$1${NBSP}`).replace(/-(?=то(?!\p{L}))/gu, "\u2011"),
    fr: (s) => s.replace(/ (?=[?!:;»])/g, NBSP).replace(/(\d) (?=\d)/g, `$1${NBSP}`),
};

/** Walks `value` next to `base` (English): `astro build` does not type-check,
 *  so a missing key or list item fails the build here instead of rendering blank. */
function prepare<T>(value: T, base: T, tag: string, key = ""): T {
    if (typeof base === "string") {
        if (typeof value !== "string" || !value) throw new Error(`i18n: ${tag} has no "${key}"`);
        return (typography[tag]?.(value) ?? value) as T;
    }
    const v = (value ?? {}) as Record<string, unknown>;
    const b = base as Record<string, unknown>;
    const extra = Object.keys(v).find((k) => !(k in b));
    if (extra) throw new Error(`i18n: ${tag} has an unknown "${key}.${extra}"`);
    const entries = Object.keys(b).map((k) => [k, prepare(v[k], b[k], tag, key ? `${key}.${k}` : k)] as const);
    return (Array.isArray(base) ? entries.map((e) => e[1]) : Object.fromEntries(entries)) as T;
}

export const stringsFor = (l: Locale): Strings => prepare<Strings>(l.strings, en, l.tag);

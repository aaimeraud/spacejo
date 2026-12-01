import { THEME_KEY } from "./config";
import type { KeyValueStorage } from "./session";

/** Thème clair ou sombre, appliqué par l'attribut `data-theme` de <html> que lit styles.css. */
export type Theme = "light" | "dark";

/** Thème choisi explicitement, ou `null` s'il faut suivre le système. */
export function storedTheme(storage: KeyValueStorage): Theme | null {
  try {
    const value = storage.getItem(THEME_KEY);
    return value === "light" || value === "dark" ? value : null;
  } catch {
    return null;
  }
}

/** Thème à afficher : le choix gardé, sinon celui du système. */
export function resolveTheme(stored: Theme | null, systemPrefersLight: boolean): Theme {
  return stored ?? (systemPrefersLight ? "light" : "dark");
}

/** Garde le choix explicite, qui l'emporte sur le système ; stockage indisponible : il vaut pour cette visite. */
export function saveTheme(storage: KeyValueStorage, theme: Theme): void {
  try {
    storage.setItem(THEME_KEY, theme);
  } catch {}
}

/** Applique le thème à la page (lu par styles.css), et colore la barre du navigateur (et la barre d'état de
 * l'application installée) comme le fond. */
export function applyTheme(theme: Theme): void {
  document.documentElement.dataset.theme = theme;
  document.querySelector('meta[name="theme-color"]')?.setAttribute("content", THEME_BACKGROUND[theme]);
}

/** Couleur du fond de chaque thème (mêmes valeurs que `--bg` dans styles.css). */
const THEME_BACKGROUND: Record<Theme, string> = { dark: "#000000", light: "#ebebeb" };

/** Thème affiché en ce moment (celui appliqué à <html>). */
export function currentTheme(): Theme {
  return document.documentElement.dataset.theme === "light" ? "light" : "dark";
}

/** Au démarrage : applique le thème, puis suit les changements du système tant que rien n'est choisi. */
export function initTheme(): void {
  const media = window.matchMedia("(prefers-color-scheme: light)");
  applyTheme(resolveTheme(storedTheme(window.localStorage), media.matches));
  media.addEventListener("change", (event) => {
    if (storedTheme(window.localStorage) === null) applyTheme(event.matches ? "light" : "dark");
  });
}

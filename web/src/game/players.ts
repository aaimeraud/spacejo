/** Initiale d'un nom pour son avatar : le premier caractère, en majuscule (`Array.from` garde un emoji entier). */
export function initial(name: string): string {
  return (Array.from(name.trim())[0] ?? "?").toLocaleUpperCase("fr");
}

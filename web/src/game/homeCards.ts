import { CARD_MAX_VALUE, CARD_MIN_VALUE, HOME_CARD_COUNT } from "../config";

/** Éventail décoratif de l'accueil : `count` valeurs de cartes différentes, tirées au hasard à chaque visite, de la
 * plus petite à la plus grande (de la meilleure carte à la pire). Aucun rapport avec le mélange du paquet, fait par
 * le serveur. Tirage sans remise par un mélange de Fisher-Yates partiel. `random` renvoie un nombre dans [0, 1[. */
export function randomHomeCards(random: () => number = Math.random, count = HOME_CARD_COUNT): number[] {
  const values: number[] = [];
  for (let value = CARD_MIN_VALUE; value <= CARD_MAX_VALUE; value += 1) values.push(value);
  const picked = Math.min(count, values.length);
  for (let i = 0; i < picked; i += 1) {
    const j = i + Math.floor(random() * (values.length - i));
    [values[i], values[j]] = [values[j] ?? 0, values[i] ?? 0];
  }
  return values.slice(0, picked).sort((a, b) => a - b);
}

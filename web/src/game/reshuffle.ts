import type { GameView } from "../api/types";

/** La pioche vient-elle d'être refaite avec la défausse (réglage `empty_pile` = `ReshuffleDiscard`) entre ces deux
 * vues ? Le serveur ne l'annonce pas : pendant une même manche, la pioche ne fait que diminuer, sauf justement à ce
 * moment-là. Une nouvelle manche redistribue la pioche : ce n'est pas un remélange. */
export function pileReshuffled(previous: GameView | null, next: GameView): boolean {
  if (previous === null) return false;
  if (previous.round !== next.round || previous.phase === "Lobby") return false;
  return next.draw_pile_count > previous.draw_pile_count;
}

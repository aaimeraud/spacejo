import { NAMED_PLAYER_MESSAGES, PLAYER_THEMES, type PlayerMessages } from "./config";

/** Messages de début et de fin de partie du joueur d'après son nom (sans tenir compte des majuscules ni des espaces
 * autour), ou `null` : seuls les joueurs à thème en ont. Les textes vivent dans `PLAYER_THEMES` (config.ts). */
export function playerMessagesFor(name: string): PlayerMessages | null {
  const id = NAMED_PLAYER_MESSAGES[name.trim().toLocaleLowerCase("fr")];
  return id === undefined ? null : PLAYER_THEMES[id].messages;
}

/** Durée d'affichage du bandeau de début, en millisecondes (il se ferme aussi d'un clic). */
export const START_MESSAGE_MS = 6000;

/** Message de fin de partie pour le joueur `me`, d'après les identifiants des gagnants (`view.winners`). Absent de la
 * liste, il a perdu (même éliminé ou parti) ; avec plusieurs gagnants, la victoire est partagée. */
export function endGameMessage(messages: PlayerMessages, me: number, winners: readonly number[]): string {
  if (!winners.includes(me)) return messages.loser;
  return winners.length > 1 ? messages.sharedWinner : messages.winner;
}

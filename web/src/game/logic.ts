import type { Action, GameView, PlayerView, PresenceEntry, PresenceInfo, PublicSlot } from "../api/types";
import { INITIAL_REVEALS } from "../config";

/** Ce que fait un clic sur une carte de sa grille, quand on a une carte de la pioche en main. */
export type HeldMode = "swap" | "reveal";

/** Case (colonne, ligne) de la grille d'un joueur, ou `undefined` (case absente ou colonne retirée). */
export function slotAt(
  player: PlayerView,
  column: number,
  row: number,
): PublicSlot | undefined {
  const col = player.grid[column];
  if (col === undefined || col.kind === "Removed") return undefined;
  return col.slots[row];
}

/** Est-ce mon tour pendant la phase de jeu ? */
export function isMyTurn(view: GameView): boolean {
  return view.phase === "Playing" && view.current_player === view.me;
}

/** La partie attend-elle un geste de MOI ? Sert à l'indicateur « À vous de jouer » (issue #16) : il doit aussi
 * s'allumer pendant la mise en place, où chacun retourne ses cartes sans ordre de tour. */
export function awaitingMe(view: GameView): boolean {
  const me = view.players[view.me];
  if (me === undefined || me.eliminated) return false;
  if (view.phase === "InitialReveal") return me.initial_reveals < INITIAL_REVEALS;
  return isMyTurn(view);
}

/** Suis-je l'hôte de la partie ? */
export function amHost(view: GameView): boolean {
  return view.me === view.host;
}

/** Le joueur `id` est-il connecté ? Sans information de présence, on le suppose connecté. */
export function isConnected(presence: PresenceEntry[], id: number): boolean {
  return presence.find((entry) => entry.player === id)?.connected ?? true;
}

/** Les deux réponses donnent-elles la même présence, la même attente et la même visibilité ? Le polling renvoie ces
 * informations à chaque lecture : les garder telles quelles quand rien n'a changé évite un rendu inutile. */
export function samePresenceInfo(a: PresenceInfo, b: PresenceInfo): boolean {
  const sameWaiting =
    a.waiting === b.waiting ||
    (a.waiting !== null &&
      b.waiting !== null &&
      a.waiting.player === b.waiting.player &&
      a.waiting.seconds_left === b.waiting.seconds_left &&
      a.waiting.missed_turns === b.waiting.missed_turns &&
      a.waiting.max_missed_turns === b.waiting.max_missed_turns);
  return (
    a.public === b.public &&
    sameWaiting &&
    a.presence.length === b.presence.length &&
    a.presence.every(
      (entry, i) => entry.player === b.presence[i]?.player && entry.connected === b.presence[i]?.connected,
    )
  );
}

/** Pourquoi un joueur éliminé ne joue plus : il a abandonné, ou il a manqué trop de tours. */
export function eliminationLabel(player: PlayerView): string {
  return player.abandoned ? "a abandonné" : "éliminé";
}

/** Nom d'un joueur (vide pour `null`, « Joueur N » s'il est inconnu). */
export function playerName(view: GameView, id: number | null): string {
  if (id === null) return "";
  return view.players[id]?.name ?? `Joueur ${id + 1}`;
}

/** Action envoyée par un clic sur la case (colonne, ligne) de SA grille, ou `null` si ce clic ne
 * correspond à rien dans la situation actuelle. Ces aides ne calculent aucun score et ne décident d'aucune règle :
 * le serveur valide tout et renvoie une erreur claire si l'action est refusée. */
export function slotAction(
  view: GameView,
  mode: HeldMode,
  column: number,
  row: number,
): Action | null {
  const me = view.players[view.me];
  if (me === undefined) return null;
  const slot = slotAt(me, column, row);
  if (slot === undefined) return null;
  if (view.phase === "InitialReveal") {
    if (me.initial_reveals >= INITIAL_REVEALS || slot.kind !== "Hidden") return null;
    return { type: "RevealInitial", column, row };
  }
  if (!isMyTurn(view) || view.held === null) return null;
  if (view.held.source === "Pile" && mode === "reveal") {
    return slot.kind === "Hidden"
      ? { type: "DiscardHeldAndReveal", column, row }
      : null;
  }
  return { type: "SwapHeld", column, row };
}

/** Consigne affichée au joueur. */
export function hint(view: GameView, mode: HeldMode): string {
  const me = view.players[view.me];
  switch (view.phase) {
    case "Lobby":
      return amHost(view)
        ? "Attendez les autres joueurs, puis lancez la partie."
        : "En attente du lancement par l'hôte.";
    case "InitialReveal": {
      const left = INITIAL_REVEALS - (me?.initial_reveals ?? 0);
      return left > 0
        ? `Retournez ${left} carte${left > 1 ? "s" : ""} de votre grille.`
        : "En attente des autres joueurs.";
    }
    case "Playing": {
      const last = view.finisher !== null ? " (dernier tour)" : "";
      if (!isMyTurn(view))
        return `C'est au tour de ${playerName(view, view.current_player)}${last}.`;
      if (view.held === null) {
        return `À vous de jouer${last} : piochez une carte ou prenez la carte de la défausse.`;
      }
      if (view.held.source === "Discard") {
        return "Choisissez la carte de votre grille à échanger avec la carte prise sur la défausse.";
      }
      return mode === "swap"
        ? "Choisissez la carte de votre grille à remplacer par la carte piochée."
        : "Choisissez une carte cachée à retourner (la carte piochée va sur la défausse).";
    }
    case "RoundOver":
      return roundOverHint(view);
    case "GameOver":
      return "Partie terminée.";
  }
}

/** Ma place dans le vote de fin de manche :
 * - `decider` : je lance la manche suivante (l'hôte, ou le premier joueur encore en jeu s'il est parti) ;
 * - `voted` : j'ai voté, j'attends que la manche soit lancée ;
 * - `can-vote` : je n'ai pas encore voté (sans vote, je ne serai pas de la manche suivante) ;
 * - `out` : je ne joue plus (éliminé·e ou parti·e). */
export type NextRoundRole = "decider" | "voted" | "can-vote" | "out";

export interface NextRoundStatus {
  role: NextRoundRole;
  /** Nombre de joueurs qui ont voté (sans celui qui décide). */
  votes: number;
  /** Nombre de joueurs qui peuvent voter : joueurs encore en jeu, sans celui qui décide. */
  voters: number;
}

/** Où en est le vote pour la manche suivante (lecture de la vue : c'est le serveur qui compte les votes). */
export function nextRoundStatus(view: GameView): NextRoundStatus {
  const active = view.players.filter((player) => !player.eliminated);
  const voters = active.filter((player) => player.id !== view.next_round_decider).length;
  const votes = view.next_round_votes.length;
  const me = view.players[view.me];
  let role: NextRoundRole;
  if (me === undefined || me.eliminated) role = "out";
  else if (view.next_round_decider === view.me) role = "decider";
  else role = view.next_round_votes.includes(view.me) ? "voted" : "can-vote";
  return { role, votes, voters };
}

/** Consigne de fin de manche, selon ma place dans le vote. */
function roundOverHint(view: GameView): string {
  switch (nextRoundStatus(view).role) {
    case "decider":
      return "Manche terminée. Lancez la manche suivante quand les joueurs ont voté.";
    case "voted":
      return `Vote enregistré : en attente de ${playerName(view, view.next_round_decider)}.`;
    case "can-vote":
      return "Manche terminée. Votez pour jouer la manche suivante.";
    case "out":
      return "Manche terminée.";
  }
}

/** Classement final, du plus petit total au plus grand (simple tri des totaux reçus du serveur). */
export function ranking(view: GameView): PlayerView[] {
  return [...view.players].sort(
    (a, b) => a.total_score - b.total_score || a.id - b.id,
  );
}

/** Texte accessible d'une carte. */
export function slotLabel(
  slot: PublicSlot,
  column: number,
  row: number,
): string {
  const where = `colonne ${column + 1}, ligne ${row + 1}`;
  return slot.kind === "Hidden"
    ? `Carte cachée, ${where}`
    : `Carte ${slot.value}, ${where}`;
}

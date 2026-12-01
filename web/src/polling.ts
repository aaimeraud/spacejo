import type { GameView } from "./api/types";
import { POLL_IDLE_INTERVAL_MS, POLL_INTERVAL_MS, POLL_LIVE_INTERVAL_MS, POLL_LOBBY_INTERVAL_MS } from "./config";

/** Délai avant la prochaine lecture de l'état : court quand il se passe quelque chose à l'écran, long sinon, pour
 * ménager le serveur et la base ; plus long aussi quand le flux d'avis (`live`) apporte déjà les coups
 * (docs/decisions/2026-11-04-mises-a-jour-instantanees.md). `phase` est `null` tant que la partie n'est pas chargée. */
export function pollInterval(hidden: boolean, phase: GameView["phase"] | null, live = false): number {
  if (hidden || phase === "GameOver") return POLL_IDLE_INTERVAL_MS;
  if (live) return POLL_LIVE_INTERVAL_MS;
  if (phase === "Lobby") return POLL_LOBBY_INTERVAL_MS;
  return POLL_INTERVAL_MS;
}

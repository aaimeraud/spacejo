import type { ColumnView, GameView, PlayerView } from "../api/types";
import { OFFICIAL_RULES } from "../rulesInfo";
import type { KeyValueStorage } from "../session";

/** Stockage en mémoire (interface de `localStorage`), avec ses données visibles pour les vérifications. */
export function memoryStorage(): KeyValueStorage & { data: Map<string, string> } {
  const data = new Map<string, string>();
  return {
    data,
    getItem: (key) => data.get(key) ?? null,
    setItem: (key, value) => void data.set(key, value),
    removeItem: (key) => void data.delete(key),
  };
}

/** Colonne présente, de haut en bas ; `null` pour une carte cachée. */
export function column(...values: (number | null)[]): ColumnView {
  return {
    kind: "Present",
    slots: values.map((v) => (v === null ? { kind: "Hidden" } : { kind: "Visible", value: v })),
  };
}

/** Joueur `P<id>` en jeu, mise en place faite, avec une colonne retirée. */
export function player(id: number, overrides: Partial<PlayerView> = {}): PlayerView {
  return {
    id,
    name: `P${id}`,
    total_score: 0,
    initial_reveals: 2,
    missed_turns: 0,
    eliminated: false,
    abandoned: false,
    grid: [column(5, null, null), column(null, null, null), { kind: "Removed" }, column(1, 2, 3)],
    ...overrides,
  };
}

/** Vue d'une partie à 2 joueurs en cours, règles officielles, où c'est mon tour (je suis l'hôte). */
export function baseView(overrides: Partial<GameView> = {}): GameView {
  return {
    me: 0,
    host: 0,
    phase: "Playing",
    round: 1,
    rules: OFFICIAL_RULES,
    players: [player(0), player(1)],
    current_player: 0,
    finisher: null,
    held: null,
    draw_pile_count: 100,
    discard_top: 4,
    discard_count: 1,
    rounds: [],
    winners: [],
    next_round_votes: [],
    next_round_decider: 0,
    ...overrides,
  };
}

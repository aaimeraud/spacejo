import { describe, expect, it } from "vitest";
import type { GameView } from "../api/types";
import { baseView, player } from "../test/fixtures";
import {
  amHost,
  awaitingMe,
  eliminationLabel,
  hint,
  isConnected,
  nextRoundStatus,
  ranking,
  samePresenceInfo,
  slotAction,
  slotLabel,
} from "./logic";

describe("slotAction", () => {
  it("retourne une carte cachée pendant la mise en place", () => {
    const view = baseView({ phase: "InitialReveal", current_player: null, players: [player(0, { initial_reveals: 1 }), player(1)] });
    expect(slotAction(view, "swap", 1, 0)).toEqual({ type: "RevealInitial", column: 1, row: 0 });
    expect(slotAction(view, "swap", 0, 0)).toBeNull();
  });

  it("ne fait rien après les 2 retournements", () => {
    const view = baseView({ phase: "InitialReveal", current_player: null });
    expect(slotAction(view, "swap", 1, 0)).toBeNull();
  });

  it("ne fait rien sans carte en main ou hors de son tour", () => {
    expect(slotAction(baseView(), "swap", 0, 0)).toBeNull();
    const notMine = baseView({ current_player: 1, held: { source: "Pile", value: null } });
    expect(slotAction(notMine, "swap", 0, 0)).toBeNull();
  });

  it("échange ou retourne selon le mode avec une carte piochée", () => {
    const view = baseView({ held: { source: "Pile", value: 7 } });
    expect(slotAction(view, "swap", 0, 0)).toEqual({ type: "SwapHeld", column: 0, row: 0 });
    expect(slotAction(view, "reveal", 0, 1)).toEqual({ type: "DiscardHeldAndReveal", column: 0, row: 1 });
    expect(slotAction(view, "reveal", 0, 0)).toBeNull();
  });

  it("une carte prise sur la défausse s'échange toujours", () => {
    const view = baseView({ held: { source: "Discard", value: 4 } });
    expect(slotAction(view, "reveal", 0, 1)).toEqual({ type: "SwapHeld", column: 0, row: 1 });
  });

  it("une colonne retirée n'est pas jouable", () => {
    const view = baseView({ held: { source: "Pile", value: 7 } });
    expect(slotAction(view, "swap", 2, 0)).toBeNull();
    expect(slotAction(view, "swap", 9, 0)).toBeNull();
  });
});

describe("awaitingMe", () => {
  it("vrai quand c'est mon tour de jouer", () => {
    expect(awaitingMe(baseView())).toBe(true);
    expect(awaitingMe(baseView({ held: { source: "Pile", value: 7 } }))).toBe(true);
  });

  it("faux quand c'est le tour d'un autre joueur", () => {
    expect(awaitingMe(baseView({ current_player: 1 }))).toBe(false);
  });

  it("vrai pendant la mise en place tant qu'il me reste des cartes à retourner", () => {
    const pending = baseView({ phase: "InitialReveal", current_player: null, players: [player(0, { initial_reveals: 1 }), player(1)] });
    expect(awaitingMe(pending)).toBe(true);
    expect(awaitingMe(baseView({ phase: "InitialReveal", current_player: null }))).toBe(false);
  });

  it("faux si je suis éliminé·e, et hors des phases de jeu", () => {
    expect(awaitingMe(baseView({ players: [player(0, { eliminated: true }), player(1)] }))).toBe(false);
    expect(awaitingMe(baseView({ phase: "RoundOver" }))).toBe(false);
    expect(awaitingMe(baseView({ phase: "GameOver" }))).toBe(false);
  });
});

describe("hint", () => {
  it("indique à qui est le tour", () => {
    expect(hint(baseView({ current_player: 1 }), "swap")).toContain("P1");
    expect(hint(baseView(), "swap")).toContain("piochez");
    expect(hint(baseView({ finisher: 1 }), "swap")).toContain("dernier tour");
  });
});

describe("ranking", () => {
  it("trie par total reçu du serveur, puis par ordre d'arrivée", () => {
    const view = baseView({
      players: [player(0, { total_score: 40 }), player(1, { total_score: 12 }), player(2, { total_score: 12 })],
    });
    expect(ranking(view).map((p) => p.id)).toEqual([1, 2, 0]);
  });
});

describe("slotLabel", () => {
  it("décrit la carte sans jamais deviner une valeur cachée", () => {
    expect(slotLabel({ kind: "Hidden" }, 0, 2)).toBe("Carte cachée, colonne 1, ligne 3");
    expect(slotLabel({ kind: "Visible", value: -2 }, 3, 0)).toBe("Carte -2, colonne 4, ligne 1");
  });
});

describe("vote pour la manche suivante", () => {
  const roundOver = (overrides: Partial<GameView> = {}) =>
    baseView({ phase: "RoundOver", current_player: null, players: [player(0), player(1), player(2)], ...overrides });

  it("l'hôte décide ; les autres votent puis attendent", () => {
    expect(nextRoundStatus(roundOver()).role).toBe("decider");
    expect(nextRoundStatus(roundOver({ me: 1 })).role).toBe("can-vote");
    expect(nextRoundStatus(roundOver({ me: 1, next_round_votes: [1] })).role).toBe("voted");
    expect(hint(roundOver({ me: 1, next_round_votes: [1] }), "swap")).toContain("en attente de P0");
  });

  it("compte les votes parmi les joueurs encore en jeu, sans celui qui décide", () => {
    const view = roundOver({ next_round_votes: [2], players: [player(0), player(1), player(2), player(3, { eliminated: true })] });
    expect(nextRoundStatus(view)).toEqual({ role: "decider", votes: 1, voters: 2 });
  });

  it("un joueur éliminé ne vote pas", () => {
    const view = roundOver({ me: 2, players: [player(0), player(1), player(2, { eliminated: true })] });
    expect(nextRoundStatus(view).role).toBe("out");
  });
});

describe("petites aides", () => {
  it("reconnaît l'hôte", () => {
    expect(amHost(baseView())).toBe(true);
    expect(amHost(baseView({ me: 1 }))).toBe(false);
  });

  it("suppose connecté un joueur sans information de présence", () => {
    const presence = [{ player: 1, connected: false }];
    expect(isConnected(presence, 1)).toBe(false);
    expect(isConnected(presence, 0)).toBe(true);
  });

  it("dit pourquoi un joueur ne joue plus", () => {
    expect(eliminationLabel(player(0, { eliminated: true }))).toBe("éliminé");
    expect(eliminationLabel(player(0, { eliminated: true, abandoned: true }))).toBe("a abandonné");
  });

  it("compare présence, attente et visibilité par leur contenu", () => {
    const waiting = { player: 1, seconds_left: 10, missed_turns: 0, max_missed_turns: 2 };
    const info = { presence: [{ player: 0, connected: true }], waiting, public: false };
    expect(samePresenceInfo(info, { ...info, presence: [{ player: 0, connected: true }], waiting: { ...waiting } })).toBe(true);
    expect(samePresenceInfo(info, { ...info, waiting: { ...waiting, seconds_left: 9 } })).toBe(false);
    expect(samePresenceInfo(info, { ...info, waiting: null })).toBe(false);
    expect(samePresenceInfo(info, { ...info, presence: [{ player: 0, connected: false }] })).toBe(false);
    expect(samePresenceInfo(info, { ...info, public: true })).toBe(false);
  });
});

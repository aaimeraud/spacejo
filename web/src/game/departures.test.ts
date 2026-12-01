import { describe, expect, it } from "vitest";
import type { GameView, PlayerView } from "../api/types";
import { baseView, player } from "../test/fixtures";
import { departureNotices, leftBehind } from "./departures";

/** Joueur nommé ; un joueur qui abandonne est aussi éliminé. */
const named = (id: number, name: string, abandoned = false): PlayerView =>
  player(id, { name, eliminated: abandoned, abandoned });

const view = (phase: GameView["phase"], players: PlayerView[], me = 0): GameView =>
  baseView({ phase, players, me, current_player: null });

describe("messages de départ", () => {
  it("annonce à tous un joueur qui abandonne pendant la partie", () => {
    const before = view("Playing", [named(0, "Alice"), named(1, "Bob"), named(2, "Carla")]);
    const after = view("Playing", [named(0, "Alice"), named(1, "Bob"), named(2, "Carla", true)]);
    expect(departureNotices(before, after)).toEqual(["Carla a abandonné la partie."]);
    expect(departureNotices(after, after)).toEqual([]);
  });

  it("annonce aussi un abandon qui termine la partie", () => {
    const before = view("Playing", [named(0, "Alice"), named(1, "Bob")]);
    const after = view("GameOver", [named(0, "Alice"), named(1, "Bob", true)]);
    expect(departureNotices(before, after)).toEqual(["Bob a abandonné la partie."]);
  });

  it("annonce un joueur qui quitte le salon, même si les places se décalent", () => {
    const before = view("Lobby", [named(0, "Alice"), named(1, "Bob"), named(2, "Carla")]);
    const after = view("Lobby", [named(0, "Alice"), named(1, "Carla")]);
    expect(departureNotices(before, after)).toEqual(["Bob a quitté le salon."]);
  });

  it("distingue deux joueurs du même nom", () => {
    const before = view("Lobby", [named(0, "Alice"), named(1, "Max"), named(2, "Max")]);
    const after = view("Lobby", [named(0, "Alice"), named(1, "Max")]);
    expect(departureNotices(before, after)).toEqual(["Max a quitté le salon."]);
  });

  it("ne dit rien à la première vue, à l'arrivée d'un joueur, ni pour soi-même", () => {
    const lobby = view("Lobby", [named(0, "Alice")]);
    expect(departureNotices(null, lobby)).toEqual([]);
    expect(departureNotices(lobby, view("Lobby", [named(0, "Alice"), named(1, "Bob")]))).toEqual([]);
    const before = view("Playing", [named(0, "Alice"), named(1, "Bob")], 1);
    const after = view("Playing", [named(0, "Alice"), named(1, "Bob", true)], 1);
    expect(departureNotices(before, after)).toEqual([]);
  });
});

describe("manche suivante sans moi", () => {
  it("me renvoie à l'accueil si la manche a été lancée sans mon vote", () => {
    const before = view("RoundOver", [named(0, "Alice"), named(1, "Bob")], 1);
    const after = view("InitialReveal", [named(0, "Alice"), named(1, "Bob", true)], 1);
    expect(leftBehind(before, after)).toBe(true);
    expect(departureNotices(before, after)).toEqual([]);
  });

  it("annonce aux autres les joueurs qui ne rejoignent pas la manche suivante", () => {
    const before = view("RoundOver", [named(0, "Alice"), named(1, "Bob"), named(2, "Carla")]);
    const after = view("InitialReveal", [named(0, "Alice"), named(1, "Bob"), named(2, "Carla", true)]);
    expect(leftBehind(before, after)).toBe(false);
    expect(departureNotices(before, after)).toEqual(["Carla ne joue pas la manche suivante."]);
  });

  it("ne renvoie personne pendant une manche ni à la première vue", () => {
    const players = [named(0, "Alice"), named(1, "Bob", true)];
    expect(leftBehind(null, view("InitialReveal", players, 1))).toBe(false);
    expect(leftBehind(view("Playing", [named(0, "Alice"), named(1, "Bob")], 1), view("Playing", players, 1))).toBe(false);
  });
});

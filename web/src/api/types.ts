export type PenaltyRule = "DoubleUnlessStrictlyLowest" | "DoubleOnlyIfBeaten" | "Disabled";
export type PenaltyScope = "RoundTotal" | "PositiveCardsOnly";
export type FirstPlayerTie = "JoinOrder" | "Random";
export type NextRoundStarter = "Finisher" | "RoundWinner" | "Rotate";
export type EmptyPile = "ReshuffleDiscard" | "EndRound";
export type EndTie = "SharedVictory" | "ExtraRound";
export type DeckSize = "Full" | "Reduced";

/** Réglages d'une partie. Les types de ce fichier suivent docs/CONTRACT.md, référence commune du front et du back. */
export interface Rules {
  penalty: PenaltyRule;
  penalty_scope: PenaltyScope;
  first_player_tie: FirstPlayerTie;
  next_round_starter: NextRoundStarter;
  empty_pile: EmptyPile;
  end_tie: EndTie;
  end_score: number;
  deck: DeckSize;
}

export type Action =
  | { type: "RevealInitial"; column: number; row: number }
  | { type: "DrawFromPile" }
  | { type: "TakeDiscard" }
  | { type: "SwapHeld"; column: number; row: number }
  | { type: "DiscardHeldAndReveal"; column: number; row: number }
  | { type: "NextRound" };

export type PublicSlot = { kind: "Hidden" } | { kind: "Visible"; value: number };

export type ColumnView = { kind: "Present"; slots: PublicSlot[] } | { kind: "Removed" };

export interface PlayerView {
  id: number;
  name: string;
  total_score: number;
  initial_reveals: number;
  /** Tours passés d'affilée pour cause d'absence. */
  missed_turns: number;
  /** Éliminé (trop de tours manqués, ou abandon) : ne joue plus. */
  eliminated: boolean;
  /** A quitté la partie de lui-même (il est aussi éliminé). */
  abandoned: boolean;
  grid: ColumnView[];
}

/** Présence d'un joueur (aucune requête depuis 15 s = absent). */
export interface PresenceEntry {
  player: number;
  connected: boolean;
}

/** Joueur absent qui bloque la partie, et compte à rebours avant que son tour soit passé. */
export interface Waiting {
  player: number;
  seconds_left: number;
  missed_turns: number;
  max_missed_turns: number;
}

/** Champs communs à toutes les réponses qui donnent l'état. */
export interface PresenceInfo {
  presence: PresenceEntry[];
  waiting: Waiting | null;
  /** Partie publique (listée sur l'accueil tant qu'elle est au salon) ou privée. */
  public: boolean;
}

export type Phase = "Lobby" | "InitialReveal" | "Playing" | "RoundOver" | "GameOver";

export interface HeldView {
  source: "Pile" | "Discard";
  value: number | null;
}

export interface PlayerRoundScore {
  player: number;
  raw: number;
  score: number;
  penalized: boolean;
}

export interface RoundResult {
  round: number;
  finisher: number | null;
  scores: PlayerRoundScore[];
}

export interface GameView {
  me: number;
  host: number;
  phase: Phase;
  round: number;
  rules: Rules;
  players: PlayerView[];
  current_player: number | null;
  finisher: number | null;
  held: HeldView | null;
  draw_pile_count: number;
  discard_top: number | null;
  discard_count: number;
  rounds: RoundResult[];
  winners: number[];
  /** Fin de manche : joueurs qui ont voté pour la manche suivante (sans celui qui décide), dans l'ordre d'arrivée. */
  next_round_votes: number[];
  /** Joueur qui lance la manche suivante : l'hôte, ou le premier joueur encore en jeu s'il est parti. */
  next_round_decider: number | null;
}

/** Réponse de `create` et `join`. */
export interface JoinedResponse extends PresenceInfo {
  code: string;
  token: string;
  player_id: number;
  version: number;
  view: GameView;
}

/** Réponse de `rules`, `start`, `action`, `skip` et `visibility`. */
export interface WriteResponse extends PresenceInfo {
  version: number;
  view: GameView;
}

/** Réponse de `state`. */
export type StateResponse =
  | ({ changed: false; version: number } & PresenceInfo)
  | ({ changed: true; version: number; view: GameView } & PresenceInfo);

export interface ErrorBody {
  error: { code: string; message: string };
}

/** Une partie publique au salon, telle que listée par `GET /api/public-games`. */
export interface PublicGame {
  code: string;
  /** Nom de l'hôte. */
  host: string;
  players: number;
  max_players: number;
}

/** Réponse de `public-games`. */
export interface PublicGamesResponse {
  games: PublicGame[];
}

/** Nom d'une réaction (liste fermée `CHAT_REACTIONS` de l'API ; l'emoji est choisi par l'interface). */
export type ReactionName = "heart" | "thumbs_up" | "laugh" | "wow" | "sad" | "pray";

/** La réaction d'un joueur à un message (au plus une par joueur). */
export interface ChatReaction {
  player: number;
  reaction: ReactionName;
}

/** Un message du chat d'une partie. */
export interface ChatMessage {
  /** Numéro croissant, donné par le serveur. */
  id: number;
  player: number;
  /** Nom du joueur au moment de l'envoi. */
  name: string;
  text: string;
  /** Réactions des joueurs, triées par joueur. */
  reactions: ChatReaction[];
}

/** Réponse de `chat` (envoi). */
export interface ChatSent {
  message: ChatMessage;
}

/** Réponse de `messages` (lecture). */
export interface ChatMessages {
  messages: ChatMessage[];
}

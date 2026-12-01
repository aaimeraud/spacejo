export interface GameEventHandlers {
  /** Une nouvelle version de la partie existe. */
  onVersion: (version: number) => void;
  /** Un nouveau message est arrivé dans le chat (son numéro). */
  onChat: (id: number) => void;
  /** Les réactions d'un message du chat ont changé (son numéro). */
  onReaction: (id: number) => void;
  /** Le flux est ouvert (`true`) ou interrompu (`false`, en attendant la reconnexion automatique). */
  onLive: (live: boolean) => void;
}

/** Écoute les avis de changement de la partie `code`, poussés par le serveur (server-sent events, `GET /api/events`,
 * docs/CONTRACT.md) : on relit aussitôt au lieu d'attendre le prochain polling. `EventSource` se reconnecte tout seul
 * si la connexion tombe. Renvoie la fonction qui ferme le flux. Sans `EventSource` (navigateur très ancien, tests),
 * ne fait rien : le polling suffit. */
export function listenGameEvents(code: string, handlers: GameEventHandlers): () => void {
  if (typeof EventSource === "undefined") return () => undefined;
  const source = new EventSource(`/api/events?code=${encodeURIComponent(code)}`);
  source.addEventListener("open", () => handlers.onLive(true));
  source.addEventListener("error", () => handlers.onLive(false));
  source.addEventListener("version", (event) => {
    const version = Number((event as MessageEvent<string>).data);
    if (Number.isInteger(version)) handlers.onVersion(version);
  });
  source.addEventListener("chat", (event) => {
    const id = Number((event as MessageEvent<string>).data);
    if (Number.isInteger(id)) handlers.onChat(id);
  });
  source.addEventListener("reaction", (event) => {
    const id = Number((event as MessageEvent<string>).data);
    if (Number.isInteger(id)) handlers.onReaction(id);
  });
  return () => source.close();
}

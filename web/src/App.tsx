import { useCallback, useEffect, useRef, useState } from "react";
import { ApiError, SpaceJoApi } from "./api/client";
import { listenGameEvents } from "./api/events";
import { pollInterval } from "./polling";
import type { Action, ChatMessage, GameView, JoinedResponse, PresenceInfo, ReactionName, Rules } from "./api/types";
import { MAX_REVEAL_RETRIES, NOTICE_DURATION_MS } from "./config";
import { lastMessageId, mergeMessages, sameMessages } from "./game/chat";
import { departureNotices, leftBehind } from "./game/departures";
import { samePresenceInfo, slotAction } from "./game/logic";
import { codeFromSearch } from "./invite";
import { retryOnConflict } from "./retry";
import { GameBoard } from "./components/GameBoard";
import { playerThemeFor, screenThemeProps } from "./game/cardTheme";
import { Home } from "./components/Home";
import { Lobby } from "./components/Lobby";
import { Toast } from "./components/Toast";
import {
  clearSession,
  forgetSession,
  knownSessions,
  loadSession,
  rememberSession,
  saveSession,
  toSession,
  type KnownSession,
  type Session,
} from "./session";

const api = new SpaceJoApi();

/** Code d'un lien d'invitation (`/?code=…`), lu une fois au chargement de la page. */
const inviteCode = codeFromSearch(window.location.search);

/** Session de départ : celle de l'onglet ; sinon, si le lien d'invitation mène à une partie déjà rejointe sur
 * cet appareil (l'hôte qui ouvre son propre lien, par exemple), on la reprend au lieu de la rejoindre à nouveau. */
function initialSession(): Session | null {
  const current = loadSession(window.sessionStorage);
  if (current !== null || inviteCode === null) return current;
  const known = knownSessions(window.localStorage).find((s) => s.code === inviteCode);
  if (known === undefined) return null;
  const resumed = toSession(known);
  saveSession(window.sessionStorage, resumed);
  return resumed;
}

/** Présence, attente d'un absent et visibilité : reçues ensemble à chaque réponse qui donne l'état. */
const NO_PRESENCE: PresenceInfo = { presence: [], waiting: null, public: false };

/** Application : choisit l'écran selon la session et la phase, et tient l'état reçu du serveur (qui est autoritaire :
 * on n'envoie que des intentions et on affiche la vue renvoyée).
 * - Le code d'un lien d'invitation ne sert qu'une fois : il est retiré de l'adresse, pour qu'un rechargement ou un
 *   retour à l'accueil ne rouvre pas la jonction, et oublié dès qu'on entre dans une partie ou qu'on la quitte.
 * - Le serveur est réveillé dès l'ouverture : l'hébergement gratuit l'endort après 15 minutes sans requête et le
 *   réveil prend environ une minute ; il démarre ainsi pendant qu'on lit l'accueil plutôt qu'au clic sur « Créer ».
 * - La version, la phase et les messages connus sont aussi gardés dans des références : le polling et les actions
 *   les lisent sans être relancés à chaque changement. La dernière vue sert à repérer les départs entre deux vues.
 * - L'écran courant est mis à l'échelle pour occuper exactement la fenêtre, sans défilement ni barre de navigation. */

export function App() {
  const [session, setSession] = useState<Session | null>(initialSession);
  useEffect(() => {
    if (inviteCode !== null) window.history.replaceState(null, "", window.location.pathname);
  }, []);
  const [pendingInvite, setPendingInvite] = useState<string | null>(inviteCode);
  const [notice, setNotice] = useState<string | null>(null);
  const [chat, setChat] = useState<ChatMessage[]>([]);
  const chatRef = useRef<ChatMessage[]>([]);
  const lastViewRef = useRef<GameView | null>(null);
  const [view, setView] = useState<GameView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [presenceInfo, setPresenceInfo] = useState<PresenceInfo>(NO_PRESENCE);
  const [resumable, setResumable] = useState<KnownSession[]>(() => knownSessions(window.localStorage));
  const versionRef = useRef<number | null>(null);
  const phaseRef = useRef<GameView["phase"] | null>(null);
  phaseRef.current = view?.phase ?? null;

  useEffect(() => {
    api.health().catch(() => undefined);
  }, []);

  /** Revient à l'accueil. `forget` : la partie n'est plus proposée à la reprise. */
  const leave = useCallback((forget: boolean) => {
    const current = loadSession(window.sessionStorage);
    if (forget && current !== null) forgetSession(window.localStorage, current.code);
    clearSession(window.sessionStorage);
    setPendingInvite(null);
    versionRef.current = null;
    lastViewRef.current = null;
    setNotice(null);
    chatRef.current = [];
    setChat([]);
    setSession(null);
    setView(null);
    setError(null);
    setPresenceInfo(NO_PRESENCE);
    setResumable(knownSessions(window.localStorage));
  }, []);

  /** Garde l'objet précédent quand rien n'a changé : le polling renvoie ces informations à chaque lecture. */
  const applyPresence = useCallback((info: PresenceInfo) => {
    const next = { presence: info.presence, waiting: info.waiting, public: info.public };
    setPresenceInfo((previous) => (samePresenceInfo(previous, next) ? previous : next));
  }, []);

  /** Applique une vue reçue. Si la manche suivante a commencé sans moi (pas de vote), retour à l'accueil. */
  const applyResponse = useCallback(
    (version: number, next: GameView, info: PresenceInfo) => {
      if (leftBehind(lastViewRef.current, next)) {
        leave(true);
        setNotice("La manche suivante a commencé sans vous : vous n'aviez pas voté pour la jouer.");
        return;
      }
      versionRef.current = version;
      const departures = departureNotices(lastViewRef.current, next);
      if (departures.length > 0) setNotice(departures.join(" "));
      lastViewRef.current = next;
      setView(next);
      applyPresence(info);
    },
    [applyPresence, leave],
  );

  /** Ajoute des messages du chat à ceux déjà connus ; sans nouveauté, ni copie ni nouveau rendu. */
  const addMessages = useCallback((incoming: ChatMessage[]) => {
    if (incoming.length === 0) return;
    const merged = mergeMessages(chatRef.current, incoming);
    if (sameMessages(merged, chatRef.current)) return;
    chatRef.current = merged;
    setChat(merged);
  }, []);

  /** Relit les messages du chat plus récents que le dernier connu, ou les 50 derniers avec `all` (pour voir les
   * réactions des messages déjà connus). Un échec est sans gravité : le polling de l'état s'occupe du réseau ou
   * d'une partie disparue, et la lecture suivante rattrapera les messages. */
  const readChat = useCallback(
    async (current: Session, all = false) => {
      const after = all ? 0 : lastMessageId(chatRef.current);
      await api.messages(current.code, current.token, after).then(
        (response) => addMessages(response.messages),
        () => undefined,
      );
    },
    [addMessages],
  );

  /** Relit l'état ; avec `force`, on redemande la vue complète. */
  const refresh = useCallback(
    async (current: Session, force = false) => {
      const known = force ? undefined : (versionRef.current ?? undefined);
      const response = await api.state(current.code, current.token, known);
      if (response.changed) applyResponse(response.version, response.view, response);
      else applyPresence(response);
    },
    [applyResponse, applyPresence],
  );

  /** Lecture de l'état et du chat tant qu'une session est ouverte : aussitôt qu'un avis du serveur l'annonce
   * (api/events.ts), et par polling à un rythme qui dépend de la phase, de la visibilité de l'onglet et du flux d'avis
   * (polling.ts). Une seule lecture à la fois : un avis arrivé pendant une lecture en relance une juste après. Sans
   * flux d'avis (dont la toute première lecture), les messages du chat et leurs réactions sont relus avec l'état.
   * Un jeton refusé (401) au cours d'une partie veut dire qu'on n'y a plus de place (retiré du salon, ou parti depuis
   * un autre onglet) : retour à l'accueil. Un flux rouvert après une coupure relit tout pour rattraper l'écart. */
  useEffect(() => {
    if (session === null) return;
    let stopped = false;
    let timer: number | undefined;
    let live = false;
    let reading = false;
    let readAgain = false;
    const schedule = () => {
      window.clearTimeout(timer);
      if (!stopped) {
        timer = window.setTimeout(() => void tick(), pollInterval(document.hidden, phaseRef.current, live));
      }
    };
    const tick = async () => {
      if (reading) {
        readAgain = true;
        return;
      }
      reading = true;
      try {
        await Promise.all([refresh(session), live ? undefined : readChat(session, true)]);
        if (!stopped) setError((previous) => (previous?.startsWith("Connexion") ? null : previous));
      } catch (caught) {
        if (stopped) return;
        if (caught instanceof ApiError && (caught.status === 401 || caught.status === 404)) {
          leave(true);
          setError(
            caught.status === 401
              ? "Vous ne faites plus partie de cette partie : l'hôte vous a retiré·e du salon, ou vous l'avez quittée."
              : caught.message,
          );
        } else if (caught instanceof ApiError) {
          setError(`Connexion : ${caught.message}`);
        }
      } finally {
        reading = false;
        if (readAgain && !stopped) {
          readAgain = false;
          void tick();
        } else {
          schedule();
        }
      }
    };
    const closeEvents = listenGameEvents(session.code, {
      onVersion: (version) => {
        if (version !== versionRef.current) {
          window.clearTimeout(timer);
          void tick();
        }
      },
      onChat: (id) => {
        if (id > lastMessageId(chatRef.current)) void readChat(session);
      },
      onReaction: () => void readChat(session, true),
      onLive: (open) => {
        live = open;
        if (open) void tick();
      },
    });
    const onVisibility = () => {
      if (!document.hidden) {
        window.clearTimeout(timer);
        void tick();
      }
    };
    document.addEventListener("visibilitychange", onVisibility);
    void tick();
    return () => {
      stopped = true;
      window.clearTimeout(timer);
      closeEvents();
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [session, refresh, leave, readChat]);

  /** Envoie un message ; `true` s'il est parti. L'erreur (message refusé, trop de messages) s'affiche. */
  const onSend = async (text: string): Promise<boolean> => {
    if (session === null) return false;
    try {
      const response = await api.say(session.code, session.token, text);
      addMessages([response.message]);
      return true;
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : "Message non envoyé.");
      return false;
    }
  };

  /** Pose, change ou retire (`null`) ma réaction à un message. Le message à jour remplace l'ancien aussitôt. */
  const onReact = async (message: number, reaction: ReactionName | null) => {
    if (session === null) return;
    try {
      const response = await api.react(session.code, session.token, message, reaction);
      addMessages([response.message]);
    } catch (caught) {
      setError(caught instanceof ApiError ? caught.message : "Réaction non envoyée.");
    }
  };

  /** Exécute une requête d'écriture et gère les erreurs communes. Un conflit (409) veut dire que l'écran était
   * périmé : on relit l'état complet. */
  const run = useCallback(
    async (task: () => Promise<void>) => {
      setBusy(true);
      setError(null);
      try {
        await task();
      } catch (caught) {
        if (caught instanceof ApiError) {
          setError(caught.message);
          if (caught.isConflict && session !== null) await refresh(session, true).catch(() => undefined);
        } else {
          setError("Erreur inattendue.");
        }
      } finally {
        setBusy(false);
      }
    },
    [refresh, session],
  );

  useEffect(() => {
    if (notice === null) return;
    const timer = window.setTimeout(() => setNotice(null), NOTICE_DURATION_MS);
    return () => window.clearTimeout(timer);
  }, [notice]);

  useEffect(() => {
    if (view?.phase === "GameOver" && session !== null) forgetSession(window.localStorage, session.code);
  }, [view?.phase, session]);

  /** Entre dans une partie créée ou rejointe. Elle est aussi mémorisée sur l'appareil, pour pouvoir y revenir après
   * avoir fermé l'onglet. */
  const startSession = (name: string, r: JoinedResponse) => {
    const created = { code: r.code, token: r.token, playerId: r.player_id };
    saveSession(window.sessionStorage, created);
    rememberSession(window.localStorage, created, name, Date.now());
    applyResponse(r.version, r.view, r);
    setPendingInvite(null);
    setSession(created);
  };

  const onCreate = (name: string, rules: Rules, publicGame: boolean) =>
    void run(async () => {
      startSession(name.trim(), await api.create(name, rules, publicGame));
    });

  const loadPublicGames = useCallback(async () => (await api.publicGames()).games, []);

  const onJoin = (code: string, name: string) =>
    void run(async () => {
      startSession(name.trim(), await api.join(code, name));
    });

  /** Reprend une partie mémorisée : le polling recharge aussitôt la vue complète. */
  const onResume = (known: KnownSession) => {
    const resumed = toSession(known);
    saveSession(window.sessionStorage, resumed);
    versionRef.current = null;
    setSession(resumed);
  };

  const write = (
    send: (s: Session, version: number) => Promise<{ version: number; view: GameView } & PresenceInfo>,
  ) =>
    void run(async () => {
      if (session === null || versionRef.current === null) return;
      const r = await send(session, versionRef.current);
      applyResponse(r.version, r.view, r);
    });

  const onRulesChange = (rules: Rules) =>
    write((s, version) => api.updateRules(s.code, s.token, version, rules));
  const onVisibilityChange = (publicGame: boolean) =>
    write((s, version) => api.setVisibility(s.code, s.token, version, publicGame));
  const onStart = () => write((s, version) => api.start(s.code, s.token, version));
  /** Envoie un coup. Pendant la mise en place, tout le monde retourne en même temps, donc la version change souvent
   * sous nos pieds (409) : on relit l'état et on rejoue, tant que cette carte peut encore être retournée. */
  const onAction = (action: Action) => {
    if (action.type !== "RevealInitial") {
      write((s, version) => api.act(s.code, s.token, version, action));
      return;
    }
    void run(async () => {
      if (session === null) return;
      const r = await retryOnConflict(
        () => api.act(session.code, session.token, versionRef.current ?? 0, action),
        {
          retries: MAX_REVEAL_RETRIES,
          isConflict: (caught) => caught instanceof ApiError && caught.isConflict,
          beforeRetry: async () => {
            const fresh = await api.state(session.code, session.token);
            if (!fresh.changed) return false;
            applyResponse(fresh.version, fresh.view, fresh);
            const still = slotAction(fresh.view, "swap", action.column, action.row);
            return still?.type === "RevealInitial";
          },
        },
      );
      if (r !== null) applyResponse(r.version, r.view, r);
    });
  };
  const onKick = (player: number) => write((s, version) => api.kick(s.code, s.token, version, player));
  /** Quitter : le serveur est prévenu (retiré du salon, ou abandon visible par tous), puis retour à l'accueil.
   * Si l'appel échoue (réseau), on part quand même : l'absence finira par l'éliminer. */
  const onQuit = () => {
    if (session !== null && view !== null && view.phase !== "GameOver") {
      api.leave(session.code, session.token).catch(() => undefined);
    }
    leave(true);
  };
  const onSkip = (player: number) => write((s, version) => api.skip(s.code, s.token, version, player));

  const viewer = view?.players.find((player) => player.id === view?.me);
  const screen = screenThemeProps(viewer === undefined ? null : playerThemeFor(viewer.name));

  return (
    <div className={`app${screen.className}`} style={screen.style}>
      <main className="app-main">
        {notice !== null && <Toast message={notice} info onClose={() => setNotice(null)} />}
        {error !== null && <Toast message={error} onClose={() => setError(null)} />}
        {session === null && (
          <Home
            busy={busy}
            resumable={resumable}
            initialCode={pendingInvite}
            loadPublicGames={loadPublicGames}
            onCreate={onCreate}
            onJoin={onJoin}
            onResume={onResume}
          />
        )}
        {session !== null && view === null && (
          <p className="loading" role="status">
            Chargement de la partie…
          </p>
        )}
        {session !== null && view !== null && view.phase === "Lobby" && (
          <Lobby
            view={view}
            code={session.code}
            isPublic={presenceInfo.public}
            busy={busy}
            presence={presenceInfo.presence}
            onRulesChange={onRulesChange}
            onVisibilityChange={onVisibilityChange}
            onKick={onKick}
            onStart={onStart}
            onLeave={onQuit}
          />
        )}
        {session !== null && view !== null && view.phase !== "Lobby" && (
          <GameBoard
            view={view}
            code={session.code}
            busy={busy}
            presence={presenceInfo.presence}
            waiting={presenceInfo.waiting}
            onAction={onAction}
            onSkip={onSkip}
            onLeave={onQuit}
            chat={chat}
            onSend={onSend}
            onReact={(message, reaction) => void onReact(message, reaction)}
          />
        )}
      </main>
    </div>
  );
}

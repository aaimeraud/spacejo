# Idées hors périmètre

Idées notées pendant le travail, à étudier plus tard.

- Comptes utilisateurs, classement, historique des parties.
- SSE ou WebSocket à la place du polling.
- Reconnexion avancée (changer d'appareil sans perdre son jeton).
- Joueurs automatiques, plus de 4 joueurs.
- Animations plus riches (carte qui vole de la pioche vers la grille).
- Réglage pour décider si les colonnes identiques sont retirées au retournement final (ASSUMPTIONS.md, n° 5).
- Chat au salon (le serveur l'accepte déjà ; seule l'interface manque).
- Réactions rapides dans le chat (« Bien joué ! », émojis) en un clic.
- Rendre muet un joueur dans son propre chat, ou signaler un message (parties publiques).
- Servir la police Inter depuis le site au lieu de Google Fonts (plus d'appel à un service tiers, voir les mentions légales).
- Supprimer automatiquement les parties terminées ou abandonnées après un délai (à annoncer dans les mentions légales).
- Adresse directe vers les mentions légales (par exemple `/mentions-legales`).

## Simplifications repérées, non faites (revue de code de décembre 2026)

- Tutoriel : générer le scénario en Rust (via `apply` et `view_for` sur une donne fixe) et rejouer
  ces vues dans le front, pour supprimer le moteur de règles TypeScript de `web/src/game/tutorialGame.ts`.
- Tutoriel : afficher la grille avec `GridView` et un composant central partagé avec `GameBoard`,
  au lieu d'un rendu à part dans `Tutorial.tsx`.
- Générer `web/src/config.ts` et `OFFICIAL_RULES` à partir des constantes Rust (et vérifier l'écart
  en CI), pour que chaque limite ne soit définie qu'une fois.
- `handlers::handle` renvoie l'avis à diffuser (SSE) au lieu de laisser `server.rs` le deviner en
  relisant la requête et la réponse.
- Base : lire les messages et leurs réactions en une requête (`LEFT JOIN`), ne lire que les champs
  utiles pour `/api/public-games` et pour les vérifications de jeton, sérialiser l'état une seule fois
  à l'écriture (`sqlx::types::Json`).
- Purge des parties expirées : la sortir du chemin des requêtes `create` et `join`, ou la limiter
  à une fois par minute.
- Front : une seule politique de conflit (409) pour `write`, avec une option de nouvel essai, au lieu
  du chemin à part de `RevealInitial`.

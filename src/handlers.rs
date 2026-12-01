//! Les opérations de l'API (docs/CONTRACT.md), indépendantes du serveur HTTP (voir `server`).
//!
//! Rien n'est gardé en mémoire entre deux requêtes : chaque opération charge la partie en base
//! (`load_as_player`), applique l'opération du core, puis sauvegarde avec le verrou optimiste.

use std::collections::HashMap;
use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use spacejo_core::{
    Action, Game, GameError, HOST, MAX_MISSED_TURNS, MAX_PLAYERS, Phase, PlayerId, Rules, view_for,
};

use crate::auth;
use crate::error::ApiError;
use crate::store::{ChatMessage, Record, Store, StoreError};
use crate::stored::StoredGame;

/// Taille maximale d'un corps de requête (16 Kio : largement assez pour nos petits JSON).
pub const MAX_BODY_BYTES: usize = 16 * 1024;
/// Nombre d'essais quand le serveur doit réécrire lui-même après un conflit (création, jonction).
pub const MAX_WRITE_ATTEMPTS: usize = 5;
/// Nom de l'en-tête qui porte le jeton.
pub const TOKEN_HEADER: &str = "X-Player-Token";
/// Un joueur est absent s'il n'a fait aucune requête depuis ce délai (secondes). L'interface interroge
/// le serveur toutes les 2 s : 15 s laissent une marge pour une connexion lente (ASSUMPTIONS.md, n° 18).
pub const PRESENCE_TIMEOUT_SECS: f64 = 15.0;
/// Attente d'« un tour » pour un joueur absent, depuis la dernière modification de la partie
/// (secondes). Passé ce délai, son tour est passé (ASSUMPTIONS.md, n° 19).
pub const ABSENT_TURN_WAIT_SECS: f64 = 45.0;
/// Longueur maximale d'un message du chat, en caractères (après suppression des espaces autour).
pub const MAX_CHAT_CHARS: usize = 200;
/// Nombre maximal de messages renvoyés par `GET /api/messages` (les plus récents).
pub const MAX_CHAT_HISTORY: usize = 50;
/// Réactions possibles aux messages du chat, par leur nom (l'interface affiche l'emoji correspondant) : cœur,
/// pouce levé, rire, surprise, tristesse, merci. Toute autre valeur est refusée (ASSUMPTIONS.md, n° 37).
pub const CHAT_REACTIONS: [&str; 6] = ["heart", "thumbs_up", "laugh", "wow", "sad", "pray"];
/// Le chat d'une partie finie est effacé (messages et réactions) après ce délai : le temps de se dire « bien joué »
/// sur l'écran de fin. Il n'y a pas d'historique des chats (ASSUMPTIONS.md, n° 40).
pub const CHAT_KEPT_AFTER_GAME_OVER: Duration = Duration::from_secs(15 * 60);
/// Une partie sans aucune écriture depuis ce délai (finie, abandonnée, ou salon jamais lancé) est supprimée, avec son
/// chat et sa présence : sans compte ni historique, rien n'a besoin d'être gardé plus longtemps (ASSUMPTIONS.md, n° 41).
pub const GAME_KEPT_WHEN_IDLE: Duration = Duration::from_secs(24 * 60 * 60);
/// Nombre maximal de parties données par `GET /api/public-games` (les plus récentes).
pub const PUBLIC_GAMES_LIMIT: usize = 20;

/// Les routes de l'API. `Hash` : une route sert de clé aux compteurs de `rate_limit`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Endpoint {
    Create,
    Join,
    Rules,
    Start,
    Action,
    Skip,
    State,
    PublicGames,
    Visibility,
    Leave,
    Kick,
    Chat,
    Messages,
    React,
}

impl Endpoint {
    /// Route correspondant à un chemin (`/api/create` → `Create`).
    pub fn from_path(path: &str) -> Option<Endpoint> {
        match path.trim_end_matches('/') {
            "/api/create" => Some(Endpoint::Create),
            "/api/join" => Some(Endpoint::Join),
            "/api/rules" => Some(Endpoint::Rules),
            "/api/start" => Some(Endpoint::Start),
            "/api/action" => Some(Endpoint::Action),
            "/api/skip" => Some(Endpoint::Skip),
            "/api/state" => Some(Endpoint::State),
            "/api/public-games" => Some(Endpoint::PublicGames),
            "/api/visibility" => Some(Endpoint::Visibility),
            "/api/leave" => Some(Endpoint::Leave),
            "/api/kick" => Some(Endpoint::Kick),
            "/api/chat" => Some(Endpoint::Chat),
            "/api/messages" => Some(Endpoint::Messages),
            "/api/react" => Some(Endpoint::React),
            _ => None,
        }
    }

    /// Méthode HTTP attendue par la route : `GET` pour les lectures, `POST` pour le reste.
    pub fn method(self) -> &'static str {
        match self {
            Endpoint::State | Endpoint::PublicGames | Endpoint::Messages => "GET",
            _ => "POST",
        }
    }
}

/// Une requête HTTP réduite à ce dont l'API a besoin.
#[derive(Clone, Debug, Default)]
pub struct ApiRequest {
    pub method: String,
    /// Partie après le `?` de l'URL (vide s'il n'y en a pas).
    pub query: String,
    /// Valeur de l'en-tête `X-Player-Token`, s'il est présent.
    pub token: Option<String>,
    pub body: Vec<u8>,
}

/// Une réponse : statut HTTP et corps JSON.
#[derive(Clone, Debug, PartialEq)]
pub struct ApiResponse {
    pub status: u16,
    pub body: Value,
}

impl ApiResponse {
    fn ok(body: Value) -> Self {
        Self { status: 200, body }
    }
}

impl From<ApiError> for ApiResponse {
    fn from(error: ApiError) -> Self {
        Self {
            status: error.status,
            body: error.body(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateRequest {
    name: String,
    rules: Option<Rules>,
    /// Partie publique (listée sur l'accueil) ; absent = privée.
    public: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JoinRequest {
    code: String,
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RulesRequest {
    code: String,
    expected_version: i32,
    rules: Rules,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StartRequest {
    code: String,
    expected_version: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ActionRequest {
    code: String,
    expected_version: i32,
    action: Action,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SkipRequest {
    code: String,
    expected_version: i32,
    player: PlayerId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VisibilityRequest {
    code: String,
    expected_version: i32,
    public: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LeaveRequest {
    code: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KickRequest {
    code: String,
    expected_version: i32,
    player: PlayerId,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReactRequest {
    code: String,
    /// Numéro du message.
    message: i64,
    /// Nom de la réaction, ou `null` pour la retirer. `Value` plutôt qu'`Option` : le champ est obligatoire (une
    /// `Option` absente vaudrait `None` et retirerait la réaction sans que le client l'ait demandé).
    reaction: Value,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChatRequest {
    code: String,
    text: String,
}

/// Point d'entrée : traite une requête et renvoie toujours une réponse (succès ou erreur).
pub async fn handle(store: &Store, endpoint: Endpoint, request: &ApiRequest) -> ApiResponse {
    let result = if request.method != endpoint.method() {
        Err(ApiError::method_not_allowed())
    } else {
        match endpoint {
            Endpoint::Create => create(store, request).await,
            Endpoint::Join => join(store, request).await,
            Endpoint::Rules => update_rules(store, request).await,
            Endpoint::Start => start(store, request).await,
            Endpoint::Action => action(store, request).await,
            Endpoint::Skip => skip(store, request).await,
            Endpoint::State => state(store, request).await,
            Endpoint::PublicGames => public_games(store, request).await,
            Endpoint::Visibility => visibility(store, request).await,
            Endpoint::Leave => leave(store, request).await,
            Endpoint::Kick => kick(store, request).await,
            Endpoint::Chat => chat(store, request).await,
            Endpoint::Messages => messages(store, request).await,
            Endpoint::React => react(store, request).await,
        }
    };
    match result {
        Ok(response) => response,
        Err(error) => error.into(),
    }
}

/// Crée une partie dont le demandeur est l'hôte. Sans réglages : règles officielles (enregistrées en entier dans
/// la partie). Sans `public` : partie privée, visible de tous seulement si l'hôte le demande. Un code déjà pris
/// (très improbable) est remplacé par un autre tirage.
async fn create(store: &Store, request: &ApiRequest) -> Result<ApiResponse, ApiError> {
    let body: CreateRequest = parse_body(&request.body)?;
    let rules = body.rules.unwrap_or_default();
    let public = body.public.unwrap_or(false);
    let game = Game::new(&body.name, rules, auth::generate_seed()?)?;
    purge_expired(store).await;
    let token = auth::generate_token()?;
    let stored = StoredGame::new(game, vec![auth::hash_token(&token)]);
    let state = encode(&stored)?;

    for _ in 0..MAX_WRITE_ATTEMPTS {
        let code = auth::generate_code()?;
        match store.insert(&code, &state, public).await {
            Ok(record) => {
                let version = record.version;
                let mut body = payload_after_write(store, record, version, &stored, HOST).await?;
                body["code"] = json!(code);
                body["token"] = json!(token);
                body["player_id"] = json!(HOST);
                return Ok(ApiResponse { status: 201, body });
            }
            Err(StoreError::CodeTaken) => continue,
            Err(error) => return Err(storage_error(error)),
        }
    }
    Err(ApiError::internal())
}

/// Ajoute un joueur à la partie. Il ne connaît pas encore la version : en cas d'écriture concurrente (deux
/// joueurs rejoignent en même temps), le serveur relit la partie et réessaie.
async fn join(store: &Store, request: &ApiRequest) -> Result<ApiResponse, ApiError> {
    let body: JoinRequest = parse_body(&request.body)?;
    let code = auth::normalize_code(&body.code)?;
    purge_expired(store).await;
    let token = auth::generate_token()?;
    for _ in 0..MAX_WRITE_ATTEMPTS {
        let (record, mut stored) = load(store, &code).await?;
        let player = stored.game.join(&body.name)?;
        stored.token_hashes.push(auth::hash_token(&token));
        match store
            .save(record.id, &encode(&stored)?, record.version)
            .await
        {
            Ok(version) => {
                let mut body = payload_after_write(store, record, version, &stored, player).await?;
                body["code"] = json!(code);
                body["token"] = json!(token);
                body["player_id"] = json!(player);
                return Ok(ApiResponse::ok(body));
            }
            Err(StoreError::Conflict) => continue,
            Err(error) => return Err(storage_error(error)),
        }
    }
    Err(ApiError::version_conflict())
}

async fn update_rules(store: &Store, request: &ApiRequest) -> Result<ApiResponse, ApiError> {
    let body: RulesRequest = parse_body(&request.body)?;
    write_as_player(
        store,
        request,
        &body.code,
        body.expected_version,
        |game, player| game.update_rules(player, body.rules),
    )
    .await
}

async fn start(store: &Store, request: &ApiRequest) -> Result<ApiResponse, ApiError> {
    let body: StartRequest = parse_body(&request.body)?;
    write_as_player(
        store,
        request,
        &body.code,
        body.expected_version,
        |game, player| game.start(player),
    )
    .await
}

async fn action(store: &Store, request: &ApiRequest) -> Result<ApiResponse, ApiError> {
    let body: ActionRequest = parse_body(&request.body)?;
    write_as_player(
        store,
        request,
        &body.code,
        body.expected_version,
        |game, player| spacejo_core::apply(game, player, body.action),
    )
    .await
}

/// L'hôte passe, sans attendre la fin du délai, le tour du joueur absent qui bloque la partie.
/// Mêmes conséquences qu'un passage automatique : tour manqué compté, élimination au tour de trop.
/// Seul le joueur absent qui bloque la partie peut être passé, jamais un joueur présent.
async fn skip(store: &Store, request: &ApiRequest) -> Result<ApiResponse, ApiError> {
    let body: SkipRequest = parse_body(&request.body)?;
    let (record, mut stored, player) =
        load_as_player(store, request, &body.code, Some(body.expected_version)).await?;
    if player != HOST {
        return Err(GameError::NotHost.into());
    }
    let presence = store.presence(record.id).await.map_err(storage_error)?;
    if blocking_absent_player(&stored.game, &presence) != Some(body.player) {
        return Err(ApiError::player_not_absent());
    }
    stored.game.skip_absent(body.player)?;
    save_as_player(store, record, &stored, player).await
}

/// État de la partie vu par le joueur (polling). Ce polling des joueurs présents fait aussi avancer la partie
/// quand un absent bloque son tour (`skip_absent_player`). Si rien n'a changé depuis `known_version`, la
/// réponse est minimale : sans la vue, mais avec la présence, qui change sans modifier la partie.
async fn state(store: &Store, request: &ApiRequest) -> Result<ApiResponse, ApiError> {
    let mut code = None;
    let mut known_version = None;
    for param in query_params(&request.query, &["code", "known_version"]) {
        match param? {
            ("code", value) => code = Some(auth::normalize_code(value)?),
            (_, value) => {
                let parsed = value
                    .parse::<i32>()
                    .map_err(|_| ApiError::invalid_request("known_version doit être un entier"))?;
                known_version = Some(parsed);
            }
        }
    }
    let code = code.ok_or_else(|| ApiError::invalid_request("paramètre « code » manquant"))?;
    let (record, stored, player) = load_as_player(store, request, &code, None).await?;
    let presence = store
        .touch_presence(record.id, player)
        .await
        .map_err(storage_error)?;
    let (record, stored) = skip_absent_player(store, &code, record, stored, &presence).await?;
    let changed = known_version != Some(record.version);
    let mut body = if changed {
        game_payload(&record, &stored, player, &presence)
    } else {
        status_payload(&record, &stored, &presence)
    };
    body["changed"] = json!(changed);
    Ok(ApiResponse::ok(body))
}

/// L'hôte rend la partie publique ou privée, au salon seulement. La visibilité n'est pas une règle du jeu
/// (elle vit dans la colonne `games.public`, pas dans `Game`) : les vérifications d'hôte et de phase sont donc
/// faites ici, avec les mêmes erreurs que pour les réglages.
async fn visibility(store: &Store, request: &ApiRequest) -> Result<ApiResponse, ApiError> {
    let body: VisibilityRequest = parse_body(&request.body)?;
    let (record, stored, player) =
        load_as_player(store, request, &body.code, Some(body.expected_version)).await?;
    stored.game.require_host(player, Phase::Lobby)?;
    let version = store
        .set_public(record.id, body.public, record.version)
        .await
        .map_err(storage_error)?;
    let record = Record {
        public: body.public,
        ..record
    };
    let body = payload_after_write(store, record, version, &stored, player).await?;
    Ok(ApiResponse::ok(body))
}

/// Un joueur quitte la partie. Au salon, il en est retiré (les joueurs suivants avancent d'une place) ;
/// pendant la partie, il abandonne (éliminé, et signalé à tous). Une partie finie, ou un salon où il est seul,
/// n'est pas modifié. Pas d'`expected_version` : un départ ne doit jamais être refusé parce que la partie vient
/// de changer, donc le serveur relit et réessaie en cas d'écriture concurrente (comme pour la jonction).
async fn leave(store: &Store, request: &ApiRequest) -> Result<ApiResponse, ApiError> {
    let body: LeaveRequest = parse_body(&request.body)?;
    for _ in 0..MAX_WRITE_ATTEMPTS {
        let (record, mut stored, player) = load_as_player(store, request, &body.code, None).await?;
        let in_lobby = stored.game.phase == Phase::Lobby;
        let nothing_to_do =
            stored.game.phase == Phase::GameOver || (in_lobby && stored.game.players.len() <= 1);
        if nothing_to_do {
            return Ok(ApiResponse::ok(json!({ "version": record.version })));
        }
        if in_lobby {
            stored.game.leave_lobby(player)?;
            stored.token_hashes.remove(player);
        } else {
            stored.game.abandon(player)?;
        }
        match store
            .save(record.id, &encode(&stored)?, record.version)
            .await
        {
            Ok(version) => {
                if in_lobby {
                    store
                        .remove_player_presence(record.id, player)
                        .await
                        .map_err(storage_error)?;
                }
                return Ok(ApiResponse::ok(json!({ "version": version })));
            }
            Err(StoreError::Conflict) => continue,
            Err(error) => return Err(storage_error(error)),
        }
    }
    Err(ApiError::version_conflict())
}

/// L'hôte retire un joueur du salon : son jeton et sa présence sont effacés, les joueurs suivants avancent
/// d'une place. Le joueur retiré découvrira au prochain polling que son jeton n'est plus reconnu.
async fn kick(store: &Store, request: &ApiRequest) -> Result<ApiResponse, ApiError> {
    let body: KickRequest = parse_body(&request.body)?;
    let (record, mut stored, host) =
        load_as_player(store, request, &body.code, Some(body.expected_version)).await?;
    stored.game.kick(host, body.player)?;
    stored.token_hashes.remove(body.player);
    let id = record.id;
    let response = save_as_player(store, record, &stored, host).await?;
    store
        .remove_player_presence(id, body.player)
        .await
        .map_err(storage_error)?;
    Ok(response)
}

/// Un joueur envoie un message dans le chat de sa partie. Les messages ne font pas partie de l'état du jeu :
/// la version de la partie ne change pas. Le texte n'est jamais journalisé.
async fn chat(store: &Store, request: &ApiRequest) -> Result<ApiResponse, ApiError> {
    let body: ChatRequest = parse_body(&request.body)?;
    let (record, stored, player) = load_as_player(store, request, &body.code, None).await?;
    let text = clean_message(&body.text)?;
    let name = stored
        .game
        .players
        .get(player)
        .map(|p| p.name.clone())
        .ok_or_else(ApiError::invalid_token)?;
    let message = store
        .insert_message(record.id, player, &name, &text)
        .await
        .map_err(storage_error)?;
    Ok(ApiResponse::ok(
        json!({ "message": message_json(&message) }),
    ))
}

/// Un joueur pose, change ou retire sa réaction à un message du chat de sa partie : `reaction` vaut un nom de
/// `CHAT_REACTIONS`, ou `null` pour la retirer ; tout le reste est refusé. Comme les messages, les réactions ne
/// font pas partie de l'état du jeu : la version de la partie ne change pas.
async fn react(store: &Store, request: &ApiRequest) -> Result<ApiResponse, ApiError> {
    let body: ReactRequest = parse_body(&request.body)?;
    let (record, _, player) = load_as_player(store, request, &body.code, None).await?;
    let reaction = match &body.reaction {
        Value::Null => None,
        Value::String(name) if CHAT_REACTIONS.contains(&name.as_str()) => Some(name.as_str()),
        _ => return Err(ApiError::invalid_reaction()),
    };
    let message = store
        .set_reaction(record.id, body.message, player, reaction)
        .await
        .map_err(storage_error)?
        .ok_or_else(ApiError::message_not_found)?;
    Ok(ApiResponse::ok(
        json!({ "message": message_json(&message) }),
    ))
}

/// Messages du chat plus récents que `after` (paramètre facultatif, 0 par défaut) : au plus `MAX_CHAT_HISTORY`.
async fn messages(store: &Store, request: &ApiRequest) -> Result<ApiResponse, ApiError> {
    let mut code = None;
    let mut after = 0;
    for param in query_params(&request.query, &["code", "after"]) {
        match param? {
            ("code", value) => code = Some(auth::normalize_code(value)?),
            (_, value) => {
                after = value
                    .parse::<i64>()
                    .map_err(|_| ApiError::invalid_request("after doit être un entier"))?;
            }
        }
    }
    let code = code.ok_or_else(|| ApiError::invalid_request("paramètre « code » manquant"))?;
    let (record, _, _) = load_as_player(store, request, &code, None).await?;
    let messages = store
        .messages(record.id, after, MAX_CHAT_HISTORY)
        .await
        .map_err(storage_error)?;
    let messages: Vec<Value> = messages.iter().map(message_json).collect();
    Ok(ApiResponse::ok(json!({ "messages": messages })))
}

/// Ménage des données expirées : parties sans écriture depuis `GAME_KEPT_WHEN_IDLE` (`Store::purge_games`), puis
/// chats des parties finies depuis `CHAT_KEPT_AFTER_GAME_OVER` (`Store::purge_chats`). Le serveur ne lance aucune
/// tâche de fond : ce ménage se fait au passage, à chaque création et jonction de partie (et au démarrage du
/// serveur). Un échec ne bloque ni la création ni la jonction : le ménage sera refait la fois suivante. Rien du
/// contenu effacé n'est journalisé.
pub async fn purge_expired(store: &Store) {
    if let Err(error) = store.purge_games().await {
        let _ = storage_error(error);
        eprintln!("suppression des anciennes parties impossible : elle sera retentée");
    }
    if let Err(error) = store.purge_chats().await {
        let _ = storage_error(error);
        eprintln!("effacement des anciens chats impossible : il sera retenté");
    }
}

/// Texte d'un message, sans les espaces autour : de 1 à `MAX_CHAT_CHARS` caractères, sur une seule ligne et sans
/// caractère de contrôle (retours à la ligne, sonnerie…), qui pourraient casser l'affichage des autres joueurs.
fn clean_message(text: &str) -> Result<String, ApiError> {
    let text = text.trim();
    let length = text.chars().count();
    if length == 0 || length > MAX_CHAT_CHARS || text.chars().any(char::is_control) {
        return Err(ApiError::invalid_message());
    }
    Ok(text.to_string())
}

/// Format JSON d'un message (docs/CONTRACT.md).
fn message_json(message: &ChatMessage) -> Value {
    json!({
        "id": message.id,
        "player": message.player,
        "name": message.name,
        "text": message.text,
        "reactions": message
            .reactions
            .iter()
            .map(|r| json!({ "player": r.player, "reaction": r.reaction }))
            .collect::<Vec<Value>>(),
    })
}

/// Parties publiques que l'on peut rejoindre, pour l'accueil. Sans jeton : on n'y donne que le code, le nom
/// de l'hôte et le nombre de joueurs (aucune carte, aucun jeton). Seul l'hôte présent garde sa partie dans
/// la liste : un salon abandonné disparaît de lui-même. Une partie illisible (format inconnu) est omise.
async fn public_games(store: &Store, request: &ApiRequest) -> Result<ApiResponse, ApiError> {
    if !request.query.is_empty() {
        return Err(ApiError::invalid_request(
            "cette route n'accepte aucun paramètre",
        ));
    }
    let rows = store
        .list_public(PRESENCE_TIMEOUT_SECS, MAX_PLAYERS, PUBLIC_GAMES_LIMIT)
        .await
        .map_err(storage_error)?;
    let games: Vec<Value> = rows
        .into_iter()
        .filter_map(|row| {
            let stored = StoredGame::decode(row.state).ok()?;
            let host = stored.game.players.get(HOST)?;
            Some(json!({
                "code": row.code,
                "host": host.name,
                "players": stored.game.players.len(),
                "max_players": MAX_PLAYERS,
            }))
        })
        .collect();
    Ok(ApiResponse::ok(json!({ "games": games })))
}

/// Parcours commun de `rules`, `start` et `action` : partie chargée pour le joueur (`load_as_player`),
/// opération du core, sauvegarde avec verrou optimiste, puis vue filtrée.
///
/// `operation` est une fermeture (closure) qui reçoit la partie à modifier et le joueur.
/// https://doc.rust-lang.org/stable/book/ch13-01-closures.html
async fn write_as_player<F>(
    store: &Store,
    request: &ApiRequest,
    code: &str,
    expected_version: i32,
    operation: F,
) -> Result<ApiResponse, ApiError>
where
    F: FnOnce(&mut Game, PlayerId) -> Result<(), spacejo_core::GameError>,
{
    let (record, mut stored, player) =
        load_as_player(store, request, code, Some(expected_version)).await?;
    operation(&mut stored.game, player)?;
    save_as_player(store, record, &stored, player).await
}

/// Charge la partie `code` pour le joueur qui envoie la requête, dans cet ordre : code valide, jeton présent,
/// partie existante, jeton reconnu dans CETTE partie, puis, si `expected_version` est donnée, version
/// inchangée. Une version différente (écran périmé ou requête rejouée) est refusée et rien n'est écrit.
async fn load_as_player(
    store: &Store,
    request: &ApiRequest,
    code: &str,
    expected_version: Option<i32>,
) -> Result<(Record, StoredGame, PlayerId), ApiError> {
    let code = auth::normalize_code(code)?;
    let token = require_token(request)?;
    let (record, stored) = load(store, &code).await?;
    let player = identify(&stored, token)?;
    if expected_version.is_some_and(|expected| expected != record.version) {
        return Err(ApiError::version_conflict());
    }
    Ok((record, stored, player))
}

/// Sauvegarde la partie modifiée (verrou optimiste), note la présence du joueur et lui renvoie sa vue.
async fn save_as_player(
    store: &Store,
    record: Record,
    stored: &StoredGame,
    player: PlayerId,
) -> Result<ApiResponse, ApiError> {
    let version = store
        .save(record.id, &encode(stored)?, record.version)
        .await
        .map_err(storage_error)?;
    let body = payload_after_write(store, record, version, stored, player).await?;
    Ok(ApiResponse::ok(body))
}

/// Après une écriture réussie en `version` : note la présence du joueur et construit sa réponse.
async fn payload_after_write(
    store: &Store,
    record: Record,
    version: i32,
    stored: &StoredGame,
    player: PlayerId,
) -> Result<Value, ApiError> {
    let presence = store
        .touch_presence(record.id, player)
        .await
        .map_err(storage_error)?;
    let record = written(record, version);
    Ok(game_payload(&record, stored, player, &presence))
}

/// La partie telle qu'elle est en base juste après une écriture en `version` : la partie vient d'être modifiée.
fn written(record: Record, version: i32) -> Record {
    Record {
        version,
        idle_seconds: 0.0,
        ..record
    }
}

/// Le joueur est-il absent ? (Jamais vu, ou aucune requête depuis `PRESENCE_TIMEOUT_SECS`.)
fn is_absent(presence: &HashMap<usize, f64>, player: PlayerId) -> bool {
    presence
        .get(&player)
        .is_none_or(|&idle| idle > PRESENCE_TIMEOUT_SECS)
}

/// Joueur absent qui bloque la partie : celui dont c'est le tour, ou, pendant la mise en place, le
/// premier qui n'a pas encore retourné ses cartes.
fn blocking_absent_player(game: &Game, presence: &HashMap<usize, f64>) -> Option<PlayerId> {
    game.awaited_players()
        .into_iter()
        .find(|&p| is_absent(presence, p))
}

/// Si un joueur absent bloque la partie depuis plus de `ABSENT_TURN_WAIT_SECS`, passe son tour
/// (et l'élimine au tour manqué de trop). Une seule fois par requête ; en cas d'écriture concurrente,
/// on relit simplement la partie. Le passage est essayé sur une copie : s'il échoue, la partie lue
/// est renvoyée intacte.
async fn skip_absent_player(
    store: &Store,
    code: &str,
    record: Record,
    stored: StoredGame,
    presence: &HashMap<usize, f64>,
) -> Result<(Record, StoredGame), ApiError> {
    if record.idle_seconds < ABSENT_TURN_WAIT_SECS {
        return Ok((record, stored));
    }
    let Some(absent) = blocking_absent_player(&stored.game, presence) else {
        return Ok((record, stored));
    };
    let mut next = stored.clone();
    if next.game.skip_absent(absent).is_err() {
        return Ok((record, stored));
    }
    match store.save(record.id, &encode(&next)?, record.version).await {
        Ok(version) => Ok((written(record, version), next)),
        Err(StoreError::Conflict) => load(store, code).await,
        Err(error) => Err(storage_error(error)),
    }
}

/// Corps commun des réponses qui donnent l'état : `status_payload` plus la vue filtrée du joueur
/// (format : docs/CONTRACT.md).
fn game_payload(
    record: &Record,
    stored: &StoredGame,
    player: PlayerId,
    presence: &HashMap<usize, f64>,
) -> Value {
    let mut body = status_payload(record, stored, presence);
    body["view"] = json!(view_for(&stored.game, player));
    body
}

/// Version, visibilité, présence de chaque joueur et compte à rebours si l'on attend un joueur absent, sans la
/// vue. `presence` vient de `Store::touch_presence`, lue avec la présence du joueur lui-même (un seul
/// aller-retour vers la base).
fn status_payload(record: &Record, stored: &StoredGame, presence: &HashMap<usize, f64>) -> Value {
    let connected: Vec<Value> = (0..stored.game.players.len())
        .map(|p| json!({ "player": p, "connected": !is_absent(presence, p) }))
        .collect();
    let waiting = blocking_absent_player(&stored.game, presence).map(|absent| {
        let left = (ABSENT_TURN_WAIT_SECS - record.idle_seconds)
            .max(0.0)
            .ceil();
        json!({
            "player": absent,
            "seconds_left": left as u64,
            "missed_turns": stored.game.players[absent].missed_turns,
            "max_missed_turns": MAX_MISSED_TURNS,
        })
    });
    json!({
        "version": record.version,
        "public": record.public,
        "presence": connected,
        "waiting": waiting,
    })
}

/// Paramètres `clé=valeur` d'une URL, dans leur ordre. Une clé absente de `allowed` donne une erreur à sa
/// place dans l'ordre, ce qui garde la même erreur qu'une lecture paramètre par paramètre.
fn query_params<'q>(
    query: &'q str,
    allowed: &[&str],
) -> impl Iterator<Item = Result<(&'q str, &'q str), ApiError>> {
    query.split('&').filter(|p| !p.is_empty()).map(move |pair| {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if allowed.contains(&key) {
            Ok((key, value))
        } else {
            Err(ApiError::invalid_request(format!(
                "paramètre inconnu « {key} »"
            )))
        }
    })
}

/// Lit un corps JSON dans le type attendu ; toute erreur (JSON invalide, champ inconnu grâce à
/// `deny_unknown_fields`, champ manquant, valeur d'enum inconnue) devient un `400 invalid_request`.
fn parse_body<T: DeserializeOwned>(body: &[u8]) -> Result<T, ApiError> {
    serde_json::from_slice(body).map_err(ApiError::invalid_request)
}

fn require_token(request: &ApiRequest) -> Result<&str, ApiError> {
    match request.token.as_deref() {
        Some(token) if !token.is_empty() => Ok(token),
        _ => Err(ApiError::missing_token()),
    }
}

/// Joueur correspondant au jeton, dans CETTE partie.
fn identify(stored: &StoredGame, token: &str) -> Result<PlayerId, ApiError> {
    auth::find_player(&stored.token_hashes, token).ok_or_else(ApiError::invalid_token)
}

/// Charge et décode une partie. L'état JSON est déplacé hors du `Record` (`std::mem::take`, sans copie) : le
/// `Record` renvoyé a un `state` vide (`null`). En cas d'état illisible, le journal ne contient que l'identifiant
/// de la partie et la raison, aucune donnée de la partie.
async fn load(store: &Store, code: &str) -> Result<(Record, StoredGame), ApiError> {
    let mut record = store
        .load(code)
        .await
        .map_err(storage_error)?
        .ok_or_else(ApiError::game_not_found)?;
    match StoredGame::decode(std::mem::take(&mut record.state)) {
        Ok(stored) => Ok((record, stored)),
        Err(error) => {
            eprintln!(
                "état illisible pour la partie {}: {}",
                record.id,
                error.message()
            );
            Err(ApiError::new(
                500,
                "unsupported_state_version",
                "Cette partie a été enregistrée dans un format que ce serveur ne sait pas lire.",
            ))
        }
    }
}

fn encode(stored: &StoredGame) -> Result<Value, ApiError> {
    stored.encode().map_err(|_| ApiError::internal())
}

/// Erreur de stockage → erreur HTTP. Le détail technique va au journal, jamais au navigateur ; pour une erreur
/// de base, seul le type d'erreur sqlx est journalisé, jamais les valeurs envoyées.
fn storage_error(error: StoreError) -> ApiError {
    match error {
        StoreError::Conflict => ApiError::version_conflict(),
        StoreError::CodeTaken => ApiError::internal(),
        StoreError::Database(error) => {
            eprintln!(
                "erreur de base de données : {}",
                database_error_kind(&error)
            );
            ApiError::internal()
        }
        StoreError::Poisoned => {
            eprintln!("erreur de stockage en mémoire : verrou empoisonné");
            ApiError::internal()
        }
    }
}

fn database_error_kind(error: &sqlx::Error) -> &'static str {
    match error {
        sqlx::Error::Configuration(_) => "configuration",
        sqlx::Error::Database(_) => "erreur renvoyée par PostgreSQL",
        sqlx::Error::Io(_) => "entrée/sortie réseau",
        sqlx::Error::Tls(_) => "TLS",
        sqlx::Error::PoolTimedOut => "délai d'attente du pool dépassé",
        sqlx::Error::PoolClosed => "pool fermé",
        _ => "autre",
    }
}

//! Parties publiques et privées, avec le stockage en mémoire (docs/CONTRACT.md, `public` et
//! `GET /api/public-games`).
mod common;

use std::time::Duration;

use common::{Client, call, create, create_with, get, join, memory, start, state};
use serde_json::{Value, json};
use spacejo_api::handlers::PRESENCE_TIMEOUT_SECS;
use spacejo_api::{ApiRequest, ApiResponse, Endpoint, Store, handle};
use spacejo_core::MAX_PLAYERS;

/// Liste des parties publiques (réponse 200 attendue).
async fn public_games(store: &Store) -> Vec<Value> {
    let response = get(store, Endpoint::PublicGames, "", None).await;
    assert_eq!(response.status, 200, "{:?}", response.body);
    response.body["games"].as_array().unwrap().clone()
}

/// Crée une partie publique et renvoie son hôte.
async fn create_public(store: &Store, name: &str) -> Client {
    let (host, response) = create_with(store, json!({ "name": name, "public": true })).await;
    assert_eq!(response.body["public"], true);
    host
}

/// La visibilité figure aussi dans les réponses suivantes (jonction, lecture de l'état), et une partie privée
/// n'est jamais listée.
#[tokio::test]
async fn a_game_is_private_by_default() {
    let (store, _) = memory();
    let (host, response) = create(&store, "Alice", None).await;
    assert_eq!(response.body["public"], false);
    let (_, joined) = join(&store, &host.code, "Bob").await;
    assert_eq!(joined.body["public"], false);
    assert_eq!(state(&store, &host).await.body["public"], false);
    assert!(public_games(&store).await.is_empty());
}

#[tokio::test]
async fn a_public_lobby_is_listed_with_its_host_and_player_count() {
    let (store, _) = memory();
    let host = create_public(&store, "Alice").await;
    assert_eq!(state(&store, &host).await.body["public"], true);

    let games = public_games(&store).await;
    assert_eq!(
        games,
        vec![json!({
            "code": host.code,
            "host": "Alice",
            "players": 1,
            "max_players": MAX_PLAYERS,
        })]
    );

    join(&store, &host.code, "Bob").await;
    assert_eq!(public_games(&store).await[0]["players"], 2);
}

/// Une jonction rend la première partie la plus récemment modifiée.
#[tokio::test]
async fn the_list_shows_the_most_recent_games_first() {
    let (store, _) = memory();
    let first = create_public(&store, "Alice").await;
    let second = create_public(&store, "Carla").await;
    join(&store, &first.code, "Bob").await;
    let codes: Vec<Value> = public_games(&store)
        .await
        .iter()
        .map(|game| game["code"].clone())
        .collect();
    assert_eq!(codes, vec![json!(first.code), json!(second.code)]);
}

#[tokio::test]
async fn started_and_full_games_are_not_listed() {
    let (store, _) = memory();
    let started = create_public(&store, "Alice").await;
    join(&store, &started.code, "Bob").await;
    assert_eq!(start(&store, &started).await.status, 200);

    let full = create_public(&store, "Carla").await;
    for i in 1..MAX_PLAYERS {
        join(&store, &full.code, &format!("Joueur {i}")).await;
    }
    assert!(public_games(&store).await.is_empty());
}

/// Quand l'hôte revient (son polling le note présent), la partie réapparaît.
#[tokio::test]
async fn a_lobby_whose_host_left_is_not_listed() {
    let (store, memory) = memory();
    let host = create_public(&store, "Alice").await;
    memory.advance(Duration::from_secs_f64(PRESENCE_TIMEOUT_SECS + 1.0));
    assert!(public_games(&store).await.is_empty());

    state(&store, &host).await;
    assert_eq!(public_games(&store).await.len(), 1);
}

#[tokio::test]
async fn the_list_never_contains_cards_or_tokens() {
    let (store, _) = memory();
    let host = create_public(&store, "Alice").await;
    let response = get(&store, Endpoint::PublicGames, "", None).await;
    let text = response.body.to_string();
    assert!(!text.contains(&host.token));
    assert!(!text.contains("token"));
    assert!(!text.contains("grid"));
}

/// `public` doit être un booléen ; la liste se lit en `GET`, sans paramètre.
#[tokio::test]
async fn invalid_requests_are_refused() {
    let (store, _) = memory();
    let response = call(
        &store,
        Endpoint::Create,
        json!({ "name": "Alice", "public": "oui" }),
        None,
    )
    .await;
    assert_eq!(response.status, 400);
    assert_eq!(response.body["error"]["code"], "invalid_request");

    let post = ApiRequest {
        method: "POST".to_string(),
        ..Default::default()
    };
    assert_eq!(
        handle(&store, Endpoint::PublicGames, &post).await.status,
        405
    );
    let response = get(&store, Endpoint::PublicGames, "limit=1000", None).await;
    assert_eq!(response.status, 400);
    assert_eq!(response.body["error"]["code"], "invalid_request");
}

#[test]
fn the_route_has_its_own_path() {
    assert_eq!(
        Endpoint::from_path("/api/public-games"),
        Some(Endpoint::PublicGames)
    );
}

/// L'hôte (ou un autre joueur) demande à rendre la partie publique ou privée (`POST /api/visibility`).
async fn set_visibility(
    store: &Store,
    client: &Client,
    expected_version: i64,
    public: bool,
) -> ApiResponse {
    call(
        store,
        Endpoint::Visibility,
        json!({ "code": client.code, "expected_version": expected_version, "public": public }),
        Some(&client.token),
    )
    .await
}

/// Une bascule est une écriture comme une autre : la version augmente (les autres joueurs sont prévenus) et
/// ils voient le changement en relisant l'état.
#[tokio::test]
async fn the_host_switches_a_lobby_between_private_and_public() {
    let (store, _) = memory();
    let (host, created) = create(&store, "Alice", None).await;
    assert_eq!(created.body["public"], false);

    let response = set_visibility(&store, &host, 1, true).await;
    assert_eq!(response.status, 200, "{:?}", response.body);
    assert_eq!(response.body["public"], true);
    assert_eq!(response.body["version"], 2);
    assert_eq!(response.body["view"]["phase"], "Lobby");
    assert_eq!(public_games(&store).await.len(), 1);

    let response = set_visibility(&store, &host, 2, false).await;
    assert_eq!(response.status, 200, "{:?}", response.body);
    assert_eq!(response.body["public"], false);
    assert_eq!(response.body["version"], 3);
    assert!(public_games(&store).await.is_empty());

    let (guest, _) = join(&store, &host.code, "Bob").await;
    assert_eq!(set_visibility(&store, &host, 4, true).await.status, 200);
    assert_eq!(state(&store, &guest).await.body["public"], true);
}

/// Un refus n'écrit rien : ni la visibilité ni la version ne changent.
#[tokio::test]
async fn only_the_host_switches_visibility_and_only_in_the_lobby() {
    let (store, _) = memory();
    let (host, _) = create(&store, "Alice", None).await;
    let (guest, _) = join(&store, &host.code, "Bob").await;

    let response = set_visibility(&store, &guest, 2, true).await;
    assert_eq!(response.status, 403);
    assert_eq!(response.body["error"]["code"], "not_host");

    assert_eq!(start(&store, &host).await.status, 200);
    let response = set_visibility(&store, &host, 3, true).await;
    assert_eq!(response.status, 422);
    assert_eq!(response.body["error"]["code"], "wrong_phase");
    let unchanged = state(&store, &host).await;
    assert_eq!(unchanged.body["public"], false);
    assert_eq!(unchanged.body["version"], 3);
}

/// Refusés sans rien écrire : version périmée (écran ancien ou requête rejouée), requête sans jeton, `public`
/// manquant ou mal typé, champ inconnu.
#[tokio::test]
async fn a_stale_or_invalid_visibility_request_writes_nothing() {
    let (store, _) = memory();
    let (host, _) = create(&store, "Alice", None).await;

    let response = set_visibility(&store, &host, 7, true).await;
    assert_eq!(response.status, 409);
    assert_eq!(response.body["error"]["code"], "version_conflict");

    let response = call(
        &store,
        Endpoint::Visibility,
        json!({ "code": host.code, "expected_version": 1, "public": true }),
        None,
    )
    .await;
    assert_eq!(response.status, 401);

    for body in [
        json!({ "code": host.code, "expected_version": 1 }),
        json!({ "code": host.code, "expected_version": 1, "public": "oui" }),
        json!({ "code": host.code, "expected_version": 1, "public": true, "extra": 1 }),
    ] {
        let response = call(&store, Endpoint::Visibility, body, Some(&host.token)).await;
        assert_eq!(response.status, 400, "{:?}", response.body);
    }
    assert!(public_games(&store).await.is_empty());
}

#[test]
fn the_visibility_route_has_its_own_path() {
    assert_eq!(
        Endpoint::from_path("/api/visibility"),
        Some(Endpoint::Visibility)
    );
}

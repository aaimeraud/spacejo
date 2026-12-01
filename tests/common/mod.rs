//! Outils partagés par les tests de l'API.
#![allow(dead_code)]

use serde_json::{Value, json};
use spacejo_api::{ApiRequest, ApiResponse, Endpoint, MemoryStore, Store, handle};

/// Stockage en mémoire neuf.
pub fn store() -> Store {
    Store::Memory(MemoryStore::new())
}

/// Stockage en mémoire neuf, avec un accès direct à ses tables (horloge simulée, état brut).
pub fn memory() -> (Store, MemoryStore) {
    let memory = MemoryStore::new();
    (Store::Memory(memory.clone()), memory)
}

/// Appelle une route avec un corps JSON, comme le ferait le navigateur.
pub async fn call(
    store: &Store,
    endpoint: Endpoint,
    body: Value,
    token: Option<&str>,
) -> ApiResponse {
    let request = ApiRequest {
        method: endpoint.method().to_string(),
        query: String::new(),
        token: token.map(str::to_string),
        body: serde_json::to_vec(&body).unwrap(),
    };
    handle(store, endpoint, &request).await
}

/// Lit une route `GET` avec des paramètres d'URL.
pub async fn get(
    store: &Store,
    endpoint: Endpoint,
    query: &str,
    token: Option<&str>,
) -> ApiResponse {
    let request = ApiRequest {
        method: "GET".to_string(),
        query: query.to_string(),
        token: token.map(str::to_string),
        body: Vec::new(),
    };
    handle(store, endpoint, &request).await
}

/// Un joueur côté client : code, jeton, identifiant.
#[derive(Clone, Debug)]
pub struct Client {
    pub code: String,
    pub token: String,
    pub player_id: u64,
}

/// Crée une partie avec le corps `body` ; renvoie l'hôte et la réponse (201 attendu).
pub async fn create_with(store: &Store, body: Value) -> (Client, ApiResponse) {
    let response = call(store, Endpoint::Create, body, None).await;
    assert_eq!(response.status, 201, "{:?}", response.body);
    let client = Client {
        code: response.body["code"].as_str().unwrap().to_string(),
        token: response.body["token"].as_str().unwrap().to_string(),
        player_id: response.body["player_id"].as_u64().unwrap(),
    };
    (client, response)
}

pub async fn create(store: &Store, name: &str, rules: Option<Value>) -> (Client, ApiResponse) {
    let mut body = json!({ "name": name });
    if let Some(rules) = rules {
        body["rules"] = rules;
    }
    create_with(store, body).await
}

pub async fn join(store: &Store, code: &str, name: &str) -> (Client, ApiResponse) {
    let response = call(
        store,
        Endpoint::Join,
        json!({ "code": code, "name": name }),
        None,
    )
    .await;
    assert_eq!(response.status, 200, "{:?}", response.body);
    let client = Client {
        code: code.to_string(),
        token: response.body["token"].as_str().unwrap().to_string(),
        player_id: response.body["player_id"].as_u64().unwrap(),
    };
    (client, response)
}

/// État de la partie de `client`, lu avec son jeton (`GET /api/state`).
pub async fn state(store: &Store, client: &Client) -> ApiResponse {
    get(
        store,
        Endpoint::State,
        &format!("code={}", client.code),
        Some(&client.token),
    )
    .await
}

/// Version actuelle de la partie, lue avec le jeton d'un joueur.
pub async fn version(store: &Store, client: &Client) -> i64 {
    state(store, client).await.body["version"].as_i64().unwrap()
}

/// Joueur dont c'est le tour, d'après le corps d'une réponse qui contient la vue.
pub fn current_player(body: &Value) -> usize {
    body["view"]["current_player"].as_u64().unwrap() as usize
}

pub async fn start(store: &Store, host: &Client) -> ApiResponse {
    let v = version(store, host).await;
    call(
        store,
        Endpoint::Start,
        json!({ "code": host.code, "expected_version": v }),
        Some(&host.token),
    )
    .await
}

pub async fn act(store: &Store, client: &Client, version: i64, action: Value) -> ApiResponse {
    call(
        store,
        Endpoint::Action,
        json!({ "code": client.code, "expected_version": version, "action": action }),
        Some(&client.token),
    )
    .await
}

/// L'hôte passe le tour d'un joueur absent (`POST /api/skip`).
pub async fn skip(store: &Store, client: &Client, version: i64, player: usize) -> ApiResponse {
    call(
        store,
        Endpoint::Skip,
        json!({ "code": client.code, "expected_version": version, "player": player }),
        Some(&client.token),
    )
    .await
}

/// `client` envoie `text` dans le chat (`POST /api/chat`).
pub async fn say(store: &Store, client: &Client, text: &str) -> ApiResponse {
    call(
        store,
        Endpoint::Chat,
        json!({ "code": client.code, "text": text }),
        Some(&client.token),
    )
    .await
}

/// Partie lancée à deux : Alice (hôte) et Bob.
pub async fn two_players(store: &Store) -> (Client, Client) {
    let (alice, _) = create(store, "Alice", None).await;
    let (bob, _) = join(store, &alice.code, "Bob").await;
    assert_eq!(start(store, &alice).await.status, 200);
    (alice, bob)
}

/// Partie lancée avec les joueurs `names` (le premier est l'hôte), mise en place terminée : chacun a
/// retourné ses deux premières cartes.
pub async fn playing(store: &Store, names: &[&str]) -> Vec<Client> {
    let (host, _) = create(store, names[0], None).await;
    let mut clients = vec![host];
    for name in &names[1..] {
        let (client, _) = join(store, &clients[0].code, name).await;
        clients.push(client);
    }
    assert_eq!(start(store, &clients[0]).await.status, 200);
    for client in &clients {
        for (column, row) in [(0, 0), (0, 1)] {
            let v = version(store, client).await;
            let action = json!({ "type": "RevealInitial", "column": column, "row": row });
            let response = act(store, client, v, action).await;
            assert_eq!(response.status, 200, "{:?}", response.body);
        }
    }
    clients
}

/// Vérifie récursivement qu'aucune case cachée ne porte de valeur dans un JSON de réponse.
pub fn assert_no_hidden_values(value: &Value) {
    match value {
        Value::Object(map) => {
            if map.get("kind") == Some(&json!("Hidden")) {
                assert_eq!(
                    map.len(),
                    1,
                    "case cachée avec des champs en trop : {value}"
                );
            }
            map.values().for_each(assert_no_hidden_values);
        }
        Value::Array(items) => items.iter().for_each(assert_no_hidden_values),
        _ => {}
    }
}

/// Hachages de jetons enregistrés pour une partie (dans l'état brut de la base en mémoire).
pub fn stored_hashes(state: &Value) -> Vec<String> {
    state["token_hashes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h.as_str().unwrap().to_string())
        .collect()
}

//! Présence des joueurs, attente d'un absent et élimination, vues depuis l'API (stockage en mémoire,
//! horloge simulée). Voir ASSUMPTIONS.md, n° 18 à 21.
mod common;

use std::time::Duration;

use common::{Client, act, create, current_player, join, memory, playing, skip, state, version};
use serde_json::{Value, json};
use spacejo_api::handlers::{ABSENT_TURN_WAIT_SECS, PRESENCE_TIMEOUT_SECS};
use spacejo_api::{MemoryStore, Store};

const NAMES: [&str; 3] = ["Alice", "Bob", "Chloé"];

fn secs(value: f64) -> Duration {
    Duration::from_secs_f64(value)
}

async fn poll(store: &Store, client: &Client) -> Value {
    state(store, client).await.body
}

/// La présence n'écrit pas la partie. Un joueur qui ne donne plus de nouvelles devient absent pour les autres,
/// puis présent dès qu'il revient.
#[tokio::test]
async fn polling_marks_players_present_without_changing_the_version() {
    let (store, memory) = memory();
    let (host, _) = create(&store, "Alice", None).await;
    let (bob, _) = join(&store, &host.code, "Bob").await;
    let before = version(&store, &host).await;
    for _ in 0..3 {
        poll(&store, &bob).await;
    }
    assert_eq!(
        version(&store, &host).await,
        before,
        "la présence n'écrit pas la partie"
    );

    memory.advance(secs(PRESENCE_TIMEOUT_SECS + 1.0));
    let body = poll(&store, &host).await;
    assert_eq!(
        body["presence"],
        json!([{ "player": 0, "connected": true }, { "player": 1, "connected": false }])
    );
    poll(&store, &bob).await;
    let body = poll(&store, &host).await;
    assert_eq!(body["presence"][1]["connected"], true);
}

/// Le joueur dont c'est le tour s'en va, les autres continuent d'interroger le serveur :
/// 1. on l'attend, avec un compte à rebours ;
/// 2. un tour d'attente plus tard, le polling d'un joueur présent passe son tour ;
/// 3. les présents jouent jusqu'à ce que ce soit de nouveau son tour ;
/// 4. toujours absent, second tour manqué : il est éliminé ;
/// 5. s'il revient, il voit la partie mais ne peut plus jouer.
#[tokio::test]
async fn an_absent_player_is_waited_for_then_skipped_then_eliminated() {
    let (store, memory) = memory();
    let clients = playing(&store, &NAMES).await;
    let body = poll(&store, &clients[0]).await;
    let absent = current_player(&body);
    let present: Vec<&Client> = clients
        .iter()
        .filter(|c| c.player_id as usize != absent)
        .collect();

    memory.advance(secs(PRESENCE_TIMEOUT_SECS + 1.0));
    for c in &present {
        poll(&store, c).await;
    }
    let body = poll(&store, present[0]).await;
    assert_eq!(body["waiting"]["player"], absent);
    assert_eq!(body["waiting"]["missed_turns"], 0);
    let left = body["waiting"]["seconds_left"].as_u64().unwrap();
    assert!(left > 0 && left as f64 <= ABSENT_TURN_WAIT_SECS, "{left}");
    assert_eq!(current_player(&body), absent, "on l'attend encore");

    memory.advance(secs(ABSENT_TURN_WAIT_SECS));
    for c in &present {
        poll(&store, c).await;
    }
    let body = poll(&store, present[0]).await;
    assert_ne!(current_player(&body), absent, "son tour est passé");
    assert_eq!(body["view"]["players"][absent]["missed_turns"], 1);
    assert_eq!(body["view"]["players"][absent]["eliminated"], false);

    for _ in 0..present.len() {
        let body = poll(&store, present[0]).await;
        let turn = current_player(&body);
        if turn == absent {
            break;
        }
        let player = clients
            .iter()
            .find(|c| c.player_id as usize == turn)
            .unwrap();
        let v = body["version"].as_i64().unwrap();
        assert_eq!(
            act(&store, player, v, json!({ "type": "DrawFromPile" }))
                .await
                .status,
            200
        );
        let v = version(&store, player).await;
        let r = act(
            &store,
            player,
            v,
            json!({ "type": "SwapHeld", "column": 0, "row": 0 }),
        )
        .await;
        assert_eq!(r.status, 200, "{:?}", r.body);
    }
    let body = poll(&store, present[0]).await;
    assert_eq!(current_player(&body), absent);

    memory.advance(secs(ABSENT_TURN_WAIT_SECS + 1.0));
    for c in &present {
        poll(&store, c).await;
    }
    let body = poll(&store, present[0]).await;
    assert_eq!(body["view"]["players"][absent]["eliminated"], true);
    assert_ne!(current_player(&body), absent);

    let gone = clients
        .iter()
        .find(|c| c.player_id as usize == absent)
        .unwrap();
    let body = poll(&store, gone).await;
    assert_eq!(body["view"]["players"][absent]["eliminated"], true);
    let v = body["version"].as_i64().unwrap();
    let refused = act(&store, gone, v, json!({ "type": "DrawFromPile" })).await;
    assert_eq!(refused.status, 422);
    assert_eq!(refused.body["error"]["code"], "eliminated");
}

/// Tout le monde reste là (polling toutes les 2 s, comme l'interface), mais le joueur courant réfléchit plus
/// longtemps qu'un « tour » d'attente : son tour n'est jamais passé.
#[tokio::test]
async fn a_present_player_is_never_skipped() {
    let (store, memory) = memory();
    let clients = playing(&store, &NAMES).await;
    let body = poll(&store, &clients[0]).await;
    let turn = current_player(&body);
    let v = body["version"].as_i64().unwrap();
    let polls = (2.0 * ABSENT_TURN_WAIT_SECS / 2.0) as usize;
    for _ in 0..polls {
        memory.advance(secs(2.0));
        for c in &clients {
            poll(&store, c).await;
        }
    }
    let body = poll(&store, &clients[0]).await;
    assert_eq!(current_player(&body), turn);
    assert_eq!(body["version"].as_i64().unwrap(), v);
    assert_eq!(body["waiting"], json!(null));
}

/// Joue le tour du joueur courant (pioche, puis échange avec sa première carte).
async fn play_turn(store: &Store, clients: &[Client]) {
    let body = poll(store, &clients[0]).await;
    let player = &clients[current_player(&body)];
    let v = version(store, player).await;
    assert_eq!(
        act(store, player, v, json!({ "type": "DrawFromPile" }))
            .await
            .status,
        200
    );
    let v = version(store, player).await;
    let swap = json!({ "type": "SwapHeld", "column": 0, "row": 0 });
    assert_eq!(act(store, player, v, swap).await.status, 200);
}

/// Partie à 3 joueurs où le joueur courant n'est pas l'hôte et vient de partir.
async fn absent_opponent(store: &Store, memory: &MemoryStore) -> (Vec<Client>, usize) {
    let clients = playing(store, &NAMES).await;
    if current_player(&poll(store, &clients[0]).await) == 0 {
        play_turn(store, &clients).await;
    }
    let absent = current_player(&poll(store, &clients[0]).await);
    memory.advance(secs(PRESENCE_TIMEOUT_SECS + 1.0));
    for c in clients.iter().filter(|c| c.player_id as usize != absent) {
        poll(store, c).await;
    }
    (clients, absent)
}

#[tokio::test]
async fn the_host_can_skip_an_absent_player_without_waiting() {
    let (store, memory) = memory();
    let (clients, absent) = absent_opponent(&store, &memory).await;
    let body = poll(&store, &clients[0]).await;
    assert_eq!(body["waiting"]["player"], absent);
    let v = body["version"].as_i64().unwrap();

    let skipped = skip(&store, &clients[0], v, absent).await;
    assert_eq!(skipped.status, 200, "{:?}", skipped.body);
    assert_eq!(skipped.body["version"].as_i64().unwrap(), v + 1);
    assert_ne!(
        current_player(&skipped.body),
        absent,
        "son tour est passé tout de suite"
    );
    assert_eq!(skipped.body["view"]["players"][absent]["missed_turns"], 1);
}

/// Refusés : un joueur qui n'est pas l'hôte, un joueur cible présent, qui ne bloque pas la partie ou inconnu, et
/// un écran périmé (rien n'est écrit).
#[tokio::test]
async fn only_the_host_skips_and_only_the_absent_player_who_blocks() {
    let (store, memory) = memory();
    let (clients, absent) = absent_opponent(&store, &memory).await;
    let v = version(&store, &clients[0]).await;
    let other = (1..clients.len()).find(|&p| p != absent).unwrap();

    let refused = skip(&store, &clients[other], v, absent).await;
    assert_eq!(refused.status, 403);
    assert_eq!(refused.body["error"]["code"], "not_host");

    for target in [0, other] {
        let refused = skip(&store, &clients[0], v, target).await;
        assert_eq!(refused.status, 422, "{target}");
        assert_eq!(refused.body["error"]["code"], "player_not_absent");
    }
    let refused = skip(&store, &clients[0], v, 9).await;
    assert_eq!(refused.body["error"]["code"], "player_not_absent");

    let refused = skip(&store, &clients[0], v - 1, absent).await;
    assert_eq!(refused.status, 409);
    assert_eq!(version(&store, &clients[0]).await, v);
}

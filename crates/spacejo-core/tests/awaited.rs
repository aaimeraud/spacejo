//! `Game::awaited_players` : les joueurs dont la partie attend une action en ce moment.
mod common;

use common::set_turn;
use spacejo_core::{Action, MAX_MISSED_TURNS, Phase, Rules};

#[test]
fn nobody_is_awaited_in_the_lobby() {
    let game = common::lobby(3, Rules::default());
    assert!(game.awaited_players().is_empty());
}

/// Pendant la mise en place, il n'y a pas d'ordre de tour : on attend tous ceux qui n'ont pas fini.
#[test]
fn during_the_initial_reveal_every_player_still_revealing_is_awaited() {
    let mut game = common::lobby(3, Rules::default());
    game.start(0).unwrap();
    assert_eq!(game.awaited_players(), vec![0, 1, 2]);
    game.apply(1, Action::RevealInitial { column: 0, row: 0 })
        .unwrap();
    assert_eq!(game.awaited_players(), vec![0, 1, 2], "une seule carte");
    game.apply(1, Action::RevealInitial { column: 0, row: 1 })
        .unwrap();
    assert_eq!(game.awaited_players(), vec![0, 2]);
}

#[test]
fn an_eliminated_player_is_never_awaited_during_the_initial_reveal() {
    let mut game = common::lobby(3, Rules::default());
    game.start(0).unwrap();
    game.players[2].missed_turns = MAX_MISSED_TURNS - 1;
    game.skip_absent(2).unwrap();
    assert!(game.players[2].eliminated);
    assert_eq!(game.awaited_players(), vec![0, 1]);
}

#[test]
fn during_play_only_the_current_player_is_awaited() {
    let mut game = common::playing(3, Rules::default());
    for current in [2, 0, 1] {
        set_turn(&mut game, current);
        assert_eq!(game.awaited_players(), vec![current]);
    }
}

#[test]
fn nobody_is_awaited_between_rounds_or_after_the_end() {
    let mut game = common::playing(2, Rules::default());
    game.phase = Phase::RoundOver;
    assert!(game.awaited_players().is_empty());
    game.phase = Phase::GameOver;
    assert!(game.awaited_players().is_empty());
}

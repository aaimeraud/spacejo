//! Avis de changement de partie, poussés aux navigateurs (server-sent events, voir `server.rs`).
//!
//! Quand une partie change (un coup, une jonction, un tour passé…), le serveur publie sa nouvelle version ;
//! chaque navigateur abonné à cette partie relit aussitôt l'état, au lieu d'attendre son prochain polling.
//! De même, un nouveau message du chat publie son numéro, et les navigateurs relisent les messages.
//! Seuls des numéros circulent : aucune carte, aucun nom, aucun texte, rien de caché.
//!
//! Ces avis vivent dans la mémoire du serveur. C'est une simple accélération : l'état, lui, reste en base,
//! et le polling continue (plus lentement) au cas où un avis se perdrait. Avec plusieurs serveurs, un avis
//! ne toucherait que les navigateurs connectés au même serveur (les autres verraient le coup au polling).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::broadcast;

/// Nombre d'avis gardés pour un abonné lent ; au-delà, il saute les plus anciens (seul le dernier compte).
const CHANNEL_CAPACITY: usize = 16;

/// Un avis : ce qui a changé dans la partie.
/// Une `enum` dont chaque variante porte une donnée : https://doc.rust-lang.org/stable/book/ch06-01-defining-an-enum.html
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    /// Nouvelle version de l'état de la partie.
    Version(i32),
    /// Nouveau message dans le chat (son numéro).
    Chat(i64),
    /// Les réactions d'un message du chat ont changé (son numéro).
    Reaction(i64),
}

/// Les canaux d'avis, un par partie (clé : code de partie).
///
/// `Arc<Mutex<…>>` : une même table partagée par toutes les requêtes, protégée contre les accès simultanés.
/// https://doc.rust-lang.org/stable/book/ch16-03-shared-state.html
#[derive(Clone, Debug, Default)]
pub struct Events {
    channels: Arc<Mutex<HashMap<String, Channel>>>,
}

#[derive(Debug)]
struct Channel {
    /// Émetteur `broadcast` : chaque abonné reçoit sa copie de chaque avis.
    sender: broadcast::Sender<Notice>,
    /// Dernière version publiée : on ne republie ni la même ni une plus ancienne.
    last: i32,
}

impl Channel {
    fn new() -> Self {
        Self {
            sender: broadcast::channel(CHANNEL_CAPACITY).0,
            last: 0,
        }
    }
}

impl Events {
    /// Table verrouillée. Un verrou « empoisonné » (une requête a paniqué en le tenant) est repris tel quel :
    /// la table ne contient que des canaux, toujours utilisables.
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Channel>> {
        self.channels
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Annonce `notice` aux abonnés de la partie `code`. Une version n'est annoncée que si elle est plus récente
    /// que la dernière annoncée (chaque polling renvoie la version courante) ; un message ou une réaction est
    /// toujours nouveau. Si personne n'écoute, l'envoi échoue, sans importance.
    pub fn notify(&self, code: &str, notice: Notice) {
        let mut channels = self.lock();
        let channel = channel(&mut channels, code);
        if let Notice::Version(version) = notice {
            if version <= channel.last {
                return;
            }
            channel.last = version;
        }
        let _ = channel.sender.send(notice);
    }

    /// S'abonne aux avis de la partie `code`. Au passage, oublie les parties que plus personne n'écoute.
    pub fn subscribe(&self, code: &str) -> broadcast::Receiver<Notice> {
        let mut channels = self.lock();
        channels.retain(|other, channel| other == code || channel.sender.receiver_count() > 0);
        channel(&mut channels, code).sender.subscribe()
    }

    /// Ferme tous les flux (arrêt du serveur) : les connexions ouvertes se terminent, sans quoi l'arrêt
    /// attendrait indéfiniment la fin de ces réponses sans fin.
    pub fn close_all(&self) {
        self.lock().clear();
    }
}

/// Canal de la partie `code`, créé s'il n'existe pas encore.
fn channel<'a>(channels: &'a mut HashMap<String, Channel>, code: &str) -> &'a mut Channel {
    channels
        .entry(code.to_string())
        .or_insert_with(Channel::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    /// Une version déjà annoncée (un polling) ou plus ancienne n'est pas republiée ; une autre partie a son
    /// propre canal.
    async fn subscribers_get_each_newer_version_once() {
        let events = Events::default();
        let mut receiver = events.subscribe("K7MPQX");
        events.notify("K7MPQX", Notice::Version(2));
        events.notify("K7MPQX", Notice::Version(2));
        events.notify("K7MPQX", Notice::Version(1));
        events.notify("K7MPQX", Notice::Version(3));
        events.notify("ABCDEF", Notice::Version(9));
        assert_eq!(receiver.recv().await.ok(), Some(Notice::Version(2)));
        assert_eq!(receiver.recv().await.ok(), Some(Notice::Version(3)));
        assert!(receiver.try_recv().is_err());
    }

    #[tokio::test]
    async fn chat_messages_are_announced_with_their_number() {
        let events = Events::default();
        let mut receiver = events.subscribe("K7MPQX");
        events.notify("K7MPQX", Notice::Chat(12));
        events.notify("K7MPQX", Notice::Version(4));
        events.notify("K7MPQX", Notice::Chat(13));
        events.notify("ABCDEF", Notice::Chat(99));
        events.notify("K7MPQX", Notice::Reaction(12));
        assert_eq!(receiver.recv().await.ok(), Some(Notice::Chat(12)));
        assert_eq!(receiver.recv().await.ok(), Some(Notice::Version(4)));
        assert_eq!(receiver.recv().await.ok(), Some(Notice::Chat(13)));
        assert_eq!(receiver.recv().await.ok(), Some(Notice::Reaction(12)));
        assert!(receiver.try_recv().is_err());
    }

    #[tokio::test]
    async fn closing_ends_the_streams() {
        let events = Events::default();
        let mut receiver = events.subscribe("K7MPQX");
        events.close_all();
        assert!(matches!(
            receiver.recv().await,
            Err(broadcast::error::RecvError::Closed)
        ));
    }

    #[test]
    fn games_nobody_listens_to_are_forgotten() {
        let events = Events::default();
        drop(events.subscribe("K7MPQX"));
        events.notify("ABCDEF", Notice::Version(1));
        let _kept = events.subscribe("ZZZZZZ");
        let channels = events.lock();
        assert!(!channels.contains_key("K7MPQX"));
        assert!(!channels.contains_key("ABCDEF"));
        assert!(channels.contains_key("ZZZZZZ"));
    }
}

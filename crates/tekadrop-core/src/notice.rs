//! Short texts for the notifications of the system. They are shown when the
//! interface is not, so they live here and not in its translations.

use crate::net::transfer::{State, View};
use crate::settings::Language;
use crate::transfers::Direction;

/// `None` when there is nothing worth a notification.
pub fn transfer(view: &View, language: Language) -> Option<String> {
    let more = if view.roots > 1 {
        format!(" (+{})", view.roots - 1)
    } else {
        String::new()
    };
    let what = format!("{}{more}", view.name);
    let peer = &view.peer_name;
    let received = view.direction == Direction::Received;
    Some(match (language, view.state) {
        (Language::En, State::Asking) => format!("{peer} wants to send you {what}"),
        (Language::Fr, State::Asking) => format!("{peer} veut vous envoyer {what}"),
        (Language::En, State::Completed) if received => format!("{what} arrived from {peer}"),
        (Language::Fr, State::Completed) if received => format!("{what} est arrivé de {peer}"),
        (Language::En, State::Completed) => format!("{what} was sent to {peer}"),
        (Language::Fr, State::Completed) => format!("{what} a été envoyé à {peer}"),
        (Language::En, State::Failed) => format!("The transfer of {what} failed"),
        (Language::Fr, State::Failed) => format!("Le transfert de {what} a échoué"),
        _ => return None,
    })
}

/// What it says stays out of the notification: others may see the screen.
pub fn message(peer: &str, language: Language) -> String {
    match language {
        Language::En => format!("{peer} sent something to your inbox"),
        Language::Fr => format!("{peer} a envoyé quelque chose dans votre boîte"),
    }
}

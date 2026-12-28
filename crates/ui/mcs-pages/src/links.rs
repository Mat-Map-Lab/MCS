//! Links to outside pages (About, the maps' credits, the ArduPilot docs, Report an issue): the one way to
//! open them. While MCS is offline, or the administrator's policy sets the network (RFC #148), they aren't
//! opened: the address is copied, to be opened elsewhere (src/core/externalLinks.ts).

use std::time::Duration;

use egui::{Context, OpenUrl};
use mcs_net::config::{self, NetworkState};
use mcs_platform::DESKTOP;
use mcs_ui::toast::{self, Severity};
use mcs_ui::tr;

/// The address is to be read.
const STAY: Duration = Duration::from_secs(8);

/// Why a link isn't opened now. None: it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocked {
    Offline,
    Policy,
}

pub fn blocked() -> Option<Blocked> {
    // A page is in the browser already.
    if DESKTOP { reason(config::state(), config::state_locked()) } else { None }
}

fn reason(state: NetworkState, locked: bool) -> Option<Blocked> {
    match state {
        _ if locked => Some(Blocked::Policy),
        NetworkState::Off => Some(Blocked::Offline),
        _ => None,
    }
}

/// Open `url` in the browser, or copy it and say so.
pub fn open(ctx: &Context, url: &str) {
    follow(ctx, url, blocked());
}

fn follow(ctx: &Context, url: &str, blocked: Option<Blocked>) {
    let text = match blocked {
        None => return ctx.open_url(OpenUrl::new_tab(url)),
        Some(Blocked::Offline) => tr!("MCS is offline, so the link wasn't opened. Its address was copied: {url}", url),
        Some(Blocked::Policy) => tr!(
            "Your organization's policy sets the network, so the link wasn't opened. Its address was copied: {url}",
            url
        ),
    };
    ctx.copy_text(url.to_string());
    toast::show(ctx, Severity::Info, text, STAY);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::OutputCommand;

    #[test]
    fn offline_or_locked_the_address_is_copied() {
        const URL: &str = "https://ardupilot.org/";
        assert_eq!(reason(NetworkState::Online, false), None);
        assert_eq!(reason(NetworkState::Off, false), Some(Blocked::Offline));
        assert_eq!(reason(NetworkState::Online, true), Some(Blocked::Policy));
        let done = |blocked| {
            let ctx = Context::default();
            follow(&ctx, URL, blocked);
            (ctx.output(|o| o.commands.clone()), toast::texts(&ctx))
        };
        let (did, said) = done(None);
        assert!(matches!(&did[..], [OutputCommand::OpenUrl(u)] if u.url == URL) && said.is_empty(), "{did:?}");
        for why in [Blocked::Offline, Blocked::Policy] {
            let (did, said) = done(Some(why));
            assert!(matches!(&did[..], [OutputCommand::CopyText(t)] if t == URL), "{did:?}");
            assert!(said.len() == 1 && said[0].ends_with(URL), "{said:?}");
        }
    }
}

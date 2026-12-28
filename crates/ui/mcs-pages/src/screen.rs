//! The screens there are; what each shows is the app's (its `dock.rs`).

use mcs_platform::{self as platform, Edition};
use mcs_ui::tr;
use serde::{Deserialize, Serialize};

use crate::registry::Panel;

/// Where a panel is being drawn.
pub struct Place {
    pub panel: Panel,
    /// Which copy of it: for `settings::Key::at`.
    pub copy: String,
    /// What the screen is for: the built-in screen it is, or was made from.
    pub kind: Screen,
    pub screen: Screen,
}

/// The screens (src/shell/screens.ts), each with a layout of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub enum Screen {
    Flight,
    Mission,
    Review,
    /// A fixed page, not panels.
    Vehicle,
    Simulate,
    /// A fixed page.
    Settings,
    /// One the user made; what it is for is its template's.
    User(u64),
}

impl From<Screen> for String {
    fn from(s: Screen) -> Self {
        match s {
            Screen::User(n) => format!("user-{n}"),
            s => format!("{s:?}"),
        }
    }
}

impl TryFrom<String> for Screen {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        let user = s.strip_prefix("user-").and_then(|n| n.parse().ok()).map(Self::User);
        let known = Self::ALL.into_iter().find(|b| s == format!("{b:?}"));
        user.or(known).ok_or_else(|| format!("no screen {s}"))
    }
}

impl Screen {
    /// The built-in ones, in the app's order.
    pub const ALL: [Screen; 6] = [Self::Flight, Self::Mission, Self::Review, Self::Simulate, Self::Vehicle, Self::Settings];

    /// Those this MCS has.
    pub fn all() -> impl Iterator<Item = Screen> + Clone {
        Self::ALL.into_iter().filter(|s| s.is_in(platform::edition()))
    }

    fn is_in(self, e: Edition) -> bool {
        match e {
            Edition::Desktop => true,
            Edition::Planner => matches!(self, Self::Mission | Self::Settings),
            Edition::Demo => self != Self::Review,
            Edition::Remote => matches!(self, Self::Flight | Self::Mission | Self::Vehicle | Self::Settings),
        }
    }

    /// The one shown until another is chosen.
    pub fn first() -> Screen {
        Self::all().next().unwrap_or(Self::Mission)
    }

    /// Panels the user arranges; else a fixed page.
    pub fn is_tiled(self) -> bool {
        !matches!(self, Self::Vehicle | Self::Settings)
    }

    /// In English in any language, as saved. On screen: `shown`.
    pub fn title(self) -> &'static str {
        match self {
            Self::Flight => "FLIGHT",
            Self::Mission => "MISSION",
            Self::Review => "REVIEW",
            Self::Vehicle => "VEHICLE",
            Self::Simulate => "SIMULATE",
            Self::Settings => "SETTINGS",
            Self::User(_) => "SCREEN",
        }
    }

    /// The title in the user's language.
    pub fn shown(self) -> &'static str {
        match self {
            Self::Flight => tr!("screen name" => "FLIGHT"),
            Self::Mission => tr!("screen name" => "MISSION"),
            Self::Review => tr!("screen name" => "REVIEW"),
            Self::Vehicle => tr!("screen name" => "VEHICLE"),
            Self::Simulate => tr!("screen name" => "SIMULATE"),
            Self::Settings => tr!("screen name" => "SETTINGS"),
            Self::User(_) => tr!("name of a new screen" => "SCREEN"),
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Flight => "✈",
            Self::Mission => "⌖",
            Self::Review => "∿",
            Self::Vehicle => "⚒",
            Self::Simulate => "◈",
            Self::Settings => "☰",
            Self::User(_) => "◫",
        }
    }
}

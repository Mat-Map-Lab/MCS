//! What each copy of a panel keeps while it is open: what is typed in it, what is folded, how far it
//! has read. (Its settings are saved: `settings::Key::at`.)

use std::collections::BTreeMap;

use crate::screen::{Place, Screen};

/// A panel's place: the first copies on two screens are two panels, which can be in view together.
pub type CopyId = (Screen, String);

impl Place {
    pub fn id(&self) -> CopyId {
        (self.screen, self.copy.clone())
    }
}

pub struct Copies<T>(BTreeMap<CopyId, T>);

impl<T> Default for Copies<T> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<T: Default> Copies<T> {
    pub fn of(&mut self, at: &Place) -> &mut T {
        self.0.entry(at.id()).or_default()
    }
}

impl<T> Copies<T> {
    /// Those of the panels closed go.
    pub fn keep(&mut self, is_open: impl Fn(Screen, &str) -> bool) {
        self.0.retain(|(screen, copy), _| is_open(*screen, copy));
    }

    /// One that broke is made anew.
    pub fn forget(&mut self, at: &Place) {
        self.0.remove(&at.id());
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.0.values_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::Panel;

    #[test]
    fn each_copy_on_each_screen_has_its_own() {
        let at = |screen, copy: &str| Place {
            panel: Panel::Quick,
            copy: copy.into(),
            kind: screen,
            screen,
        };
        let mut all = Copies::<u32>::default();
        let places = [at(Screen::Flight, ""), at(Screen::Flight, "a"), at(Screen::Review, "")];
        for (n, p) in (1..).zip(&places) {
            *all.of(p) = n;
        }
        assert_eq!(places.each_ref().map(|p| *all.of(p)), [1, 2, 3]);
        all.keep(|screen, copy| screen == Screen::Flight && copy.is_empty());
        assert_eq!(places.each_ref().map(|p| *all.of(p)), [1, 0, 0], "a closed one starts anew");
    }
}

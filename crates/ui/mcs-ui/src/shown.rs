//! The window now open, for what outlives it: when MCS's window fails, a new one opens with a new
//! egui context, and the link, logic functions, the joystick… go on (`src/lasting.rs` of the app).
//! They keep a [`Shown`], never a `Context` of their own: that one would wake a window long gone.

use std::sync::{Arc, Mutex, PoisonError};

use egui::Context;

use crate::toast;

#[derive(Clone, Default)]
pub struct Shown(Arc<Mutex<Context>>);

impl Shown {
    /// The window open now, or the last one while there is none.
    pub fn ctx(&self) -> Context {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn request_repaint(&self) {
        self.ctx().request_repaint();
    }

    /// A new window opened. What the last one was still saying is said there.
    pub fn set(&self, ctx: &Context) {
        let before = std::mem::replace(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner), ctx.clone());
        toast::carry_over(&before, ctx);
    }
}

impl From<&Context> for Shown {
    fn from(ctx: &Context) -> Self {
        Self(Arc::new(Mutex::new(ctx.clone())))
    }
}

impl From<&Shown> for Shown {
    fn from(s: &Shown) -> Self {
        s.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_outlives_a_window_reaches_the_next_one() {
        let (first, second) = (Context::default(), Context::default());
        let shown = Shown::from(&first);
        let kept = Shown::from(&shown);
        toast::bad(&kept.ctx(), "said to the first");
        shown.set(&second);
        toast::bad(&kept.ctx(), "said to the second");
        assert_eq!(toast::texts(&second), ["said to the first", "said to the second"]);
        assert_eq!(toast::texts(&first), ["said to the first"]);
        // The same one again: nothing twice.
        shown.set(&second);
        assert_eq!(toast::texts(&second).len(), 2);
    }
}

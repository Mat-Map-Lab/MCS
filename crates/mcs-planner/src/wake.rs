use std::sync::Arc;
use std::time::Duration;

/// Asks for another frame: something new is there to be shown, or will be. From any thread.
#[derive(Clone)]
pub struct Wake(Arc<dyn Fn(Duration) + Send + Sync>);

impl Wake {
    /// `after`: asks for a frame no later than that from now.
    pub fn new(after: impl Fn(Duration) + Send + Sync + 'static) -> Self {
        Self(Arc::new(after))
    }

    pub fn now(&self) {
        self.after(Duration::ZERO);
    }

    pub fn after(&self, t: Duration) {
        (self.0)(t);
    }
}

/// Asks nobody: for tests.
impl Default for Wake {
    fn default() -> Self {
        Self::new(|_| {})
    }
}

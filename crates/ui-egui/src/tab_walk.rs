//! Test hook of the keyboard-reach walk (`reach_tests`): lets egui's own Tab order run where the app
//! gives Tab a job of its own, as Photoshop does.
//!
//! In the app, Tab with nothing focused hides the panels, Tab in a dialog cycles its text and number
//! fields only (`field_tab`), and Tab in the zoom field re-selects its text (`zoom_field`). A walk that
//! meets one of those stops at it and the controls after it go unchecked, so the walk turns them off
//! here, and only here: outside tests [`native`] is always `false` and none of this changes.

#[cfg(test)]
thread_local! {
    static NATIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether Tab belongs to egui's focus order now: only inside [`Native`], which only tests create.
pub(crate) fn native() -> bool {
    #[cfg(test)]
    {
        NATIVE.get()
    }
    #[cfg(not(test))]
    {
        false
    }
}

/// While alive, [`native`] is `true` on this thread.
#[cfg(test)]
pub(crate) struct Native;

#[cfg(test)]
impl Native {
    pub(crate) fn on() -> Self {
        NATIVE.set(true);
        Self
    }
}

#[cfg(test)]
impl Drop for Native {
    fn drop(&mut self) {
        NATIVE.set(false);
    }
}

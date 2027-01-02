use super::LocalRasterApp;

/// What tells one image from another on the OS clipboard: every pixel, as one can be all that changed.
/// The colour under full transparency is left out: it shows nowhere, and a clipboard may not keep it.
fn clip_signature(w: u32, h: u32, px: &[u8]) -> u64 {
    use std::hash::Hasher;
    let mut hasher = std::hash::DefaultHasher::new();
    hasher.write_u32(w);
    hasher.write_u32(h);
    for p in px.as_chunks::<4>().0 {
        hasher.write_u32(if p[3] == 0 { 0 } else { u32::from_le_bytes(*p) });
    }
    hasher.finish()
}

impl LocalRasterApp {
    /// The OS clipboard's number now ([`crate::Services::clipboard_stamp`]).
    fn os_clip_stamp(&self) -> Option<u64> {
        self.services.clipboard_stamp.as_ref().and_then(|stamp| stamp())
    }

    /// After a Copy, or a Cut (`cut`), into the session clipboard: mirror it onto the OS clipboard.
    pub(super) fn export_os_clipboard(&mut self, cut: bool) {
        self.clip_cut = cut;
        self.clip_unmirrored = true;
        self.clip_note = self.mirror_clipboard().err();
        // Right after the write, and also when it failed: it may have emptied the clipboard first.
        self.clip_stamp = self.os_clip_stamp();
    }

    /// Puts the session clipboard on the OS clipboard (RGBA8), if Export Clipboard is on. The error is
    /// what the status bar says.
    fn mirror_clipboard(&mut self) -> Result<(), &'static str> {
        if !self.session.prefs().general.export_clipboard {
            return Ok(());
        }
        let (Some(set), Some(clip)) = (self.services.clipboard_set_image.as_mut(), self.session.clipboard.as_ref()) else { return Ok(()) };
        let b = clip.bounds;
        if b.is_empty() {
            return Ok(());
        }
        let mut px = vec![[0u8; 4]; b.width() as usize * b.height() as usize];
        clip.surface.read_rgba8_into(b, &mut px);
        let bytes: Vec<u8> = px.into_iter().flatten().collect();
        // Before the write: nothing slow may come between it and the clipboard's number.
        let sig = clip_signature(b.width(), b.height(), &bytes);
        set(b.width(), b.height(), &bytes).map_err(|error| {
            log::warn!("the copy couldn't be put on the system clipboard: {error}");
            tl!("Kept in Local Raster only: the copy couldn't be put on the system clipboard")
        })?;
        self.os_clip_sig = Some(sig);
        self.clip_unmirrored = false;
        Ok(())
    }

    /// After a copy or a paste ran: the status bar says what there is to say about it, and what was cut
    /// is from its first paste on a copy like any other.
    pub(super) fn clipboard_command_ran(&mut self, pasted: bool) {
        if pasted {
            self.clip_cut = false;
        }
        if let Some(note) = self.clip_note.take() {
            self.ui.status = note.into();
            self.ui.status_error = false;
        }
    }

    /// Before a paste: if the OS clipboard holds an image that isn't the one we put there, make it the
    /// session clipboard (so ⌘V pastes screenshots and images copied in other apps, like Photoshop).
    /// Returns `Ok(true)` when a new external image was imported.
    ///
    /// While the OS clipboard has the number it had at a copy made here, that copy is the last one and
    /// nothing is read. An imported one is read again: it may be a copied file, which can change under the
    /// same number. Once it no longer holds the image we mirrored or imported (text or a file was
    /// copied since), that image is stale: it is dropped rather than pasted. Two copies are pasted all
    /// the same, and [`Self::clip_note`] says so: one the OS clipboard never had, and what was cut and
    /// not pasted yet, which could be lost. It also says so when an image takes the place of a copy the
    /// OS clipboard never had and may be the older of the two.
    pub(crate) fn import_os_clipboard(&mut self) -> Result<bool, String> {
        self.clip_note = None;
        if self.services.clipboard_get_image.is_none() {
            return Ok(false);
        }
        // Before the read: a copy made in another app meanwhile is newer than what is read here.
        let stamp = self.os_clip_stamp();
        let numbered = stamp.is_some() && self.clip_stamp.is_some();
        if numbered && stamp == self.clip_stamp && self.session.clipboard.is_some() && !self.clip_external {
            return Ok(false);
        }
        // The numbers differ: something else was copied for certain.
        let replaced = numbered && stamp != self.clip_stamp;
        let Some(get) = self.services.clipboard_get_image.as_mut() else { return Ok(false) };
        // A read failure says nothing about the clipboard contents. Keep our editable copy and
        // its signature rather than treating the failure as an empty image.
        let image = match get() {
            Ok(image) => image,
            Err(error) => {
                // An unexported copy remains usable without an OS clipboard (for example, in
                // a Wayland sandbox). Mirrored/imported copies still require a successful read
                // before pasting, because their system contents may have changed.
                let unexported = self.clip_unmirrored && !self.clip_external && !replaced;
                if self.session.clipboard.is_some() && (unexported || self.clip_cut) {
                    self.clip_note = Some(tl!("Pasted the copy kept in Local Raster: the clipboard couldn't be read"));
                    return Ok(false);
                }
                if self.session.clipboard.is_none() && self.services.clipboard_unreadable.as_ref().is_some_and(|unreadable| unreadable()) {
                    // Let paste explain the unavailable backend without treating a saved copy as empty.
                    return Ok(false);
                }
                self.ui.status = error.clone();
                self.ui.status_error = true;
                return Err(error);
            }
        };
        let image = image.filter(|(w, h, bytes)| *w > 0 && *h > 0 && bytes.len() == *w as usize * *h as usize * 4);
        let Some((w, h, bytes)) = image else {
            self.os_clip_sig = None;
            if self.clip_cut && self.session.clipboard.is_some() {
                self.clip_note = Some(tl!("Pasted what was cut earlier: the clipboard holds no image"));
            } else if !self.clip_unmirrored {
                self.session.clipboard = None;
                self.clip_external = false;
                self.clip_unmirrored = true;
            } else if self.session.clipboard.is_some() {
                self.clip_note = Some(tl!("Pasted the copy kept in Local Raster: the clipboard holds no image"));
            }
            return Ok(false);
        };
        let sig = clip_signature(w, h, &bytes);
        let known = self.os_clip_sig == Some(sig) && self.session.clipboard.is_some();
        // The session copy never got there, and nothing tells which is the last one. An image known from
        // before it was written again since: copied again, or put back by a clipboard manager. Any other
        // may have been there at the copy, unless the clipboard's number has changed.
        let doubtful = self.clip_unmirrored && self.session.clipboard.is_some() && if known { replaced } else { !numbered };
        if doubtful && self.clip_cut {
            self.clip_note = Some(tl!("Pasted what was cut earlier, not the image on the clipboard"));
            return Ok(false);
        }
        if known && !doubtful {
            // The image we put there or took from there, which a clipboard manager may have put back.
            self.clip_stamp = stamp;
            return Ok(false);
        }
        self.clip_note = doubtful.then(|| tl!("Pasted the image on the clipboard, not the copy kept in Local Raster"));
        let r = localraster_geom::Rect::new(0, 0, w as i32, h as i32);
        let mut surface = localraster_raster::Surface::from_interleaved(localraster_color::PixelFormat::RGBA8, r, &bytes);
        surface.prune();
        self.session.clipboard =
            Some(localraster_engine::edit_cmds::Clip { components: None, surface, bounds: r, layers: None, resolution: None, source: None });
        self.os_clip_sig = Some(sig);
        self.clip_stamp = stamp;
        self.clip_cut = false;
        self.clip_external = true;
        self.clip_unmirrored = false;
        Ok(true)
    }
}

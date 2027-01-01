//! What the panel does: choosing and reading a picture, and Save.
use super::*;

#[derive(Default)]
pub(super) struct Report {
    pub(super) offline: bool,
    pub(super) name: Option<Result<Option<String>, String>>,
    pub(super) pic: Option<Result<(), (String, bool)>>,
    pub(super) links: Option<Result<(), String>>,
    pub(super) badge: Option<Result<(), String>>,
    pub(super) account: Option<AccountInfo>,
}

impl Edit {
    pub(super) fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.d.busy {
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None, title: None, message: None });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update_in(cx, |this, window, cx| this.take(move || read_file(&path), window, cx));
            }
        })
        .detach();
    }

    pub(super) fn dropped(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = paths.paths().first().cloned() {
            self.take(move || read_file(&path), window, cx);
        }
    }

    pub(super) fn paste_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { return };
        for entry in item.entries() {
            if let ClipboardEntry::Image(image) = entry {
                let bytes = image.bytes.clone();
                return self.take(move || Ok(bytes), window, cx);
            }
        }
    }

    /// A picture (a file, a drop, the clipboard), read and checked in the background, then the sheet to adjust it.
    pub(super) fn take(&mut self, read: impl FnOnce() -> Result<Vec<u8>, String> + Send + 'static, window: &mut Window, cx: &mut Context<Self>) {
        if self.d.busy || self.reading || !self.takes() {
            return;
        }
        self.reading = true;
        let work = cx.background_spawn(async move { read().and_then(open_picture) });
        cx.spawn_in(window, async move |this, cx| {
            let got = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.reading = false;
                match got {
                    Err(code) => {
                        this.d.pic_err = error_text(&code);
                        this.d.small = false;
                    }
                    Ok((img, preview)) => {
                        this.d.pic_err.clear();
                        this.adjust(img, preview, window, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn adjust(&mut self, img: DynamicImage, preview: Arc<RenderImage>, window: &mut Window, cx: &mut Context<Self>) {
        let crop = cx.new(|cx| Crop::new(img, preview, self.who.rc, cx));
        self.crop = Some(cx.subscribe_in(&crop, window, |this, _, ev: &CropEvent, window, cx| {
            this.crop = None;
            layer::close_sheet(window, cx);
            window.focus(&this.first, cx);
            if let CropEvent::Apply { jpeg, small, preview } = ev {
                this.d.pic = Pic::New { jpeg: jpeg.clone(), preview: preview.clone() };
                this.d.small = *small;
                this.d.pic_err.clear();
                this.changed(cx);
            }
        }));
        layer::sheet_bare(crop, window, cx);
    }

    pub(super) fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.d.busy {
            return;
        }
        if !self.add_typed(window, cx) {
            return;
        }
        if self.name_changed() && self.d.name.as_deref().unwrap_or_default().trim().chars().count() < 2 {
            self.d.name_err = t("profile.edit.nameShort");
            self.name_in.update(cx, |i, cx| i.focus(window, cx));
            return cx.notify();
        }
        if !self.dirty(cx) {
            return self.done(cx);
        }
        self.d.busy = true;
        self.d.status = t("profile.edit.saving");
        self.d.pic_err.clear();
        self.d.link_err.clear();
        self.d.name_err.clear();
        cx.notify();
        let name = self.name_changed().then(|| self.d.name.clone().unwrap_or_default().trim().to_owned());
        let pic = self.d.pic.clone();
        let links = (self.d.links != self.d.base).then(|| self.d.links.clone());
        let featured = self.d.featured.clone().filter(|f| *f != self.saved_featured(cx));
        let online_ = Online::global(cx);
        let cloud = online_.as_ref().map(|o| o.read(cx).cloud.clone());
        let work = cx.background_spawn(async move {
            let Some(cloud) = cloud else { return Report { offline: true, ..Default::default() } };
            let client = cloud.client().clone();
            let mut r = Report::default();
            if let Some(name) = name {
                r.name = Some(match cloud.rename(&name) {
                    // What the name did: said once it is saved (cloud.js rename).
                    Outcome::Done => {
                        let s = cloud.state();
                        let now = format!("{}{}", s.hacker_name.unwrap_or_default(), s.tag.map(|t| format!("#{t:04}")).unwrap_or_default());
                        Ok(Some(tp("cloud.name.nowYou", &[("name", &now)])))
                    }
                    Outcome::Queued => Ok(Some(tp("cloud.name.queued", &[("machine", if cfg!(windows) { "PC" } else { "Mac" })]))),
                    Outcome::Failed(code) => Err(code),
                });
            }
            match pic {
                Pic::Same => {}
                Pic::Remove => r.pic = Some(api::remove_avatar(&client).map(drop).map_err(|e| (e.code, true))),
                Pic::New { jpeg, .. } => r.pic = Some(api::set_avatar(&client, &jpeg).map(drop).map_err(|e| (e.code, false))),
            }
            if let Some(links) = links {
                let mut m = Map::new();
                for s in &SITES {
                    m.insert(s.id.to_owned(), Value::String(links.get(s.id).cloned().unwrap_or_default()));
                }
                let ids: Vec<&str> = SITES.iter().map(|s| s.id).collect();
                r.links = Some(api::save_links(&client, &m, &ids).map(drop).map_err(|e| e.code));
            }
            if let Some(f) = featured {
                r.badge = Some(badges::feature(&client, f.as_deref()).map(drop).map_err(|e| e.code));
            }
            r.account = account::get(&client).ok();
            r
        });
        cx.spawn_in(window, async move |this, cx| {
            let r = work.await;
            let _ = this.update_in(cx, |this, _, cx| this.saved(r, cx));
        })
        .detach();
    }

    pub(super) fn saved(&mut self, r: Report, cx: &mut Context<Self>) {
        self.d.busy = false;
        if r.offline {
            self.d.status = t("profile.err.offline");
            return cx.notify();
        }
        let mut failed = false;
        if let Some(res) = r.name {
            match res {
                Ok(said) => {
                    self.d.name = None;
                    if let Some(said) = said {
                        orbiterm_ui::layer::toast(said, cx);
                    }
                }
                Err(code) => {
                    failed = true;
                    self.d.name_err = if code.is_empty() { t("profile.edit.nameFailed") } else { error_text(&code) };
                }
            }
        }
        if let Some(res) = r.pic {
            match res {
                Ok(()) => {
                    self.d.pic = Pic::Same;
                    self.d.small = false;
                }
                Err((code, removing)) => {
                    failed = true;
                    self.d.pic_err = match code.as_str() {
                        "offline" | "rate_limited" | "sign_in" | "signed_out" => error_text(&code),
                        _ => t(if removing { "profile.edit.removeFailed" } else { "profile.err.upload" }),
                    };
                }
            }
        }
        if let Some(res) = r.links
            && let Err(code) = res
        {
            failed = true;
            self.d.link_err = if code == "bad_link" { t("profile.edit.badLink") } else { error_text(&code) };
        }
        match r.badge {
            Some(Err(code)) => {
                failed = true;
                self.d.status = if code == "not_yours" { t("profile.edit.notEarned") } else { t("profile.edit.badgeFailed") };
            }
            Some(Ok(())) => self.store.update(cx, |s, cx| s.load_mine(cx)),
            None => {}
        }
        if let Some(a) = r.account {
            self.d.base = saved_links(Some(&a));
            self.account = Some(a.clone());
            crate::mine::mine(cx).update(cx, |m, cx| m.set_account(a, cx));
        }
        if !failed {
            orbiterm_ui::layer::toast(t("profile.edit.saved"), cx);
            cx.emit(EditEvent::Saved);
            return self.done(cx);
        }
        if self.d.status.is_empty() {
            self.d.status = t("profile.edit.partial");
        }
        cx.emit(EditEvent::Saved);
        cx.notify();
    }
}

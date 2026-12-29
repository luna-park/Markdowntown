//! Последовательность закрытия вкладок и выхода из приложения.
use super::{Dialog, MarkdowntownApp};

#[derive(Clone)]
pub(super) enum AfterClose {
    Remaining(Vec<u64>),
    Exit,
}

pub(super) enum Decision {
    Save,
    Discard,
    Cancel,
}

impl MarkdowntownApp {
    pub(super) fn request_close(&mut self, mut ids: Vec<u64>) {
        // Без правок — закрыть сразу; с правками — спросить про первую,
        // остальные ждут ответа (Cancel оставляет их открытыми).
        ids.retain(|&id| self.index_of(id).is_some());
        let (dirty, clean): (Vec<u64>, Vec<u64>) = ids.into_iter().partition(|&id| {
            self.index_of(id)
                .is_some_and(|i| self.tabs[i].doc.is_dirty())
        });
        for id in clean {
            self.close_tab(id);
        }
        if let Some(index) = dirty.first().and_then(|&id| self.index_of(id)) {
            self.activate(index);
            self.dialog = Some(Dialog::Unsaved(
                self.tab().id,
                AfterClose::Remaining(dirty[1..].to_vec()),
            ));
        }
    }

    /// Выход: спросить про следующую вкладку с правками или закрыть окно.
    pub(super) fn continue_exit(&mut self) {
        // Не терять запрос из Проводника, поступивший во время подтверждения.
        if !self.pending_open.is_empty() {
            self.cancel_exit();
            return;
        }
        if self.export.is_some() {
            self.dialog = Some(Dialog::WaitForExport);
            return;
        }
        let next = self
            .tabs
            .iter()
            .position(|t| t.doc.is_dirty() && !self.exit_discarded.contains(&t.id));
        if let Some(index) = next {
            self.activate(index);
            self.dialog = Some(Dialog::Unsaved(self.tab().id, AfterClose::Exit));
            return;
        }
        if let Some(drafts) = &self.drafts {
            for tab in &mut self.tabs {
                tab.discard_draft(drafts);
            }
        }
        self.allow_close = true;
    }

    pub(super) fn cancel_exit(&mut self) {
        self.exit_discarded.clear();
    }

    pub(super) fn answer_close(&mut self, id: u64, action: AfterClose, decision: Decision) {
        let Some(index) = self.index_of(id) else {
            self.cancel_exit();
            return;
        };
        self.activate(index);
        match decision {
            Decision::Cancel => return self.cancel_exit(),
            Decision::Save => {
                self.save(false);
                if self.tab().doc.is_dirty() {
                    self.cancel_exit();
                    return;
                }
            }
            Decision::Discard => {}
        }
        match action {
            AfterClose::Remaining(rest) => {
                self.close_tab(id);
                self.request_close(rest);
            }
            AfterClose::Exit => {
                if matches!(decision, Decision::Discard) {
                    // Черновики удаляем только после подтверждения выхода из всех вкладок.
                    self.exit_discarded.push(id);
                }
                self.continue_exit();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{
        Action, Document, Draft, Duration, Inbox, Path, PathBuf, Settings, mpsc, msg,
    };
    fn fixture(case: &str) -> (MarkdowntownApp, PathBuf) {
        let dir = std::env::temp_dir().join(format!("mdtown-{case}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.md");
        std::fs::write(&a, "original").unwrap();
        std::fs::write(dir.join("b.md"), "other").unwrap();
        let app = MarkdowntownApp::start(
            &egui::Context::default(),
            Settings::default(),
            Some(dir.clone()),
            &[a],
            Inbox::none(),
        );
        (app, dir)
    }

    #[test]
    fn regression_open_during_close() {
        let (mut app, dir) = fixture("close");
        let a = app.tab().id;
        app.tab_mut().doc = Document::recovered(Some(dir.join("a.md")), "edited".into());
        app.request(Action::Close(vec![a]));
        #[cfg(windows)]
        {
            use crate::single_instance::{Startup, start};
            let Startup::Primary(inbox) = start(&dir, &[]) else {
                panic!()
            };
            app.inbox = inbox;
            assert!(matches!(
                start(&dir, &[dir.join("b.md")]),
                Startup::Forwarded
            ));
            let deadline = std::time::Instant::now() + Duration::from_secs(3);
            while app.pending_open.is_empty() && std::time::Instant::now() < deadline {
                app.handle_inbox();
                std::thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(app.pending_open, [dir.join("b.md")]);
        }
        #[cfg(not(windows))]
        app.request(Action::Open(Some(dir.join("b.md"))));
        assert_eq!(app.tab().id, a);
        let Some(Dialog::Unsaved(id, action)) = app.dialog.take() else {
            panic!()
        };
        app.answer_close(id, action, Decision::Save);
        app.handle_inbox();
        assert!(app.index_of(a).is_none());
        assert!(app.tab().has_path(&dir.join("b.md")));
        assert_eq!(std::fs::read(dir.join("a.md")).unwrap(), b"edited");
        assert_eq!(std::fs::read(dir.join("b.md")).unwrap(), b"other");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn regression_save_before_poll() {
        let (mut app, dir) = fixture("conflict");
        let path = dir.join("a.md");
        app.tab_mut().doc = Document::recovered(Some(path.clone()), "edited".into());
        std::fs::write(&path, "external change").unwrap();
        app.save(false);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "external change");
        assert!(app.tab().doc.is_dirty());
        app.check_disk(&egui::Context::default());
        assert!(matches!(app.dialog, Some(Dialog::ExternalChange(_))));
        app.dialog.take();
        app.tab_mut().doc.accept_disk_state();
        app.save(false);
        assert!(!app.tab().doc.is_dirty());
        assert_eq!(Document::load(&path).unwrap().text(), "edited");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn regression_exit_during_export() {
        let (mut app, dir) = fixture("export");
        let (tx, rx) = mpsc::channel();
        app.export = Some(rx);
        app.request(Action::Exit);
        assert!(!app.allow_close);
        let ctx = egui::Context::default();
        app.poll_export(&ctx);
        assert!(matches!(app.dialog, Some(Dialog::WaitForExport)));
        tx.send(Err(msg!("failed", "ошибка"))).unwrap();
        app.poll_export(&ctx);
        assert!(!app.allow_close && app.dialog.is_none() && app.export.is_none());

        // Повторная запись через настоящий поток экспорта.
        let path = dir.join("out.html");
        for text in ["first-version", "second-version"] {
            app.tab_mut().doc = Document::new_untitled(text);
            app.start_export(path.clone(), "out".into());
            if text == "second-version" {
                app.request(Action::Exit);
            }
            let start = std::time::Instant::now();
            while app.export.is_some() {
                assert!(start.elapsed() < Duration::from_secs(30));
                std::thread::sleep(Duration::from_millis(10));
                app.poll_export(&ctx);
            }
            assert!(std::fs::read_to_string(&path).unwrap().contains(text));
        }
        assert!(app.allow_close);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn drop_during_exit_preserves_draft_on_cancel_and_failed_save() {
        let (mut app, dir) = fixture("drop");
        let ctx = egui::Context::default();
        let a = app.tab().id;
        let path = dir.join("a.md");
        let draft = Draft::new(Some(path.clone()), None, "mine".into());
        app.drafts.as_ref().unwrap().save(&draft).unwrap();
        app.recover(&draft);
        app.request(Action::Exit);
        #[derive(Debug)]
        struct DropPath(PathBuf);
        impl egui::DroppedFile for DropPath {
            fn path(&self) -> &Path {
                &self.0
            }
            fn bytes(&self) -> Result<Vec<u8>, String> {
                std::fs::read(&self.0).map_err(|e| e.to_string())
            }
        }
        let input = egui::RawInput {
            dropped_files: vec![std::sync::Arc::new(DropPath(dir.join("b.md")))],
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |_| app.handle_drop(&ctx));
        output.textures_delta.clear();
        let Some(Dialog::Unsaved(id, action)) = app.dialog.take() else {
            panic!()
        };
        app.answer_close(id, action, Decision::Cancel);
        app.handle_inbox();
        assert!(app.tab().has_path(&dir.join("b.md")));
        app.request(Action::Close(vec![a]));
        let Some(Dialog::Unsaved(id, action)) = app.dialog.take() else {
            panic!()
        };
        app.activate(1);
        std::fs::write(&path, "outside").unwrap();
        app.answer_close(id, action, Decision::Save);
        assert_eq!(app.tab().id, a);
        assert_eq!(app.tab().doc.text(), "mine");
        assert!(!app.allow_close && app.tab().doc.is_dirty());
        assert_eq!(app.drafts.as_ref().unwrap().list()[0].text, "mine");
        assert_eq!(std::fs::read(path).unwrap(), b"outside");
        assert_eq!(std::fs::read(dir.join("b.md")).unwrap(), b"other");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cancel_second_exit_prompt_keeps_first_draft() {
        let (mut app, dir) = fixture("cancel");
        let draft = Draft::new(Some(dir.join("a.md")), None, "mine".into());
        app.drafts.as_ref().unwrap().save(&draft).unwrap();
        app.recover(&draft);
        let a = app.tab().id;
        app.open_path(&dir.join("b.md"));
        app.tab_mut().doc.replace_range(0..5, "new");
        let b = app.tab().id;
        app.request(Action::Exit);
        for (expected, choice) in [(a, Decision::Discard), (b, Decision::Cancel)] {
            let Some(Dialog::Unsaved(id, after)) = app.dialog.take() else {
                panic!()
            };
            assert_eq!(id, expected);
            app.answer_close(id, after, choice);
        }
        assert!(!app.allow_close && app.exit_discarded.is_empty());
        assert_eq!(app.drafts.as_ref().unwrap().list()[0].text, "mine");
        app.request(Action::Exit);
        assert!(matches!(app.dialog, Some(Dialog::Unsaved(id, _)) if id == a));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

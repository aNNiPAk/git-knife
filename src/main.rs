#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod view;
use git_knife::{History, Repository, Result};
use gpui::*;
use gpui_component::{
    Root, Theme, ThemeMode,
    input::{InputEvent, InputState},
};
use std::sync::Arc;

struct Knife {
    path: Entity<InputState>,
    history: Option<Arc<History>>,
    status: String,
    error: bool,
    busy: bool,
}

impl Knife {
    fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut input = |hint: &'static str| cx.new(|cx| InputState::new(w, cx).placeholder(hint));
        let path = input("Local repository path");
        cx.subscribe_in(&path, w, |s, p, event, w, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                s.open(p.read(cx).value().to_string(), None, false, w, cx)
            }
        })
        .detach();
        Self {
            path,
            history: None,
            status: "Select a folder or enter a path".into(),
            error: false,
            busy: false,
        }
    }
    fn say(&mut self, text: impl Into<String>, error: bool, cx: &mut Context<Self>) {
        self.status = text.into();
        self.error = error;
        cx.notify();
    }
    // Serialize jobs and freeze the editor while a snapshot is being consumed.
    fn job<T: Send + 'static>(
        &mut self,
        label: &str,
        work: impl FnOnce() -> Result<T> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.say(label, false, cx);
        let task = cx.background_executor().spawn(async move { work() });
        cx.spawn_in(w, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |s, w, cx| {
                s.busy = false;
                s.status.clear();
                match result {
                    Ok(value) => done(s, value, w, cx),
                    Err(e) => s.say(e, true, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn can_leave(&mut self, _cx: &mut Context<Self>) -> bool {
        !self.busy
    }
    fn browse(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_leave(cx) {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Open repository".into()),
        });
        cx.spawn_in(w, async move |this, cx| {
            let answer = picker.await;
            let _ = this.update_in(cx, |s, w, cx| match answer {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.first().and_then(|p| p.to_str()) {
                        s.open(path.to_owned(), None, false, w, cx)
                    }
                }
                Ok(Ok(None)) => (),
                _ => s.say("Cannot open the folder dialog. Enter the path manually.", true, cx),
            });
        })
        .detach();
    }
    fn open(
        &mut self,
        path: String,
        branch: Option<String>,
        silent: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_leave(cx) {
            return;
        }
        self.job(
            "Reading history…",
            move || match Repository::open(&path, branch.as_deref()) {
                Err(_) if silent => Ok(None),
                result => result?.history().map(Some),
            },
            |s, h, w, cx| {
                if let Some(h) = h {
                    s.install(h, w, cx)
                } else {
                    s.say("Select a local repository", false, cx)
                }
            },
            w,
            cx,
        );
    }
    fn install(&mut self, h: History, w: &mut Window, cx: &mut Context<Self>) {
        self.path
            .update(cx, |p, cx| p.set_value(h.repo.path.clone(), w, cx));
        self.history = Some(Arc::new(h));
    }
}
fn main() {
    Application::new()
        .with_assets(gpui_component_assets::Assets)
        .run(move |cx| {
            gpui_component::init(cx);
            Theme::change(ThemeMode::Dark, None, cx);
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            let bounds = Bounds::centered(None, size(px(1220.), px(800.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(1000.), px(620.))),
                    titlebar: Some(TitlebarOptions {
                        title: Some("git-knife".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |w, cx| {
                    let view = cx.new(|cx| {
                        let mut s = Knife::new(w, cx);
                        s.open(".".into(), None, true, w, cx);
                        s
                    });
                    cx.new(|cx| Root::new(view, w, cx))
                },
            )
            .expect("Cannot create the GPUI window");
            cx.activate(true)
        });
}

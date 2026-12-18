#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod date;
mod view;
use date::DateInputs;
use git_knife::{
    Drafts, History, Outcome, Plan, Repository, Result,
    bulk::{Matches, Search},
};
use gpui::*;
use gpui_component::{
    Root, Theme, ThemeMode,
    input::{InputEvent, InputState},
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Serialize, Deserialize)]
struct Preferences {
    note: bool,
    resign: bool,
}
impl Preferences {
    fn path() -> Option<PathBuf> {
        Some(
            dirs::config_dir()?
                .join("git-knife-gpui")
                .join("settings.json"),
        )
    }
    fn load() -> Self {
        Self::path()
            .and_then(|p| fs::read(p).ok())
            .and_then(|s| serde_json::from_slice(&s).ok())
            .unwrap_or(Self {
                note: true,
                resign: false,
            })
    }
    fn save(&self) -> Result<()> {
        let p = Self::path().ok_or("Cannot access the settings directory")?;
        fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
        fs::write(p, serde_json::to_vec(self).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Panel {
    Edit,
    Branches,
    Bulk,
    Backups,
    Restore(usize),
    Review,
    Discard,
}
struct Knife {
    path: Entity<InputState>,
    history: Option<Arc<History>>,
    drafts: Drafts,
    panel: Panel,
    selected: usize,
    editor: Vec<Entity<InputState>>,
    dates: Vec<DateInputs>,
    advanced_dates: bool,
    watch: Vec<Subscription>,
    find: Entity<InputState>,
    replace: Entity<InputState>,
    regex: bool,
    case: bool,
    fields: [bool; 7],
    preview: Option<Arc<Plan>>,
    review_page: usize,
    matches: Option<Matches>,
    prefs: Preferences,
    status: String,
    error: bool,
    busy: bool,
    scroll: UniformListScrollHandle,
}

fn launch(args: &[String]) -> Result<(String, Option<String>)> {
    let args = if args.first().is_some_and(|s| s == "--") {
        &args[1..]
    } else {
        args
    };
    match args {
        [] => Ok((".".into(), None)),
        [one] if Path::new(one).is_dir() => Ok((one.clone(), None)),
        [branch] => Ok((".".into(), Some(branch.clone()))),
        [path, branch] => Ok((path.clone(), Some(branch.clone()))),
        _ => Err("Usage: git-knife [--] [folder] [branch]".into()),
    }
}
impl Knife {
    fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut input = |hint: &'static str| cx.new(|cx| InputState::new(w, cx).placeholder(hint));
        let path = input("Local repository path");
        let find = input("Find");
        let replace = input("Replace with");
        cx.subscribe_in(&path, w, |s, p, event, w, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                s.open(p.read(cx).value().to_string(), None, false, w, cx)
            }
        })
        .detach();
        for field in [&find, &replace] {
            cx.subscribe(field, |s, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    s.matches = None;
                    cx.notify()
                }
            })
            .detach();
        }
        Self {
            path,
            history: None,
            drafts: Drafts::new(),
            panel: Panel::Edit,
            selected: 0,
            editor: vec![],
            dates: vec![],
            advanced_dates: false,
            watch: vec![],
            find,
            replace,
            regex: false,
            case: true,
            fields: [true, false, false, false, false, false, false],
            preview: None,
            review_page: 0,
            matches: None,
            prefs: Preferences::load(),
            status: "Select a folder or enter a path".into(),
            error: false,
            busy: false,
            scroll: UniformListScrollHandle::new(),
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
    fn invalid_date(&self) -> bool {
        self.dates.iter().any(|d| d.error.is_some())
    }
    fn can_leave(&mut self, cx: &mut Context<Self>) -> bool {
        if self.busy {
            return false;
        }
        if self.drafts.is_empty() && !self.invalid_date() {
            return true;
        }
        self.say("Apply or discard your edits first.", true, cx);
        false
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
                _ => s.say(
                    "Cannot open the folder dialog. Enter the path manually.",
                    true,
                    cx,
                ),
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
        self.drafts.clear();
        self.matches = None;
        self.preview = None;
        self.scroll = UniformListScrollHandle::new();
        self.select(0, w, cx);
        self.say("Edits stay in memory until you confirm them", false, cx);
    }
    fn select(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(row) = self.history.as_ref().and_then(|h| h.rows.get(i)) else {
            return;
        };
        self.panel = Panel::Edit;
        self.selected = i;
        self.preview = None;
        self.matches = None;
        self.editor.clear();
        self.dates.clear();
        self.watch.clear();
        let fields = self.drafts.get(&row.hash).unwrap_or(&row.fields);
        for (k, v) in fields.iter().enumerate() {
            if k == 3 || k == 6 {
                let date = DateInputs::new(v, w, cx);
                for input in [&date.day, &date.time, &date.offset] {
                    self.watch.push(cx.subscribe(input, move |s, _, event, cx| {
                        if matches!(event, InputEvent::Change) {
                            s.edit_field(i, k, cx);
                        }
                    }));
                }
                self.editor.push(date.day.clone());
                self.dates.push(date);
            } else {
                let input = cx.new(|cx| {
                    let state = InputState::new(w, cx);
                    if k == 0 {
                        state.multi_line(true).rows(5)
                    } else {
                        state
                    }
                    .default_value(v.clone())
                });
                self.watch
                    .push(cx.subscribe(&input, move |s, _, event, cx| {
                        if matches!(event, InputEvent::Change) {
                            s.edit_field(i, k, cx);
                        }
                    }));
                self.editor.push(input);
            }
        }
        cx.notify();
    }

    fn edit_field(&mut self, i: usize, k: usize, cx: &mut Context<Self>) {
        if self.busy || self.panel != Panel::Edit || i != self.selected {
            return;
        }
        self.matches = None;
        self.preview = None;
        cx.notify();
        let value = if k == 3 || k == 6 {
            let inputs = &mut self.dates[usize::from(k == 6)];
            let result = inputs.value(cx);
            inputs.error = result.as_ref().err().copied();
            // Keep incomplete dates out of the rewrite plan.
            let Ok(value) = result else { return };
            value
        } else {
            self.editor[k].read(cx).value().to_string()
        };
        let row = &self.history.as_ref().unwrap().rows[i];
        let draft = self
            .drafts
            .entry(row.hash.clone())
            .or_insert_with(|| row.fields.clone());
        draft[k] = value;
        if *draft == row.fields {
            self.drafts.remove(&row.hash);
        }
    }

    fn more(&mut self, all: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(h) = self.history.clone() else {
            return;
        };
        self.job(
            "Loading commits…",
            move || {
                let mut next = (*h).clone();
                if all {
                    next.load_all()?
                } else {
                    let (page, more) = next.repo.page(next.rows.len(), git_knife::PAGE)?;
                    next.rows.extend(page);
                    next.more = more;
                }
                Ok(next)
            },
            |s, h, _, cx| {
                s.matches = None;
                s.say(format!("Commits loaded: {}", h.rows.len()), false, cx);
                s.history = Some(Arc::new(h))
            },
            w,
            cx,
        )
    }
    fn scan(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(h) = self.history.clone() else {
            return;
        };
        self.matches = None;
        let spec = Search {
            find: self.find.read(cx).value().to_string(),
            replace: self.replace.read(cx).value().to_string(),
            fields: self.fields,
            regex: self.regex,
            case_sensitive: self.case,
        };
        let drafts = self.drafts.clone();
        self.job(
            "Searching…",
            move || spec.run(&h, drafts),
            |s, m, _, cx| {
                s.say(
                    format!("Replacements: {} · Commits: {}", m.replacements, m.commits),
                    false,
                    cx,
                );
                s.matches = Some(m);
            },
            w,
            cx,
        )
    }
    fn review(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.invalid_date() {
            return;
        }
        let Some(h) = self.history.clone() else {
            return;
        };
        let drafts = self.drafts.clone();
        self.job(
            "Checking the commit graph…",
            move || h.preview(&drafts),
            |s, p, _, cx| {
                s.preview = Some(Arc::new(p));
                s.review_page = 0;
                s.panel = Panel::Review;
                s.say("Review the changes before you apply them", false, cx)
            },
            w,
            cx,
        )
    }
    fn write(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(h) = self.history.clone() else {
            return;
        };
        if self.path.read(cx).value().as_ref() != h.repo.path.as_str() {
            self.say(
                "The path changed. Enter the original repository path before you apply changes.",
                true,
                cx,
            );
            return;
        }
        let plan = self.preview.clone();
        let (note, resign) = (self.prefs.note, self.prefs.resign);
        let panel = self.panel;
        self.job(
            "Updating branch…",
            move || {
                let result: Outcome = match panel {
                    Panel::Review => plan.ok_or("No preview available")?.apply(note, resign)?,
                    Panel::Restore(i) => h.repo.restore(i)?,
                    _ => return Err("Confirmation required".into()),
                };
                // A refresh failure cannot undo a successful transaction.
                let new = Repository::open(&h.repo.path, Some(&h.repo.branch))
                    .and_then(Repository::history);
                Ok((result, new))
            },
            |s, (out, h), w, cx| {
                s.drafts.clear();
                s.preview = None;
                s.matches = None;
                match h {
                    Ok(h) => {
                        s.install(h, w, cx);
                        if let Some(warning) = out.warning {
                            s.say(warning, true, cx)
                        } else {
                            s.say(
                                format!(
                                    "Done · {} · Backup: {}",
                                    &out.new_head[..8],
                                    out.backup_ref
                                ),
                                false,
                                cx,
                            )
                        }
                    }
                    Err(e) => {
                        s.history = None;
                        s.say(
                            format!("Git updated the branch but could not reload the history: {e}"),
                            true,
                            cx,
                        )
                    }
                }
            },
            w,
            cx,
        )
    }
}
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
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
                        match launch(&args) {
                            Ok((path, branch)) => s.open(path, branch, args.is_empty(), w, cx),
                            Err(e) => s.say(e, true, cx),
                        }
                        s
                    });
                    let guard = view.downgrade();
                    w.on_window_should_close(cx, move |w, cx| {
                        let Some(entity) = guard.upgrade() else {
                            return true;
                        };
                        let state = entity.read(cx);
                        if state.busy {
                            return false;
                        }
                        if state.drafts.is_empty() && !state.invalid_date() {
                            return true;
                        }
                        let answer = w.prompt(
                            PromptLevel::Warning,
                            "Close the window and discard your edits?",
                            None,
                            &["Keep editing", "Close"],
                            cx,
                        );
                        w.spawn(cx, async move |cx| {
                            if let Ok(1) = answer.await {
                                let _ = cx.update(|w, _| w.remove_window());
                            }
                        })
                        .detach();
                        false
                    });
                    cx.new(|cx| Root::new(view, w, cx))
                },
            )
            .expect("Cannot create the GPUI window");
            cx.activate(true)
        });
}

#[cfg(all(test, feature = "ui-tests"))]
mod tests {
    use super::{Knife, Panel, Root, launch};
    use gpui::{AppContext, TestAppContext};
    #[test]
    fn cli_launch() {
        assert_eq!(
            launch(&["--".into(), ".".into(), "feature/a".into()]).unwrap(),
            (".".into(), Some("feature/a".into()))
        );
        assert_eq!(
            launch(&["main".into()]).unwrap(),
            (".".into(), Some("main".into()))
        );
        assert!(launch(&["a".into(), "b".into(), "c".into()]).is_err());
    }
    fn test_editor(
        cx: &mut TestAppContext,
    ) -> (
        gpui::Entity<Knife>,
        &mut gpui::VisualTestContext,
        impl Fn(&[&str]) -> String,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_str().unwrap().to_string();
        let git = move |args: &[&str]| {
            let out = std::process::Command::new("git")
                .current_dir(dir.path())
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success());
            String::from_utf8(out.stdout).unwrap()
        };
        git(&["init", "-b", "main"]);
        git(&["config", "user.name", "Test"]);
        git(&["config", "user.email", "user@example.org"]);
        git(&[
            "commit",
            "--allow-empty",
            "--no-gpg-sign",
            "--date=2024-02-13T23:59:07+05:45",
            "-m",
            "original",
        ]);
        git(&["commit", "--allow-empty", "--no-gpg-sign", "-m", "next"]);

        cx.update(gpui_component::init);
        let mut entity = None;
        let (_root, cx) = cx.add_window_view(|w, cx| {
            let view = cx.new(|cx| Knife::new(w, cx));
            entity = Some(view.clone());
            Root::new(view, w, cx)
        });
        let app = entity.unwrap();
        app.update_in(cx, |s, w, cx| s.open(path.clone(), None, false, w, cx));
        cx.run_until_parked();
        (app, cx, git)
    }

    #[gpui::test]
    fn edits_preview_apply_restore(cx: &mut TestAppContext) {
        let (app, cx, git) = test_editor(cx);
        let before = git(&["rev-parse", "HEAD"]);
        let second = cx.debug_bounds("commit-1").expect("second row in the list");
        assert!(second.size.width > gpui::px(100.));
        cx.simulate_click(second.center(), Default::default());
        app.update_in(cx, |s, w, cx| {
            assert_eq!(s.selected, 1);
            assert!(s.history.is_some(), "{}", s.status);
            s.editor[0].update(cx, |field, cx| field.set_value("corrected", w, cx));
        });
        cx.run_until_parked();
        app.update_in(cx, |s, w, cx| {
            assert_eq!(s.drafts.len(), 1);
            s.review(w, cx)
        });
        cx.run_until_parked();
        app.update_in(cx, |s, w, cx| {
            assert!(s.panel == Panel::Review, "{}", s.status);
            assert_eq!(s.preview.as_ref().unwrap().changes.len(), 1);
            s.prefs.note = false;
            s.write(w, cx)
        });
        cx.run_until_parked();
        assert_eq!(
            git(&["log", "-1", "--format=%s", "HEAD^"]).trim(),
            "corrected"
        );
        app.update_in(cx, |s, w, cx| {
            assert!(s.drafts.is_empty());
            s.panel = Panel::Restore(0);
            s.write(w, cx)
        });
        cx.run_until_parked();
        assert_eq!(before, git(&["rev-parse", "HEAD"]));
    }

    #[gpui::test]
    fn date_keyboard_and_mouse(cx: &mut TestAppContext) {
        let (app, cx, _git) = test_editor(cx);
        app.update_in(cx, |s, w, cx| s.select(1, w, cx));
        cx.run_until_parked();
        let click = |cx: &mut gpui::VisualTestContext, id: &'static str| {
            let bounds = cx.debug_bounds(id).unwrap();
            cx.simulate_click(bounds.center(), Default::default());
            cx.run_until_parked();
        };
        let value = |cx: &mut gpui::VisualTestContext| {
            app.update_in(cx, |s, _, cx| s.dates[0].value(cx).unwrap())
        };
        let day = cx.debug_bounds("digits-3-0").unwrap();
        let month = cx.debug_bounds("digits-3-1").unwrap();
        click(cx, "part-3-0");
        assert_eq!(cx.debug_bounds("digits-3-0").unwrap(), day);
        cx.simulate_keystrokes("right");
        cx.run_until_parked();
        assert_eq!(cx.debug_bounds("digits-3-0").unwrap(), day);
        assert_eq!(cx.debug_bounds("digits-3-1").unwrap(), month);
        cx.simulate_keystrokes("left");
        cx.simulate_keystrokes("3 1 0 1 2 0 2 4 0 8 1 5 0 9");
        cx.run_until_parked();
        assert_eq!(value(cx), "2024-01-31T08:15:09+05:45");
        cx.simulate_keystrokes("left up right down");
        cx.run_until_parked();
        assert_eq!(value(cx), "2024-01-31T08:16:08+05:45");
        click(cx, "increase-3-1");
        assert_eq!(value(cx), "2024-02-29T08:16:08+05:45");
        click(cx, "decrease-3-3");
        assert_eq!(value(cx), "2024-02-29T07:16:08+05:45");
        click(cx, "part-3-3");
        cx.simulate_keystrokes("tab up shift-tab down");
        cx.run_until_parked();
        assert_eq!(value(cx), "2024-02-29T06:17:08+05:45");
        click(cx, "part-3-0");
        cx.simulate_keystrokes("1 8 . 1 2 . 2 0 1 backspace 2 6");
        cx.run_until_parked();
        assert_eq!(value(cx), "2026-12-18T06:17:08+05:45");
        click(cx, "part-3-4");
        let position = cx.debug_bounds("part-3-4").unwrap().center();
        cx.simulate_event(gpui::ScrollWheelEvent {
            position,
            delta: gpui::ScrollDelta::Lines(gpui::point(0., 1.)),
            ..Default::default()
        });
        cx.run_until_parked();
        assert_eq!(value(cx), "2026-12-18T06:18:08+05:45");
    }

    #[gpui::test]
    fn date_edits(cx: &mut TestAppContext) {
        let (app, cx, git) = test_editor(cx);
        let before = git(&["rev-parse", "HEAD"]);
        app.update_in(cx, |s, w, cx| {
            s.select(1, w, cx);
            assert_eq!(s.dates[0].value(cx).unwrap(), "2024-02-13T23:59:07+05:45");
            s.dates[0]
                .day
                .update(cx, |d, cx| d.set_value("31.02.2024", w, cx));
        });
        cx.run_until_parked();
        app.update_in(cx, |s, w, cx| {
            assert!(s.invalid_date());
            assert!(!s.can_leave(cx));
            s.review(w, cx);
            assert!(!s.busy);
        });
        let trigger = cx.debug_bounds("calendar-3").expect("author calendar");
        cx.simulate_click(trigger.center(), Default::default());
        cx.run_until_parked();
        let leap = cx.debug_bounds("day-3-29").expect("29 February");
        cx.simulate_click(leap.center(), Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("offset-3").is_none());
        let offset = app.update_in(cx, |s, _, cx| {
            s.dates[1].offset.read(cx).value().to_string()
        });
        let copy = cx.debug_bounds("copy-date").expect("copy date button");
        cx.simulate_click(copy.center(), Default::default());
        cx.run_until_parked();
        app.update_in(cx, |s, _, cx| {
            assert_eq!(s.dates[0].value(cx).unwrap(), "2024-02-29T23:59:07+05:45");
            assert_eq!(
                s.dates[1].value(cx).unwrap(),
                format!("2024-02-29T23:59:07{offset}")
            );
        });
        let advanced = cx.debug_bounds("advanced-dates").unwrap();
        cx.simulate_click(advanced.center(), Default::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("offset-3").is_some());
        let copy = cx.debug_bounds("copy-date").unwrap();
        cx.simulate_click(copy.center(), Default::default());
        cx.run_until_parked();
        app.update_in(cx, |s, w, cx| {
            assert_eq!(s.dates[0].value(cx), s.dates[1].value(cx));
            s.dates[1]
                .day
                .update(cx, |d, cx| d.set_value("01.03.2024", w, cx));
            s.dates[1]
                .time
                .update(cx, |d, cx| d.set_value("08:15:02", w, cx));
            s.dates[1]
                .offset
                .update(cx, |d, cx| d.set_value("-03:30", w, cx));
        });
        cx.run_until_parked();
        app.update_in(cx, |s, w, cx| {
            assert!(!s.invalid_date());
            s.select(0, w, cx);
            s.select(1, w, cx);
            assert_eq!(s.dates[0].value(cx).unwrap(), "2024-02-29T23:59:07+05:45");
            assert_eq!(s.dates[1].value(cx).unwrap(), "2024-03-01T08:15:02-03:30");
            s.review(w, cx);
        });
        cx.run_until_parked();
        assert_eq!(git(&["rev-parse", "HEAD"]), before);
        app.update_in(cx, |s, w, cx| {
            assert!(s.panel == Panel::Review, "{}", s.status);
            assert_eq!(s.preview.as_ref().unwrap().changes.len(), 2);
            s.prefs.note = false;
            s.write(w, cx);
        });
        cx.run_until_parked();
        assert_eq!(
            git(&["log", "-1", "--format=%aI %cI", "HEAD^"]).trim(),
            "2024-02-29T23:59:07+05:45 2024-03-01T08:15:02-03:30"
        );
    }
}

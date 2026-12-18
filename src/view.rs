use super::*;
use git_knife::LABELS;
use gpui::prelude::FluentBuilder;
use gpui_component::{
    Disableable, IconName, Sizable,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::Input,
};

const BASE: u32 = 0x101419;
const PANEL: u32 = 0x171d24;
const EDGE: u32 = 0x2a333f;
const INK: u32 = 0xe6edf4;
const MUTED: u32 = 0x9caec2;
const MINT: u32 = 0x70e2bf;
const GOLD: u32 = 0xffc777;

fn row() -> Div {
    div().flex().items_center().gap_2()
}
fn column() -> Div {
    div().flex().flex_col().min_h_0().min_w_0()
}
fn muted(label: impl Into<SharedString>) -> Div {
    div().text_color(rgb(MUTED)).text_xs().child(label.into())
}
fn title(label: impl Into<SharedString>) -> Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_lg()
        .child(label.into())
}
fn fill() -> Div {
    div().flex_1().min_w_0()
}
fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    cx: &Context<Knife>,
    action: impl Fn(&mut Knife, &mut Window, &mut Context<Knife>) + 'static,
) -> Button {
    Button::new(id)
        .small()
        .label(label)
        .on_click(cx.listener(move |s, _, w, cx| {
            if !s.busy {
                action(s, w, cx);
                cx.notify()
            }
        }))
}
fn check(
    id: impl Into<ElementId>,
    label: &'static str,
    value: bool,
    cx: &Context<Knife>,
    toggle: impl Fn(&mut Knife, bool) + 'static,
) -> Checkbox {
    Checkbox::new(id)
        .label(label)
        .checked(value)
        .on_click(cx.listener(move |s, v: &bool, _, cx| {
            if s.busy {
                return;
            }
            toggle(s, *v);
            s.matches = None;
            if s.panel == Panel::Review
                && let Err(e) = s.prefs.save()
            {
                s.say(e, true, cx)
            }
            cx.notify();
        }))
}
impl Knife {
    fn banner(&self, cx: &Context<Self>) -> Div {
        row()
            .h(px(66.))
            .flex_shrink_0()
            .px_5()
            .bg(rgb(PANEL))
            .border_b_1()
            .border_color(rgb(EDGE))
            .child(
                div()
                    .rounded_md()
                    .px_2()
                    .py_1()
                    .bg(rgb(MINT))
                    .text_color(rgb(BASE))
                    .font_weight(FontWeight::BOLD)
                    .child("K/"),
            )
            .child(title("git-knife").mr_5())
            .child(fill().child(Input::new(&self.path).disabled(self.busy)))
            .child(button("browse", "Browse…", cx, Self::browse).disabled(self.busy))
            .child(
                button("open", "Open", cx, |s, w, cx| {
                    s.open(s.path.read(cx).value().to_string(), None, false, w, cx)
                })
                .primary()
                .disabled(self.busy),
            )
    }
    fn toolbar(&self, h: &History, cx: &Context<Self>) -> Div {
        row()
            .h(px(54.))
            .flex_shrink_0()
            .px_5()
            .border_b_1()
            .border_color(rgb(EDGE))
            .child(
                button(
                    "branches",
                    format!("Branch  /  {}", h.repo.branch),
                    cx,
                    |s, _, cx| {
                        if s.can_leave(cx) {
                            s.panel = Panel::Branches
                        }
                    },
                )
                .max_w(px(280.)),
            )
            .child(
                button("refresh", "Refresh", cx, |s, w, cx| {
                    let r = &s.history.as_ref().unwrap().repo;
                    s.open(r.path.clone(), Some(r.branch.clone()), false, w, cx)
                })
                .ghost(),
            )
            .child(fill())
            .child(
                button("bulk", "Find and replace", cx, |s, _, _| {
                    s.panel = Panel::Bulk;
                    s.matches = None;
                })
                .disabled(self.invalid_date()),
            )
            .child(button(
                "backups",
                format!("Backups  ·  {}", h.repo.backups.len()),
                cx,
                |s, _, cx| {
                    if s.can_leave(cx) {
                        s.panel = Panel::Backups
                    }
                },
            ))
            .child(
                button("discard", "Discard", cx, |s, _, _| s.panel = Panel::Discard)
                    .ghost()
                    .disabled(self.drafts.is_empty() || self.invalid_date()),
            )
            .child(
                button(
                    "preview",
                    format!("Review  ·  {}", self.drafts.len()),
                    cx,
                    Self::review,
                )
                .primary()
                .disabled(self.drafts.is_empty() || self.invalid_date()),
            )
    }
    fn list(&self, h: &History, cx: &Context<Self>) -> Div {
        let list = uniform_list(
            "history",
            h.rows.len(),
            cx.processor(|s, range: std::ops::Range<usize>, _, cx| {
                let h = s.history.as_ref().unwrap();
                range
                    .map(|i| {
                        let c = &h.rows[i];
                        let staged = s.drafts.get(&c.hash);
                        let f = staged.unwrap_or(&c.fields);
                        let active = i == s.selected;
                        let marker = if staged.is_some() {
                            GOLD
                        } else if active {
                            MINT
                        } else {
                            EDGE
                        };
                        let subject = f[0]
                            .lines()
                            .next()
                            .filter(|x| !x.is_empty())
                            .unwrap_or("No subject");
                        div()
                            .id(("commit", i))
                            .debug_selector(|| format!("commit-{i}"))
                            .cursor_pointer()
                            .h(px(65.))
                            .w_full()
                            .border_b_1()
                            .border_color(rgb(EDGE))
                            .bg(rgb(if active { 0x1b3336 } else { BASE }))
                            .hover(|d| d.bg(rgb(0x202c36)))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                if s.invalid_date() {
                                    s.say("Correct the date or reset the fields.", true, cx)
                                } else {
                                    s.select(i, w, cx)
                                }
                            }))
                            .child(
                                row()
                                    .size_full()
                                    .pr_4()
                                    .gap_3()
                                    .child(div().h_full().w(px(3.)).bg(rgb(marker)))
                                    .child(
                                        column()
                                            .flex_1()
                                            .gap_1()
                                            .child(
                                                row()
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .truncate()
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .child(subject.to_string()),
                                                    )
                                                    .when(c.signed, |d| {
                                                        d.child(
                                                            muted("Signed").text_color(rgb(MINT)),
                                                        )
                                                    })
                                                    .when(c.parents.len() > 1, |d| {
                                                        d.child(
                                                            muted("Merge")
                                                                .text_color(rgb(0xb7a6fa)),
                                                        )
                                                    })
                                                    .when(staged.is_some(), |d| {
                                                        d.child(
                                                            muted("Edited").text_color(rgb(GOLD)),
                                                        )
                                                    }),
                                            )
                                            .child(
                                                row()
                                                    .child(
                                                        muted(c.short().to_string())
                                                            .text_color(rgb(MINT)),
                                                    )
                                                    .child(muted(f[1].clone()).flex_1().truncate())
                                                    .child(muted(date::summary(&f[3]))),
                                            ),
                                    ),
                            )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(self.scroll.clone())
        .size_full();
        column()
            .flex_1()
            .h_full()
            .child(
                row()
                    .h(px(48.))
                    .px_4()
                    .flex_shrink_0()
                    .child(title("History"))
                    .child(muted(h.repo.path.clone()).flex_1().truncate())
                    .child(muted(format!(
                        "Loaded: {}{}",
                        h.rows.len(),
                        if h.more { "+" } else { "" }
                    ))),
            )
            .child(div().flex_1().min_h_0().overflow_hidden().child(list))
            .when(h.more, |d| {
                d.child(
                    row()
                        .p_3()
                        .flex_shrink_0()
                        .child(button("more", "Load 200 more", cx, |s, w, cx| {
                            s.more(false, w, cx)
                        }))
                        .child(
                            button("all", "Load all", cx, |s, w, cx| s.more(true, w, cx)).ghost(),
                        ),
                )
            })
    }
    fn editor_panel(&self, h: &History, cx: &Context<Self>) -> Div {
        let c = &h.rows[self.selected];
        let author = &self.dates[0];
        let committer = &self.dates[1];
        let copy_value = author.with_offset_from(
            if self.advanced_dates {
                author
            } else {
                committer
            },
            cx,
        );
        let copy_disabled = copy_value.is_err() || copy_value == committer.value(cx);
        let field = |i: usize| {
            column()
                .gap_1()
                .flex_shrink_0()
                .child(muted(LABELS[i]))
                .child(Input::new(&self.editor[i]))
        };
        column()
            .gap_3()
            .child(
                row()
                    .child(title("Metadata"))
                    .child(muted(c.short().to_string()).text_color(rgb(MINT)))
                    .child(fill())
                    .child(
                        div().debug_selector(|| "advanced-dates".into()).child(
                            check(
                                "advanced",
                                "Advanced",
                                self.advanced_dates,
                                cx,
                                |s, value| {
                                    s.advanced_dates = value;
                                },
                            )
                            .disabled(self.advanced_dates && self.invalid_date()),
                        ),
                    )
                    .child(
                        button("reset", "Reset fields", cx, |s, w, cx| {
                            s.drafts
                                .remove(&s.history.as_ref().unwrap().rows[s.selected].hash);
                            s.select(s.selected, w, cx)
                        })
                        .ghost()
                        .disabled(!self.drafts.contains_key(&c.hash) && !self.invalid_date()),
                    ),
            )
            .child(field(0))
            .children([1, 4].map(|i| {
                let index = usize::from(i == 4);
                let date = &self.dates[index];
                let original = c.fields[i + 2].clone();
                let unchanged = date.value(cx).as_deref() == Ok(original.as_str());
                column()
                    .gap_2()
                    .flex_shrink_0()
                    .child(
                        row()
                            .child(fill().child(field(i)))
                            .child(fill().child(field(i + 1))),
                    )
                    .child(
                        row()
                            .child(
                                fill().child(
                                    column().gap_1().child(muted(LABELS[i + 2])).child(
                                        row()
                                            .gap_1()
                                            .child(fill().child(Input::new(&date.day)))
                                            .child(date.calendar(i + 2)),
                                    ),
                                ),
                            )
                            .child(
                                column()
                                    .w(px(108.))
                                    .gap_1()
                                    .child(muted("Time"))
                                    .child(Input::new(&date.time)),
                            )
                            .when(self.advanced_dates, |row| {
                                row.child(
                                    column()
                                        .debug_selector(|| format!("offset-{}", i + 2))
                                        .w(px(94.))
                                        .gap_1()
                                        .child(muted("UTC offset"))
                                        .child(Input::new(&date.offset)),
                                )
                            })
                            .child(
                                column().gap_1().child(muted(" ")).child(
                                    button(("reset-date", index), "", cx, move |s, w, cx| {
                                        s.dates[index].set(&original, w, cx)
                                    })
                                    .icon(IconName::Undo2)
                                    .ghost()
                                    .compact()
                                    .tooltip("Reset this date and time")
                                    .disabled(unchanged),
                                ),
                            ),
                    )
                    .when_some(date.error, |d, error| {
                        d.child(muted(error).text_color(rgb(0xff9999)))
                    })
            }))
            .child(
                row().child(fill()).child(
                    div()
                        .id("copy-author-date")
                        .debug_selector(|| "copy-date".into())
                        .child(
                            button(
                                "copy-timestamp",
                                if self.advanced_dates {
                                    "Copy author date, time and offset"
                                } else {
                                    "Copy author date and time"
                                },
                                cx,
                                move |s, w, cx| {
                                    if let Ok(value) = &copy_value {
                                        s.dates[1].set(value, w, cx);
                                    }
                                },
                            )
                            .icon(IconName::Copy)
                            .ghost()
                            .tooltip(if self.advanced_dates {
                                "Replace the committer timestamp and UTC offset"
                            } else {
                                "Keep the committer UTC offset"
                            })
                            .disabled(author.error.is_some() || copy_disabled),
                        ),
                ),
            )
            .when(c.signed, |d| {
                d.child(
                    muted("This commit is signed. You can sign it again during review.")
                        .text_color(rgb(GOLD)),
                )
            })
    }
    fn bulk_panel(&self, h: &History, cx: &Context<Self>) -> Div {
        column()
            .gap_3()
            .child(title("Find and replace"))
            .child(muted(format!(
                "Search includes {} loaded commits and your pending edits.",
                h.rows.len()
            )))
            .child(Input::new(&self.find))
            .child(Input::new(&self.replace))
            .child(check(
                "regex",
                "Regular expression",
                self.regex,
                cx,
                |s, v| s.regex = v,
            ))
            .child(check("case", "Match case", self.case, cx, |s, v| {
                s.case = v
            }))
            .child(muted("Fields to search"))
            .children([0, 1, 2, 4, 5].map(|i| {
                check(("field", i), LABELS[i], self.fields[i], cx, move |s, v| {
                    s.fields[i] = v
                })
            }))
            .child(
                row().child(button("scan", "Count", cx, Self::scan)).child(
                    button("stage", "Add to edits", cx, |s, w, cx| {
                        if let Some(m) = s.matches.take() {
                            s.drafts = m.drafts;
                            s.select(s.selected, w, cx);
                            s.say(
                                format!("Pending replacements: {}", m.replacements),
                                false,
                                cx,
                            )
                        }
                    })
                    .primary()
                    .disabled(self.matches.as_ref().is_none_or(|m| m.commits == 0)),
                ),
            )
            .when_some(self.matches.as_ref(), |d, m| {
                d.child(
                    muted(format!(
                        "Replacements: {} · Commits: {}",
                        m.replacements, m.commits
                    ))
                    .text_color(rgb(MINT)),
                )
            })
    }
    fn review_panel(&self, h: &History, cx: &Context<Self>) -> Div {
        let p = self.preview.as_ref().unwrap();
        const PER_PAGE: usize = 40;
        let pages = p.changes.len().div_ceil(PER_PAGE);
        let publication = match p.published {
            Some(0) => "No matches in local remote-tracking branches.".to_owned(),
            Some(n) => format!(
                "Commits on remote-tracking branches: {n}. Check with your team before you rewrite them."
            ),
            None => "Cannot check for published commits. Check the branch manually.".to_owned(),
        };
        column()
            .gap_3()
            .child(title(format!("Review  /  {}", h.repo.branch)))
            .child(muted(h.repo.path.clone()))
            .child(format!(
                "Field edits: {}   ·   Commits to rewrite: {}",
                p.changes.len(),
                p.rewritten_count
            ))
            .child(muted(publication).text_color(rgb(GOLD)))
            .when(p.signed > 0, |d| {
                d.child(
                    muted(format!("Original signatures to remove: {}", p.signed))
                        .text_color(rgb(GOLD)),
                )
            })
            .child(check(
                "resign",
                "Sign again with my key",
                self.prefs.resign,
                cx,
                |s, v| s.prefs.resign = v,
            ))
            .child(check(
                "note",
                "Add a git-knife note",
                self.prefs.note,
                cx,
                |s, v| s.prefs.note = v,
            ))
            .child(button("apply", "Back up and apply", cx, Self::write).primary())
            .when(pages > 1, |d| {
                d.child(
                    row()
                        .child(
                            button("prev-change", "Back", cx, |s, _, _| {
                                s.review_page = s.review_page.saturating_sub(1)
                            })
                            .disabled(self.review_page == 0),
                        )
                        .child(muted(format!("{} / {}", self.review_page + 1, pages)))
                        .child(
                            button("next-change", "Next", cx, |s, _, _| s.review_page += 1)
                                .disabled(self.review_page + 1 >= pages),
                        ),
                )
            })
            .children(
                p.changes
                    .iter()
                    .skip(self.review_page * PER_PAGE)
                    .take(PER_PAGE)
                    .map(|change| {
                        let visible = |v: &str, other: &str| {
                            if change.field == LABELS[3] || change.field == LABELS[6] {
                                return date::review(v, other, self.advanced_dates);
                            }
                            if v.is_empty() {
                                "(empty)".into()
                            } else {
                                v.replace('\r', "␍").replace('\n', "↵\n")
                            }
                        };
                        column()
                            .gap_1()
                            .flex_shrink_0()
                            .border_t_1()
                            .border_color(rgb(EDGE))
                            .pt_3()
                            .child(muted(format!("{}  /  {}", &change.hash[..8], change.field)))
                            .child(
                                div()
                                    .text_color(rgb(0xff9a9e))
                                    .child(format!("− {}", visible(&change.before, &change.after))),
                            )
                            .child(
                                div()
                                    .text_color(rgb(MINT))
                                    .child(format!("+ {}", visible(&change.after, &change.before))),
                            )
                    }),
            )
    }
    fn panel(&self, h: &History, cx: &Context<Self>) -> AnyElement {
        let body = match self.panel {
            Panel::Edit => self.editor_panel(h, cx),
            Panel::Bulk => self.bulk_panel(h, cx),
            Panel::Review => self.review_panel(h, cx),
            Panel::Branches => {
                let branches = h.repo.branches.iter().enumerate().map(|(i, b)| {
                    button(("branch", i), b.clone(), cx, move |s, w, cx| {
                        let r = &s.history.as_ref().unwrap().repo;
                        s.open(r.path.clone(), Some(r.branches[i].clone()), false, w, cx)
                    })
                    .disabled(b == &h.repo.branch)
                });
                column()
                    .gap_2()
                    .child(title("Local branches"))
                    .children(branches)
            }
            Panel::Backups => {
                let backups = h.repo.backups.iter().enumerate().map(|(i, b)| {
                    let info = column()
                        .child(b.time.clone())
                        .child(muted(b.target[..8].to_string()));
                    let restore = button(("restore", i), "Restore…", cx, move |s, _, _| {
                        s.panel = Panel::Restore(i)
                    });
                    row().child(info).child(fill()).child(restore)
                });
                column()
                    .gap_3()
                    .child(title("Backups"))
                    .when(h.repo.backups.is_empty(), |d| {
                        d.child(muted("This branch has no backups."))
                    })
                    .children(backups)
            }
            Panel::Restore(i) => {
                let target = &h.repo.backups[i].target;
                let warning =
                    "Git will save the current tip. Restore stops if the file contents differ.";
                column()
                    .gap_3()
                    .child(title("Restore this branch?"))
                    .child(muted(h.repo.path.clone()))
                    .child(format!(
                        "{}   {}  →  {}",
                        h.repo.branch,
                        &h.repo.tip[..8],
                        &target[..8]
                    ))
                    .child(warning)
                    .child(
                        button("restore-confirm", "Back up and restore", cx, Self::write).primary(),
                    )
            }
            Panel::Discard => {
                let reset = button("confirm-discard", "Discard edits", cx, |s, w, cx| {
                    s.drafts.clear();
                    s.select(s.selected, w, cx);
                    s.say("Edits discarded", false, cx)
                });
                column()
                    .gap_3()
                    .child(title("Discard all edits?"))
                    .child("You will lose all unsaved edits.")
                    .child(reset.danger())
            }
        };
        column()
            .w(px(462.))
            .flex_shrink_0()
            .h_full()
            .bg(rgb(PANEL))
            .border_l_1()
            .border_color(rgb(EDGE))
            .when(self.panel != Panel::Edit, |d| {
                d.child(
                    row().px_4().pt_3().child(
                        button("back", "←  Back to editor", cx, |s, w, cx| {
                            s.select(s.selected, w, cx)
                        })
                        .ghost(),
                    ),
                )
            })
            .child(
                div()
                    .id("side")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_4()
                    .child(body),
            )
            .into_any_element()
    }
}
impl Render for Knife {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = if self.busy {
            column()
                .flex_1()
                .justify_center()
                .items_center()
                .child(title(self.status.clone()))
        } else if let Some(h) = &self.history {
            column().flex_1().child(self.toolbar(h, cx)).child(
                row()
                    .flex_1()
                    .min_h_0()
                    .gap_0()
                    .child(self.list(h, cx))
                    .child(self.panel(h, cx)),
            )
        } else {
            column()
                .flex_1()
                .justify_center()
                .items_center()
                .gap_4()
                .child(
                    div()
                        .text_3xl()
                        .font_weight(FontWeight::BOLD)
                        .child("Commit history"),
                )
                .child(muted(
                    "Open a repository to edit commit messages, dates, or authors.",
                ))
                .child(button("choose", "Select folder", cx, Self::browse).primary())
        };
        column()
            .size_full()
            .text_sm()
            .text_color(rgb(INK))
            .bg(rgb(BASE))
            .child(self.banner(cx))
            .child(body)
            .child(
                row()
                    .min_h(px(38.))
                    .px_4()
                    .py_2()
                    .bg(rgb(PANEL))
                    .border_t_1()
                    .border_color(rgb(EDGE))
                    .child(
                        muted(self.status.clone())
                            .flex_1()
                            .text_color(rgb(if self.error { 0xff9999 } else { MUTED })),
                    )
                    .child(muted("LOCAL").text_color(rgb(MINT))),
            )
    }
}

//! Keep the offset stored in Git, independent of the system time zone.
use chrono::{DateTime, Datelike, Days, Months, NaiveDate, NaiveTime, SecondsFormat};
use gpui::{App, AppContext, Context, Entity, Window};
use gpui::{
    Corner, InteractiveElement, IntoElement, ParentElement, Styled, div, prelude::FluentBuilder,
    px, rgb,
};
use gpui::{FocusHandle, MouseButton, StatefulInteractiveElement, Subscription};
use gpui_component::input::InputState;
use gpui_component::{
    Disableable, IconName, Sizable,
    button::{Button, ButtonVariants},
    popover::Popover,
};
use std::{cell::Cell, rc::Rc};

const DAY: &str = "%d.%m.%Y";
const TIME: &str = "%H:%M:%S";

const PARTS: [std::ops::Range<usize>; 6] = [0..2, 3..5, 6..10, 0..2, 3..5, 6..8];

fn step(value: &str, part: usize, up: bool) -> Option<String> {
    if part < 3 {
        let day = NaiveDate::parse_from_str(value, DAY).ok()?;
        let months = Months::new(if part == 2 { 12 } else { 1 });
        let next = match (part, up) {
            (0, true) => day.checked_add_days(Days::new(1)),
            (0, false) => day.checked_sub_days(Days::new(1)),
            (_, true) => day.checked_add_months(months),
            (_, false) => day.checked_sub_months(months),
        }?;
        return (1969..=9999)
            .contains(&next.year())
            .then(|| next.format(DAY).to_string());
    }
    let range = PARTS[part].clone();
    let number = value.get(range.clone())?.parse::<i32>().ok()?;
    let limit = if part == 3 { 24 } else { 60 };
    let next = (number + if up { 1 } else { -1 }).rem_euclid(limit);
    let mut result = value.to_owned();
    result.replace_range(range, &format!("{next:02}"));
    Some(result)
}

pub fn summary(value: &str) -> String {
    DateTime::parse_from_rfc3339(value)
        .map(|dt| dt.format("%d.%m.%Y %H:%M").to_string())
        .unwrap_or_else(|_| value.to_owned())
}

pub fn review(value: &str, other: &str, advanced: bool) -> String {
    let Ok(dt) = DateTime::parse_from_rfc3339(value) else {
        return value.to_owned();
    };
    let same_offset =
        DateTime::parse_from_rfc3339(other).is_ok_and(|other| other.offset() == dt.offset());
    let format = if advanced || !same_offset {
        "%d.%m.%Y %H:%M:%S UTC%:z"
    } else {
        "%d.%m.%Y %H:%M:%S"
    };
    dt.format(format).to_string()
}

fn combine(day: &str, time: &str, offset: &str) -> Result<String, &'static str> {
    let date = NaiveDate::parse_from_str(day, DAY)
        .ok()
        .filter(|d| d.format(DAY).to_string() == day)
        .ok_or("Enter a valid date in DD.MM.YYYY format.")?;
    let clock = NaiveTime::parse_from_str(time, TIME)
        .ok()
        .filter(|t| t.format(TIME).to_string() == time && !time.ends_with(":60"))
        .ok_or("Enter a time from 00:00:00 to 23:59:59.")?;
    let utc_error = "Enter a UTC offset such as +03:00 or -05:30.";
    let offset = offset.replace('−', "-");
    if offset.len() != 6 || !offset.starts_with(['+', '-']) || offset.as_bytes()[3] != b':' {
        return Err(utc_error);
    }
    let stamp =
        DateTime::parse_from_rfc3339(&format!("{date}T{clock}{offset}")).map_err(|_| utc_error)?;
    if stamp.timestamp() < 0 {
        return Err("Enter a time on or after 1 January 1970 at 00:00 UTC.");
    }
    Ok(stamp.to_rfc3339_opts(SecondsFormat::Secs, false))
}

pub struct DateInputs {
    focus: [FocusHandle; 6],
    digits: Rc<Cell<usize>>,
    wheel: Rc<Cell<gpui::Pixels>>,
    _blur: Vec<Subscription>,
    month: Rc<Cell<NaiveDate>>,
    pub error: Option<&'static str>,
    pub day: Entity<InputState>,
    pub time: Entity<InputState>,
    pub offset: Entity<InputState>,
}

impl DateInputs {
    fn parts(value: &str) -> (String, String, String) {
        // Keep dates outside the RFC 3339 range intact when the user
        // edits other fields.
        match DateTime::parse_from_rfc3339(value) {
            Ok(dt) => (
                dt.format(DAY).to_string(),
                dt.format(TIME).to_string(),
                dt.offset().to_string(),
            ),
            Err(_) => (value.to_owned(), String::new(), String::new()),
        }
    }
    pub fn set(&self, value: &str, w: &mut Window, cx: &mut App) {
        let (day, time, offset) = Self::parts(value);
        self.digits.set(0);
        for (input, text) in [(&self.day, day), (&self.time, time), (&self.offset, offset)] {
            input.update(cx, |s, cx| s.set_value(text, w, cx));
        }
    }

    pub fn new<T: 'static>(value: &str, window: &mut Window, cx: &mut Context<T>) -> Self {
        let (day, time, offset) = Self::parts(value);
        let focus = std::array::from_fn(|_| cx.focus_handle().tab_stop(true));
        let digits = Rc::new(Cell::new(0));
        let wheel = Rc::new(Cell::new(px(0.)));
        let blur = focus
            .iter()
            .map(|handle| {
                let digits = digits.clone();
                let wheel = wheel.clone();
                cx.on_blur(handle, window, move |_, _, _| {
                    digits.set(0);
                    wheel.set(px(0.));
                })
            })
            .collect();
        Self {
            focus,
            digits,
            wheel,
            _blur: blur,
            month: Rc::new(Cell::new(
                NaiveDate::parse_from_str(&day, DAY)
                    .unwrap_or_default()
                    .with_day(1)
                    .unwrap(),
            )),
            error: None,
            day: cx.new(|cx| InputState::new(window, cx).default_value(day)),
            time: cx.new(|cx| InputState::new(window, cx).default_value(time)),
            offset: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("+03:00")
                    .default_value(offset)
            }),
        }
    }

    pub fn value(&self, cx: &App) -> Result<String, &'static str> {
        self.with_offset_from(self, cx)
    }

    pub fn with_offset_from(&self, source: &Self, cx: &App) -> Result<String, &'static str> {
        combine(
            &self.day.read(cx).value(),
            &self.time.read(cx).value(),
            &source.offset.read(cx).value(),
        )
    }
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

impl DateInputs {
    pub fn segments(&self, field: usize, time: bool, cx: &App) -> impl IntoElement + use<> {
        let start = if time { 3 } else { 0 };
        let input = if time { &self.time } else { &self.day };
        let value = input.read(cx).value();
        let mut row = div().flex().items_center().gap_1();
        for part in start..start + 3 {
            if part != start {
                row = row.child(if time { ":" } else { "." });
            }
            let range = PARTS[part].clone();
            let label = value.get(range.clone()).unwrap_or("--").to_owned();
            let arrow = |up: bool| {
                let focus = self.focus[part].clone();
                let digits = self.digits.clone();
                let input = input.clone();
                let id = if up { "increase" } else { "decrease" };
                div()
                    .id((id, field * 6 + part))
                    .debug_selector(|| format!("{id}-{field}-{part}"))
                    .flex()
                    .justify_center()
                    .items_center()
                    .h(px(20.))
                    .rounded_sm()
                    .cursor_pointer()
                    .text_color(rgb(0x9caec2))
                    .hover(|d| d.bg(rgb(0x304251)))
                    .child(
                        gpui_component::Icon::new(if up {
                            IconName::ChevronUp
                        } else {
                            IconName::ChevronDown
                        })
                        .small(),
                    )
                    .on_click(move |_, w, cx| {
                        focus.focus(w);
                        digits.set(0);
                        input.update(cx, |state, cx| {
                            if let Some(next) = step(&state.value(), part, up) {
                                state.set_value(next, w, cx);
                            }
                        });
                    })
            };
            let focus = self.focus.clone();
            let digits = self.digits.clone();
            let target = input.clone();
            let number = div()
                .id(("date-part", field * 6 + part))
                .debug_selector(|| format!("part-{field}-{part}"))
                .track_focus(&focus[part])
                .tab_stop(true)
                .rounded_sm()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .py_1()
                .hover(|d| d.bg(rgb(0x304251)))
                .focus(|d| d.bg(rgb(0x28645e)).text_color(rgb(0xffffff)))
                .child(
                    div()
                        .debug_selector(|| format!("digits-{field}-{part}"))
                        .child(label),
                )
                .on_mouse_down(MouseButton::Left, {
                    let handle = focus[part].clone();
                    let digits = digits.clone();
                    move |_, w, _| {
                        digits.set(0);
                        handle.focus(w);
                    }
                })
                .on_scroll_wheel({
                    let handle = focus[part].clone();
                    let input = input.clone();
                    let digits = digits.clone();
                    let distance = self.wheel.clone();
                    move |event, w, cx| {
                        if !handle.is_focused(w) {
                            return;
                        }
                        let delta = event.delta.pixel_delta(px(32.)).y;
                        if delta == px(0.) {
                            return;
                        }
                        cx.stop_propagation();
                        let total = distance.get() + delta;
                        if total.abs() < px(28.) {
                            distance.set(total);
                            return;
                        }
                        distance.set(px(0.));
                        digits.set(0);
                        input.update(cx, |state, cx| {
                            if let Some(next) = step(&state.value(), part, total > px(0.)) {
                                state.set_value(next, w, cx);
                            }
                        });
                    }
                })
                .on_key_down(move |event, w, cx| {
                    let key = &event.keystroke;
                    if key.modifiers.control || key.modifiers.platform || key.modifiers.alt {
                        return;
                    }
                    let count = digits.replace(0);
                    match key.key.as_str() {
                        "left" if part > 0 => focus[part - 1].focus(w),
                        "right" if part < 5 => focus[part + 1].focus(w),
                        "." | ":" | "/" | "space" => {
                            // A complete number has already advanced the focus.
                            if count > 0 && part < 5 {
                                focus[part + 1].focus(w);
                            }
                        }
                        "backspace" if count == 0 && part > 0 => focus[part - 1].focus(w),
                        "up" | "down" => target.update(cx, |s, cx| {
                            if let Some(next) = step(&s.value(), part, key.key == "up") {
                                s.set_value(next, w, cx);
                            }
                        }),
                        k if (k.len() == 1 && k.as_bytes()[0].is_ascii_digit())
                            || (k == "backspace" && count > 0) =>
                        {
                            let mut text = target.read(cx).value().to_string();
                            let Some(old) = text.get(range.clone()) else {
                                return;
                            };
                            let width = range.len();
                            let mut typed = old[width - count..].to_string();
                            if k == "backspace" {
                                typed.pop();
                            } else {
                                typed.push_str(k);
                            }
                            let replacement = if width == 4 {
                                format!("{typed:_>4}")
                            } else if typed.is_empty() {
                                "__".to_owned()
                            } else {
                                format!("{typed:0>2}")
                            };
                            text.replace_range(range.clone(), &replacement);
                            target.update(cx, |s, cx| s.set_value(text, w, cx));
                            if typed.len() == width {
                                if part < 5 {
                                    focus[part + 1].focus(w);
                                }
                            } else {
                                digits.set(typed.len());
                            }
                        }
                        _ => return,
                    }
                    cx.stop_propagation();
                });
            row = row.child(
                div()
                    .flex()
                    .flex_col()
                    .rounded_md()
                    .bg(rgb(0x101419))
                    .w(px(if part == 2 { 54. } else { 32. }))
                    .child(arrow(true))
                    .child(number)
                    .child(arrow(false)),
            );
        }
        row
    }

    pub fn calendar(&self, field: usize) -> impl IntoElement + use<> {
        let input = self.day.clone();
        let cursor = self.month.clone();
        let trigger = Button::new(("choose-day", field))
            .icon(IconName::Calendar)
            .tooltip("Choose a date");
        let popup = Popover::new(("calendar", field))
            .trigger(trigger)
            .anchor(Corner::BottomLeft)
            .on_open_change({
                let input = input.clone();
                let cursor = cursor.clone();
                move |open, _, cx| {
                    if *open && let Ok(d) = NaiveDate::parse_from_str(&input.read(cx).value(), DAY)
                    {
                        cursor.set(d.with_day(1).unwrap());
                    }
                }
            })
            .content(move |_, _, cx| {
                let first = cursor.get();
                let selected = NaiveDate::parse_from_str(&input.read(cx).value(), DAY).ok();
                let nav = |id: &'static str, text: &'static str, delta: i32| {
                    let cursor = cursor.clone();
                    let next = if delta < 0 {
                        first.checked_sub_months(Months::new(delta.unsigned_abs()))
                    } else {
                        first.checked_add_months(Months::new(delta as u32))
                    }
                    .filter(|d| (1969..=9999).contains(&d.year()));
                    Button::new(id)
                        .ghost()
                        .compact()
                        .small()
                        .label(text)
                        .disabled(next.is_none())
                        .on_click(move |_, w, _| {
                            if let Some(d) = next {
                                cursor.set(d);
                                w.refresh();
                            }
                        })
                };
                let heading = div()
                    .flex()
                    .items_center()
                    .child(nav("prev-year", "«", -12))
                    .child(nav("prev-month", "‹", -1))
                    .child(
                        div()
                            .flex_1()
                            .text_center()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(format!(
                                "{} {}",
                                MONTHS[first.month0() as usize],
                                first.year()
                            )),
                    )
                    .child(nav("next-month", "›", 1))
                    .child(nav("next-year", "»", 12));
                let week = div().flex().children(
                    ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
                        .into_iter()
                        .map(|name| {
                            div()
                                .w(px(40.))
                                .text_center()
                                .text_xs()
                                .text_color(rgb(0x9caec2))
                                .child(name)
                        }),
                );
                let pad = first.weekday().num_days_from_monday();
                let days = (first + Months::new(1))
                    .signed_duration_since(first)
                    .num_days() as u32;
                let weeks = (pad + days).div_ceil(7);
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .w(px(280.))
                    .child(heading)
                    .child(week)
                    .children((0..weeks).map(|row| {
                        div().flex().children((0..7).map(|col| {
                            let cell = div()
                                .w(px(40.))
                                .h(px(32.))
                                .flex()
                                .items_center()
                                .justify_center();
                            let Some(d) = (row * 7 + col + 1)
                                .checked_sub(pad)
                                .and_then(|n| first.with_day(n))
                            else {
                                return cell;
                            };
                            let input = input.clone();
                            let day = d.day();
                            cell.debug_selector(|| format!("day-{field}-{day}")).child(
                                Button::new(("day", day as usize))
                                    .small()
                                    .w(px(36.))
                                    .label(day.to_string())
                                    .map(|b| {
                                        if Some(d) == selected {
                                            b.primary()
                                        } else {
                                            b.ghost()
                                        }
                                    })
                                    .on_click(cx.listener(move |popover, _, w, cx| {
                                        input.update(cx, |s, cx| {
                                            s.set_value(d.format(DAY).to_string(), w, cx)
                                        });
                                        popover.dismiss(w, cx);
                                        w.refresh();
                                    })),
                            )
                        }))
                    }))
            });
        div()
            .id(("date-trigger", field))
            .debug_selector(|| format!("calendar-{field}"))
            .child(popup)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_local_time_seconds_and_offset() {
        let v = combine("29.02.2024", "23:59:07", "-03:30").unwrap();
        assert_eq!(v, "2024-02-29T23:59:07-03:30");
        assert_eq!(review(&v, &v, true), "29.02.2024 23:59:07 UTC-03:30");
        assert_eq!(review(&v, &v, false), "29.02.2024 23:59:07");
        assert_eq!(
            review(&v, "2024-02-29T23:59:07+03:00", false),
            "29.02.2024 23:59:07 UTC-03:30"
        );
        assert_eq!(
            combine("01.01.1970", "05:45:00", "+05:45").unwrap(),
            "1970-01-01T05:45:00+05:45"
        );
        assert_eq!(
            combine("31.12.1969", "23:30:00", "−00:30").unwrap(),
            "1969-12-31T23:30:00-00:30"
        );
    }
    #[test]
    fn rejects_incomplete_and_impossible_dates() {
        for d in ["29.02.2023", "31.04.2026", "01.01.", ""] {
            assert!(combine(d, "12:00:00", "+00:00").is_err());
        }
        for t in ["24:00:00", "23:59:60", "12:60:12", "09:15", ""] {
            assert!(combine("01.01.2026", t, "+00:00").is_err());
        }
        for z in ["+24:00", "-01:60", "Z", "+0900", "00:00", ""] {
            assert!(combine("01.01.2026", "12:00:00", z).is_err());
        }
        assert!(combine("01.01.1970", "00:00:00", "+01:00").is_err());
    }
}

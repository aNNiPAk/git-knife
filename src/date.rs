//! Keep the offset stored in Git, independent of the system time zone.
use chrono::{DateTime, Datelike, Months, NaiveDate, NaiveTime, SecondsFormat};
use gpui::{App, AppContext, Context, Entity, Window};
use gpui::{
    Corner, InteractiveElement, IntoElement, ParentElement, Styled, div, prelude::FluentBuilder,
    px, rgb,
};
use gpui_component::input::InputState;
use gpui_component::{
    Disableable, IconName, Sizable,
    button::{Button, ButtonVariants},
    popover::Popover,
};
use std::{cell::Cell, rc::Rc};

const DAY: &str = "%d.%m.%Y";
const TIME: &str = "%H:%M:%S";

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
    month: Rc<Cell<NaiveDate>>,
    pub error: Option<&'static str>,
    pub day: Entity<InputState>,
    pub time: Entity<InputState>,
    pub offset: Entity<InputState>,
}

impl DateInputs {
    fn parts(value: &str) -> (String, String, String) {
        // Git Keep dates outside the RFC 3339 range intact when the user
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
        for (input, text) in [(&self.day, day), (&self.time, time), (&self.offset, offset)] {
            input.update(cx, |s, cx| s.set_value(text, w, cx));
        }
    }

    pub fn new<T: 'static>(value: &str, window: &mut Window, cx: &mut Context<T>) -> Self {
        let (day, time, offset) = Self::parts(value);
        Self {
            month: Rc::new(Cell::new(
                NaiveDate::parse_from_str(&day, DAY)
                    .unwrap_or_default()
                    .with_day(1)
                    .unwrap(),
            )),
            error: None,
            day: cx.new(|cx| {
                InputState::new(window, cx)
                    .mask_pattern("99.99.9999")
                    .default_value(day)
            }),
            time: cx.new(|cx| {
                InputState::new(window, cx)
                    .mask_pattern("99:99:99")
                    .default_value(time)
            }),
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

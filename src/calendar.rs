//! Google Calendar через секретный iCal-адрес: только чтение.
//!
//! Календарь скачивается фоновым потоком (URL и интервал задаёт UI), разбирается
//! и превращается в ближайшие события. Повторяющиеся события (RRULE) разворачиваются
//! библиотекой `rrule`; исключения (EXDATE) учитываются.

use chrono::{
    DateTime, Datelike, Duration as ChronoDuration, Local, NaiveDate, NaiveDateTime, TimeZone,
    Weekday,
};
use chrono_tz::Tz as ChronoTz;
use ical::IcalParser;
use ical::parser::ical::component::IcalEvent;
use ical::property::Property;
use rrule::{RRuleSet, Tz as RuleTz};

/// На сколько дней вперёд показывать события.
pub const DEFAULT_DAYS: i64 = 7;
/// Больше событий в виджете всё равно не поместится.
const MAX_EVENTS: usize = 50;
/// Защита от бесконечных RRULE при разворачивании.
const MAX_OCCURRENCES: u16 = 200;

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub start: DateTime<Local>,
    pub end: DateTime<Local>,
    pub all_day: bool,
    pub summary: String,
}

impl Event {
    /// Префикс строки: «сегодня 14:00», «завтра, весь день», «пн 07.12 09:00».
    pub fn when(&self) -> String {
        self.when_on(Local::now().date_naive())
    }

    fn when_on(&self, today: NaiveDate) -> String {
        let date = self.start.date_naive();
        let day = if date == today {
            "сегодня".to_owned()
        } else if today.succ_opt() == Some(date) {
            "завтра".to_owned()
        } else {
            format!(
                "{} {:02}.{:02}",
                weekday_ru(date.weekday()),
                date.day(),
                date.month()
            )
        };

        if self.all_day {
            format!("{day}, весь день")
        } else {
            format!("{day} {}", self.start.format("%H:%M"))
        }
    }

    /// Полный текст строки — им же меряем высоту при отрисовке.
    pub fn row_text(&self) -> String {
        format!("{} · {}", self.when(), self.summary)
    }
}

/// Скачивает и разбирает календарь. Блокирующий вызов — только из фонового потока.
pub fn fetch(url: &str, days: i64) -> Result<Vec<Event>, String> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(20)))
        .build();
    let agent = ureq::Agent::new_with_config(config);

    let mut response = agent
        .get(url)
        .call()
        .map_err(|err| format!("календарь: {err}"))?;
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|err| format!("календарь: {err}"))?;

    parse_at(&body, Local::now(), days)
}

fn parse_at(body: &str, now: DateTime<Local>, days: i64) -> Result<Vec<Event>, String> {
    let today = now.date_naive();
    let window_start = start_of_day(today, &now);
    let window_end = start_of_day(
        today + ChronoDuration::days(days.max(1)),
        &now,
    );

    let parser = IcalParser::new(std::io::Cursor::new(body));
    let mut events = Vec::new();

    for calendar in parser {
        let calendar = calendar.map_err(|err| format!("iCal: {err}"))?;
        for event in &calendar.events {
            collect_event(event, now, window_start, window_end, &mut events);
        }
    }

    events.sort_by_key(|event| event.start);
    events.dedup_by(|a, b| a.start == b.start && a.summary == b.summary);
    events.truncate(MAX_EVENTS);
    Ok(events)
}

/// Полночь локального дня. Если время неоднозначное/пропущено — берём ближайшее.
fn start_of_day(date: NaiveDate, fallback: &DateTime<Local>) -> DateTime<Local> {
    let naive = date.and_hms_opt(0, 0, 0).unwrap_or_else(|| fallback.naive_local());
    Local
        .from_local_datetime(&naive)
        .earliest()
        .unwrap_or_else(|| *fallback)
}

fn collect_event(
    event: &IcalEvent,
    now: DateTime<Local>,
    window_start: DateTime<Local>,
    window_end: DateTime<Local>,
    out: &mut Vec<Event>,
) {
    if property(event, "STATUS").is_some_and(|status| {
        status
            .value
            .as_deref()
            .is_some_and(|value| value.eq_ignore_ascii_case("CANCELLED"))
    }) {
        return;
    }

    let Some(dtstart) = property(event, "DTSTART") else {
        return;
    };
    let Some(start_raw) = parse_date(dtstart) else {
        return;
    };
    let Some(start) = instant(&start_raw) else {
        return;
    };

    let duration = duration_of(event, &start_raw, start);
    let summary = property(event, "SUMMARY")
        .and_then(|prop| prop.value.as_deref())
        .map(unescape)
        .unwrap_or_else(|| "без названия".to_owned());

    let starts = match expand_recurrence(event, dtstart, start, window_start, window_end) {
        Some(dates) => dates,
        None => vec![start],
    };

    for occurrence in starts {
        let start_local = occurrence.with_timezone(&Local);
        let end_local = start_local + duration;
        if end_local < now || start_local >= window_end {
            continue;
        }

        out.push(Event {
            start: start_local,
            end: end_local,
            all_day: start_raw.all_day,
            summary: summary.clone(),
        });
    }
}

/// Разворачивает RRULE в окне видимости. `None` — правило битое или его нет.
fn expand_recurrence(
    event: &IcalEvent,
    dtstart: &Property,
    start: DateTime<RuleTz>,
    window_start: DateTime<Local>,
    window_end: DateTime<Local>,
) -> Option<Vec<DateTime<RuleTz>>> {
    if property(event, "RRULE").is_none() {
        return None;
    }

    let mut lines = vec![property_line(dtstart)];
    for prop in &event.properties {
        if matches!(
            prop.name.as_str(),
            "RRULE" | "EXDATE" | "RDATE" | "EXRULE"
        ) {
            lines.push(property_line(prop));
        }
    }

    let set: RRuleSet = lines.join("\n").parse().ok()?;
    // `after` не включает само время, поэтому берём на секунду раньше полуночи.
    let after = (window_start - ChronoDuration::seconds(1)).with_timezone(&RuleTz::UTC);
    let before = window_end.with_timezone(&RuleTz::UTC);
    let dates = set.after(after).before(before).all(MAX_OCCURRENCES).dates;
    if dates.is_empty() {
        // Даже если правило не дало вхождений в окне, исходное событие могло быть раньше.
        return Some(vec![start]);
    }
    Some(dates)
}

fn duration_of(event: &IcalEvent, start_raw: &RawDate, start: DateTime<RuleTz>) -> ChronoDuration {
    if let Some(dtend) = property(event, "DTEND")
        && let Some(end_raw) = parse_date(dtend)
        && let Some(end) = instant(&end_raw)
    {
        let duration = end.signed_duration_since(start);
        if duration >= ChronoDuration::zero() {
            return duration;
        }
    }

    if let Some(duration) = property(event, "DURATION")
        .and_then(|prop| prop.value.as_deref())
        .and_then(parse_duration)
    {
        return duration;
    }

    if start_raw.all_day {
        ChronoDuration::days(1)
    } else {
        ChronoDuration::zero()
    }
}

#[derive(Debug, Clone, Copy)]
struct RawDate {
    naive: NaiveDateTime,
    tz: RuleTz,
    all_day: bool,
}

fn parse_date(prop: &Property) -> Option<RawDate> {
    let value = prop.value.as_deref()?.trim();
    let (naive, all_day) = parse_naive(value)?;

    let tz = if value.ends_with('Z') {
        RuleTz::UTC
    } else if let Some(tzid) = param(prop, "TZID") {
        tzid.parse::<ChronoTz>()
            .map(RuleTz::from)
            .unwrap_or(RuleTz::LOCAL)
    } else {
        RuleTz::LOCAL
    };

    Some(RawDate { naive, tz, all_day })
}

/// Разбирает `20261206`, `20261206T140000`, `20261206T140000Z`.
fn parse_naive(value: &str) -> Option<(NaiveDateTime, bool)> {
    let value = value.trim();
    let cleaned = value.trim_end_matches('Z');

    if cleaned.len() == 8 {
        let date = NaiveDate::parse_from_str(cleaned, "%Y%m%d").ok()?;
        return Some((date.and_hms_opt(0, 0, 0)?, true));
    }

    let format = if cleaned.len() >= 15 {
        "%Y%m%dT%H%M%S"
    } else {
        "%Y%m%dT%H%M"
    };
    NaiveDateTime::parse_from_str(cleaned, format)
        .ok()
        .map(|naive| (naive, false))
}

fn instant(raw: &RawDate) -> Option<DateTime<RuleTz>> {
    raw.tz.from_local_datetime(&raw.naive).earliest()
}

/// Восстанавливает строку свойства для `rrule`/`ical` (`NAME;PARAM=VALUE:VALUE`).
fn property_line(prop: &Property) -> String {
    let mut line = prop.name.clone();
    if let Some(params) = &prop.params {
        for (name, values) in params {
            line.push(';');
            line.push_str(name);
            line.push('=');
            line.push_str(&values.join(","));
        }
    }
    line.push(':');
    line.push_str(prop.value.as_deref().unwrap_or(""));
    line
}

fn property<'a>(event: &'a IcalEvent, name: &str) -> Option<&'a Property> {
    event.properties.iter().find(|prop| prop.name == name)
}

fn param<'a>(prop: &'a Property, name: &str) -> Option<&'a str> {
    prop.params
        .as_ref()?
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))?
        .1
        .first()
        .map(String::as_str)
}

/// ISO-8601 длительность: `PT1H30M`, `P1D`, `P2W`.
fn parse_duration(value: &str) -> Option<ChronoDuration> {
    let mut rest = value.trim();
    let negative = rest.starts_with('-');
    rest = rest.trim_start_matches(['-', '+']);
    rest = rest.strip_prefix('P')?;

    let mut total = 0i64;
    let mut number = String::new();
    let mut in_time = false;

    for ch in rest.chars() {
        match ch {
            'T' | 't' => in_time = true,
            '0'..='9' => number.push(ch),
            unit => {
                let n: i64 = number.parse().ok()?;
                number.clear();
                let seconds = match unit {
                    'W' | 'w' => n * 7 * 86_400,
                    'D' | 'd' => n * 86_400,
                    'H' | 'h' if in_time => n * 3_600,
                    'M' | 'm' if in_time => n * 60,
                    'S' | 's' if in_time => n,
                    _ => return None,
                };
                total += seconds;
            }
        }
    }

    Some(ChronoDuration::seconds(if negative { -total } else { total }))
}

/// Снимает экранирование текста iCalendar.
fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();

    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') | Some('N') => out.push('\n'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }

    out
}

fn weekday_ru(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Mon => "пн",
        Weekday::Tue => "вт",
        Weekday::Wed => "ср",
        Weekday::Thu => "чт",
        Weekday::Fri => "пт",
        Weekday::Sat => "сб",
        Weekday::Sun => "вс",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(year: i32, month: u32, day: u32, hour: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(year, month, day, hour, 0, 0)
            .single()
            .expect("локальное время")
    }

    const CALENDAR: &str = "BEGIN:VCALENDAR\r\n\
VERSION:2.0\r\n\
BEGIN:VEVENT\r\n\
UID:1\r\n\
DTSTART;TZID=Europe/Warsaw:20261206T140000\r\n\
DTEND;TZID=Europe/Warsaw:20261206T150000\r\n\
SUMMARY:Встреча\\, офис\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:2\r\n\
DTSTART;VALUE=DATE:20261207\r\n\
DTEND;VALUE=DATE:20261208\r\n\
SUMMARY:Отпуск\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:3\r\n\
DTSTART:20261207T090000Z\r\n\
DTEND:20261207T100000Z\r\n\
SUMMARY:Созвон\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:4\r\n\
DTSTART;TZID=Europe/Warsaw:20261201T090000\r\n\
DTEND;TZID=Europe/Warsaw:20261201T093000\r\n\
RRULE:FREQ=DAILY;COUNT=10\r\n\
EXDATE;TZID=Europe/Warsaw:20261207T090000\r\n\
SUMMARY:Зарядка\r\n\
END:VEVENT\r\n\
BEGIN:VEVENT\r\n\
UID:5\r\n\
DTSTART;TZID=Europe/Warsaw:20261201T080000\r\n\
DTEND;TZID=Europe/Warsaw:20261201T083000\r\n\
STATUS:CANCELLED\r\n\
SUMMARY:Отменённое\r\n\
END:VEVENT\r\n\
END:VCALENDAR\r\n";

    #[test]
    fn parses_single_all_day_and_recurring_events() {
        let now = at(2026, 12, 6, 12);
        let events = parse_at(CALENDAR, now, 7).expect("разбор");

        // Встреча сегодня, отпуск завтра, созвон завтра, зарядка 7-10 декабря
        // (6 декабря уже прошла, 7-е исключено EXDATE).
        assert_eq!(events.len(), 6);

        assert_eq!(events[0].summary, "Встреча, офис");
        assert_eq!(events[0].when_on(now.date_naive()), "сегодня 14:00");

        assert!(events.iter().any(|event| event.summary == "Отпуск" && event.all_day));
        assert!(events.iter().any(|event| event.summary == "Созвон"));

        let charge: Vec<_> = events.iter().filter(|event| event.summary == "Зарядка").collect();
        assert_eq!(charge.len(), 3);
        assert_eq!(charge[0].start.date_naive(), NaiveDate::from_ymd_opt(2026, 12, 8).unwrap());

        assert!(!events.iter().any(|event| event.summary == "Отменённое"));
    }

    #[test]
    fn past_events_are_hidden() {
        let now = at(2026, 12, 6, 16);
        let events = parse_at(CALENDAR, now, 7).expect("разбор");
        assert!(!events.iter().any(|event| event.summary == "Встреча, офис"));
    }

    #[test]
    fn respects_visible_window() {
        let now = at(2026, 12, 6, 12);
        let events = parse_at(CALENDAR, now, 1).expect("разбор");
        // Только сегодняшние события, до полуночи.
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].summary, "Встреча, офис");
    }

    #[test]
    fn parses_duration_and_escapes() {
        assert_eq!(parse_duration("PT1H30M"), Some(ChronoDuration::minutes(90)));
        assert_eq!(parse_duration("P1D"), Some(ChronoDuration::days(1)));
        assert_eq!(parse_duration("P2W"), Some(ChronoDuration::days(14)));
        assert_eq!(parse_duration("мусор"), None);
        assert_eq!(unescape(r"a\,b\;c\\d\nnext"), "a,b;c\\d\nnext");
    }
}

// SPDX-License-Identifier: GPL-3.0-or-later
//! German date formatting for the clock display (no locale database needed).

const WEEKDAYS: [&str; 7] = [
    "Montag",
    "Dienstag",
    "Mittwoch",
    "Donnerstag",
    "Freitag",
    "Samstag",
    "Sonntag",
];
const MONTHS: [&str; 12] = [
    "Januar",
    "Februar",
    "März",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];

/// "Sonntag, 27. Dezember 2026". `weekday` counts from Monday = 0, `month` from 1.
pub fn format_date_de(weekday: u32, day: u32, month: u32, year: i32) -> String {
    let wd = WEEKDAYS.get(weekday as usize).copied().unwrap_or("");
    let mo = MONTHS
        .get(month.saturating_sub(1) as usize)
        .copied()
        .unwrap_or("");
    format!("{wd}, {day}. {mo} {year}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn formats_german_dates() {
        assert_eq!(
            super::format_date_de(6, 27, 12, 2026),
            "Sonntag, 27. Dezember 2026"
        );
        assert_eq!(super::format_date_de(0, 1, 3, 2027), "Montag, 1. März 2027");
    }
}

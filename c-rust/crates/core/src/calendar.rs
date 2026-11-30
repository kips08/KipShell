//! Month math and Indonesian names for the clock's calendar panel. Weeks start on Monday.

pub const MONTHS: [&str; 12] =
    ["Januari", "Februari", "Maret", "April", "Mei", "Juni", "Juli", "Agustus", "September", "Oktober", "November", "Desember"];
/// Monday first.
pub const DAYS: [&str; 7] = ["Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu", "Minggu"];
/// Two letters, so Senin, Selasa and Sabtu read apart.
pub const INITIALS: [&str; 7] = ["Sn", "Sl", "Rb", "Km", "Jm", "Sb", "Mg"];

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// 0 = Monday … 6 = Sunday.
pub fn weekday(year: i32, month: u32, day: u32) -> u32 {
    // Sakamoto's method (0 = Sunday), shifted to Monday first.
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    let sunday0 = (y + y / 4 - y / 100 + y / 400 + T[month as usize - 1] + day as i32).rem_euclid(7);
    ((sunday0 + 6) % 7) as u32
}

/// The month `delta` months from (year, month).
pub fn shift(year: i32, month: u32, delta: i32) -> (i32, u32) {
    let index = year * 12 + month as i32 - 1 + delta;
    (index.div_euclid(12), index.rem_euclid(12) as u32 + 1)
}

/// Six weeks of (day, in this month), from the Monday on or before the 1st, so the grid's
/// height never changes between months.
pub fn grid(year: i32, month: u32) -> [(u32, bool); 42] {
    let lead = weekday(year, month, 1);
    let (py, pm) = shift(year, month, -1);
    let (before, days) = (days_in_month(py, pm), days_in_month(year, month));
    std::array::from_fn(|i| {
        let i = i as u32;
        if i < lead {
            (before - lead + i + 1, false)
        } else if i - lead < days {
            (i - lead + 1, true)
        } else {
            (i - lead - days + 1, false)
        }
    })
}

/// "29 November 2026".
pub fn long_date(year: i32, month: u32, day: u32) -> String {
    format!("{day} {} {year}", MONTHS[month as usize - 1])
}

/// How long ago a notification came, Notification Center style ("5 mnt lalu"); times are unix
/// seconds.
pub fn ago(now: i64, then: i64) -> String {
    let secs = (now - then).max(0);
    match secs {
        0..60 => "Baru saja".to_owned(),
        60..3600 => format!("{} mnt lalu", secs / 60),
        3600..86_400 => format!("{} jam lalu", secs / 3600),
        86_400..172_800 => "Kemarin".to_owned(),
        _ => format!("{} hari lalu", secs / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekdays_are_monday_first() {
        assert_eq!(weekday(2026, 11, 29), 6, "a Sunday");
        assert_eq!(weekday(2026, 11, 30), 0, "a Monday");
        assert_eq!(weekday(2024, 2, 29), 3, "a Thursday");
        assert_eq!(weekday(2000, 1, 1), 5, "a Saturday");
    }

    #[test]
    fn month_lengths_know_leap_years() {
        assert_eq!((days_in_month(2024, 2), days_in_month(2026, 2), days_in_month(1900, 2), days_in_month(2000, 2)), (29, 28, 28, 29));
        assert_eq!((days_in_month(2026, 11), days_in_month(2026, 12)), (30, 31));
    }

    #[test]
    fn shifting_crosses_years() {
        assert_eq!(shift(2026, 12, 1), (2027, 1));
        assert_eq!(shift(2026, 1, -1), (2025, 12));
        assert_eq!(shift(2026, 5, -17), (2024, 12));
    }

    #[test]
    fn grid_starts_on_the_monday_before_the_first() {
        let g = grid(2026, 11);
        // 1 November 2026 is a Sunday: the row starts on Monday 26 October.
        assert_eq!(&g[..7], &[(26, false), (27, false), (28, false), (29, false), (30, false), (31, false), (1, true)]);
        assert_eq!(g[35], (30, true));
        assert_eq!(g[36], (1, false));
        assert_eq!(g[41], (6, false));
    }

    #[test]
    fn a_month_starting_on_monday_has_no_leading_days() {
        // 1 June 2026 is a Monday.
        assert_eq!(grid(2026, 6)[0], (1, true));
    }

    #[test]
    fn initials_are_unique_and_monday_first() {
        let unique: std::collections::HashSet<_> = INITIALS.iter().collect();
        assert_eq!(unique.len(), 7);
        assert_eq!((INITIALS[0], INITIALS[6]), ("Sn", "Mg"));
    }

    #[test]
    fn long_date_is_indonesian() {
        assert_eq!(long_date(2026, 11, 29), "29 November 2026");
    }
}

#[cfg(test)]
mod ago_tests {
    use super::ago;

    #[test]
    fn ago_reads_like_notification_center() {
        let now = 1_800_000_000;
        assert_eq!(ago(now, now - 20), "Baru saja");
        assert_eq!(ago(now, now - 5 * 60), "5 mnt lalu");
        assert_eq!(ago(now, now - 3 * 3600 - 10), "3 jam lalu");
        assert_eq!(ago(now, now - 30 * 3600), "Kemarin");
        assert_eq!(ago(now, now - 4 * 86400), "4 hari lalu");
        assert_eq!(ago(now, now + 90), "Baru saja", "a clock that ran back never says the future");
    }
}

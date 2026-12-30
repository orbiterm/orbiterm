//! The days' and months' names in the app's language, and a day written out. (The catalogs hold only a few of them.)

use crate::i18n::lang;

const MONTHS: [[&str; 12]; 2] = [
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
    ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"],
];
const MONTHS_SHORT: [[&str; 12]; 2] = [
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
    ["Oca", "Şub", "Mar", "Nis", "May", "Haz", "Tem", "Ağu", "Eyl", "Eki", "Kas", "Ara"],
];
const WEEKDAYS: [[&str; 7]; 2] = [
    ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"],
    ["Pazartesi", "Salı", "Çarşamba", "Perşembe", "Cuma", "Cumartesi", "Pazar"],
];
const WEEKDAYS_SHORT: [[&str; 7]; 2] = [["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"], ["Pzt", "Sal", "Çar", "Per", "Cum", "Cmt", "Paz"]];

fn turkish() -> usize {
    usize::from(lang() == "tr")
}

/// The month's name, January being 0: "November", "Kasım".
pub fn month(month0: u32) -> &'static str {
    MONTHS[turkish()][month0 as usize % 12]
}

/// "Nov", "Kas".
pub fn month_short(month0: u32) -> &'static str {
    MONTHS_SHORT[turkish()][month0 as usize % 12]
}

/// The day's name, Monday being 0: "Friday", "Cuma".
pub fn weekday(monday0: usize) -> &'static str {
    WEEKDAYS[turkish()][monday0 % 7]
}

/// "Fri", "Cum".
pub fn weekday_short(monday0: usize) -> &'static str {
    WEEKDAYS_SHORT[turkish()][monday0 % 7]
}

/// A day with its month whole (January being 1): "December 3, 2026" and "3 Aralık 2026", the year only when it is given.
pub fn day_text(day: u32, month1: u32, year: Option<i32>) -> String {
    let name = month(month1.clamp(1, 12) - 1);
    let tr = turkish() == 1;
    let short = if tr { format!("{day} {name}") } else { format!("{name} {day}") };
    match year {
        Some(y) if tr => format!("{short} {y}"),
        Some(y) => format!("{short}, {y}"),
        None => short,
    }
}

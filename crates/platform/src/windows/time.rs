//! A moment as text, the way this user reads dates.

use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Globalization::{DATE_SHORTDATE, GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows::core::PCWSTR;

/// Seconds from 1601, where Windows starts counting, to 1970.
const BEFORE_1970: u64 = 11_644_473_600;

fn text(buffer: &[u16], written: i32) -> String {
    let end = usize::try_from(written).unwrap_or(0).saturating_sub(1);
    String::from_utf16_lossy(&buffer[..end.min(buffer.len())])
}
/// Date and time in the time zone and the short format of this computer.
pub fn local_time(at: SystemTime) -> String {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    let ticks = (since.as_secs() + BEFORE_1970) * 10_000_000 + u64::from(since.subsec_nanos() / 100);
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut world, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let (mut date, mut time) = ([0; 80], [0; 80]);
    // SAFETY: every pointer is to a value on this stack that outlives its call.
    unsafe {
        if FileTimeToSystemTime(&file, &mut world).is_err()
            || SystemTimeToTzSpecificLocalTime(None, &world, &mut local).is_err()
        {
            return String::new();
        }
        let user = PCWSTR::null();
        let d = GetDateFormatEx(user, DATE_SHORTDATE, Some(&local), None, Some(&mut date), None);
        let t = GetTimeFormatEx(user, TIME_NOSECONDS, Some(&local), None, Some(&mut time));
        format!("{} {}", text(&date, d), text(&time, t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_a_date_and_a_time() {
        let text = local_time(UNIX_EPOCH + std::time::Duration::from_secs(1_798_000_000));
        assert!(text.contains("26") && text.chars().filter(char::is_ascii_digit).count() >= 7, "{text}");
    }
}

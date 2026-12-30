//! DeskCal core logic: tasks, calendar math, merge, rollover, reminders, sync config.
//! Platform independent and unit tested; the Windows UI lives in main.rs.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub title: String,
    /// YYYY-MM-DD
    pub date: String,
    /// HH:MM, optional
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    #[serde(default)]
    pub done: bool,
    /// minutes before `time` to remind; None = no reminder
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remind: Option<i64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// unix seconds; merge key (newer wins)
    pub updated_at: i64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TaskFile {
    pub version: u32,
    pub tasks: Vec<Task>,
}

impl TaskFile {
    pub fn new() -> Self { Self { version: 1, tasks: vec![] } }
    pub fn visible(&self) -> Vec<&Task> { self.tasks.iter().filter(|t| !t.deleted).collect() }
    pub fn on_date<'a>(&'a self, date: &str) -> Vec<&'a Task> {
        let mut v: Vec<_> = self.visible().into_iter().filter(|t| t.date == date).collect();
        v.sort_by(|a, b| a.time.cmp(&b.time).then(a.title.cmp(&b.title)));
        v
    }
    pub fn upsert(&mut self, task: Task) {
        if let Some(old) = self.tasks.iter_mut().find(|t| t.id == task.id) { *old = task; }
        else { self.tasks.push(task); }
    }
}

/// Merge two task files; per id the larger updated_at wins (tombstones included).
pub fn merge(a: &TaskFile, b: &TaskFile) -> TaskFile {
    let mut map: BTreeMap<String, Task> = BTreeMap::new();
    for t in a.tasks.iter().chain(b.tasks.iter()) {
        match map.get(&t.id) {
            Some(old) if old.updated_at >= t.updated_at => {}
            _ => { map.insert(t.id.clone(), t.clone()); }
        }
    }
    TaskFile { version: 1, tasks: map.into_values().collect() }
}

/// Unfinished tasks dated before `today` roll over to today (CalendarTask-style).
/// Returns how many moved. `now` stamps updated_at so the rollover syncs.
pub fn rollover(file: &mut TaskFile, today: &str, now: i64) -> usize {
    let mut n = 0;
    for t in file.tasks.iter_mut() {
        if !t.done && !t.deleted && t.date.as_str() < today {
            t.date = today.to_string();
            t.updated_at = now;
            n += 1;
        }
    }
    n
}

/// Tasks whose reminder fires in (now-60, now] seconds-of-day terms.
/// `today` YYYY-MM-DD, `now_min` minutes since midnight.
pub fn due_reminders<'a>(file: &'a TaskFile, today: &str, now_min: i64) -> Vec<&'a Task> {
    file.visible().into_iter().filter(|t| {
        if t.done || t.date != today { return false; }
        match (&t.time, t.remind) {
            (Some(time), Some(rem)) => parse_hm(time).map(|m| m - rem == now_min).unwrap_or(false),
            _ => false,
        }
    }).collect()
}

pub fn parse_hm(s: &str) -> Option<i64> {
    let (h, m) = s.split_once(':')?;
    Some(h.parse::<i64>().ok()? * 60 + m.parse::<i64>().ok()?)
}

// ---------- calendar math (proleptic Gregorian, no chrono) ----------
pub fn is_leap(y: i64) -> bool { (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 }
pub fn days_in_month(y: i64, m: u32) -> u32 {
    match m { 1|3|5|7|8|10|12 => 31, 4|6|9|11 => 30, 2 => if is_leap(y) {29} else {28}, _ => 0 }
}
/// Days since 1970-01-01 (Howard Hinnant's algorithm).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = ((m + 9) % 12) as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe/1460 + doe/36524 - doe/146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365*yoe + yoe/4 - yoe/100);
    let mp = (5*doy + 2)/153;
    let d = (doy - (153*mp+2)/5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}
/// 0 = Monday .. 6 = Sunday
pub fn weekday(y: i64, m: u32, d: u32) -> u32 {
    ((days_from_civil(y, m, d) + 3).rem_euclid(7)) as u32 // 1970-01-01 was Thursday
}
pub fn fmt_date(y: i64, m: u32, d: u32) -> String { format!("{y:04}-{m:02}-{d:02}") }
pub fn today_from_unix(now: i64, tz_offset_min: i64) -> (String, i64) {
    let local = now + tz_offset_min * 60;
    let days = local.div_euclid(86400);
    let (y, m, d) = civil_from_days(days);
    (fmt_date(y, m, d), local.rem_euclid(86400) / 60)
}
/// 6x7 grid of (date_string, in_month) starting Monday.
pub fn month_grid(y: i64, m: u32) -> Vec<(String, bool)> {
    let first = days_from_civil(y, m, 1);
    let start = first - weekday(y, m, 1) as i64;
    (0..42).map(|i| {
        let (cy, cm, cd) = civil_from_days(start + i);
        (fmt_date(cy, cm, cd), cm == m && cy == y)
    }).collect()
}
pub fn shift_month(y: i64, m: u32, delta: i64) -> (i64, u32) {
    let total = y * 12 + (m as i64 - 1) + delta;
    (total.div_euclid(12), (total.rem_euclid(12) + 1) as u32)
}

// ---------- config & storage ----------
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    /// "local" | "gist" | "webdav"
    #[serde(default = "d_local")] pub sync: String,
    #[serde(default)] pub gist_id: String,
    /// Token stays in this local config only; never commit it. Env DESKCAL_GIST_TOKEN overrides.
    #[serde(default)] pub gist_token: String,
    #[serde(default)] pub webdav_url: String,
    #[serde(default)] pub webdav_user: String,
    #[serde(default)] pub webdav_pass: String,
    #[serde(default = "d_poll")] pub poll_secs: u64,
    /// "bottom" (desktop layer) | "top" | "normal"
    #[serde(default = "d_bottom")] pub layer: String,
    #[serde(default)] pub dark: bool,
    #[serde(default = "d_motion")] pub motion: String, // full|reduced|off
    #[serde(default)] pub autostart: bool,
    #[serde(default = "d_tz")] pub tz_offset_min: i64,
    #[serde(default)] pub lunar: bool, // placeholder toggle, see docs
}
fn d_local() -> String { "local".into() }
fn d_poll() -> u64 { 60 }
fn d_bottom() -> String { "bottom".into() }
fn d_motion() -> String { "full".into() }
fn d_tz() -> i64 { 480 } // Asia/Shanghai default; edit in config
impl Default for Config {
    fn default() -> Self { serde_json::from_str("{}").unwrap() }
}

pub fn data_dir() -> PathBuf {
    if let Ok(d) = std::env::var("DESKCAL_DIR") { return PathBuf::from(d); }
    std::env::current_exe().ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}
pub fn load_tasks(path: &Path) -> TaskFile {
    std::fs::read_to_string(path).ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(TaskFile::new)
}
pub fn save_tasks(path: &Path, f: &TaskFile) -> std::io::Result<()> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(f).unwrap())?;
    std::fs::rename(&tmp, path)
}
pub fn load_config(path: &Path) -> Config {
    std::fs::read_to_string(path).ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}
pub fn new_id(now: i64, salt: u64) -> String { format!("t{now:x}-{salt:x}") }

/// Apple-style motion tokens (shared vocabulary with FusionDesk skins).
pub struct Motion { pub spring: &'static str, pub micro_ms: u32, pub state_ms: u32, pub page_ms: u32, pub press_scale: f32 }
pub const MOTION: Motion = Motion { spring: "cubic-bezier(.34,1.56,.64,1)", micro_ms: 120, state_ms: 250, page_ms: 450, press_scale: 0.96 };

#[cfg(test)]
mod tests {
    use super::*;
    fn t(id: &str, date: &str, done: bool, upd: i64) -> Task {
        Task { id: id.into(), title: id.into(), date: date.into(), time: None, done,
               remind: None, note: String::new(), updated_at: upd, deleted: false }
    }
    #[test] fn merge_newer_wins() {
        let a = TaskFile { version: 1, tasks: vec![t("1", "2026-12-30", false, 10)] };
        let b = TaskFile { version: 1, tasks: vec![t("1", "2026-12-30", true, 20), t("2", "2026-12-31", false, 5)] };
        let m = merge(&a, &b);
        assert_eq!(m.tasks.len(), 2);
        assert!(m.tasks.iter().find(|x| x.id == "1").unwrap().done);
    }
    #[test] fn rollover_moves_unfinished_past() {
        let mut f = TaskFile { version: 1, tasks: vec![
            t("1", "2026-12-28", false, 1), t("2", "2026-12-28", true, 1), t("3", "2027-01-02", false, 1)] };
        assert_eq!(rollover(&mut f, "2026-12-30", 99), 1);
        assert_eq!(f.tasks[0].date, "2026-12-30");
        assert_eq!(f.tasks[0].updated_at, 99);
    }
    #[test] fn calendar_known_dates() {
        assert_eq!(weekday(1970, 1, 1), 3); // Thursday
        assert_eq!(weekday(2026, 12, 30), 2); // Wednesday
        assert_eq!(days_in_month(2028, 2), 29);
        let g = month_grid(2026, 12);
        assert_eq!(g.len(), 42);
        assert!(g.iter().any(|(d, i)| d == "2026-12-30" && *i));
        assert_eq!(civil_from_days(days_from_civil(2026, 12, 30)), (2026, 12, 30));
        assert_eq!(shift_month(2026, 12, 1), (2027, 1));
    }
    #[test] fn reminders_fire() {
        let mut task = t("1", "2026-12-30", false, 1);
        task.time = Some("15:00".into()); task.remind = Some(10);
        let f = TaskFile { version: 1, tasks: vec![task] };
        assert_eq!(due_reminders(&f, "2026-12-30", 14 * 60 + 50).len(), 1);
        assert_eq!(due_reminders(&f, "2026-12-30", 15 * 60).len(), 0);
    }
    #[test] fn config_defaults() {
        let c = Config::default();
        assert_eq!(c.sync, "local"); assert_eq!(c.layer, "bottom"); assert_eq!(c.poll_secs, 60);
    }
}

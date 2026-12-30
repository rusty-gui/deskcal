//! DeskCal: transparent desktop calendar + todo (Windows), CLI on every platform.
//! CLI: deskcal add "title" [YYYY-MM-DD] [HH:MM] | list [date] | done <id> | sync | gui
mod sync;
use deskcal::*;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64 }
pub fn tasks_path() -> PathBuf { data_dir().join("tasks.json") }
pub fn config_path() -> PathBuf { data_dir().join("deskcal.json") }

fn cli(args: &[String]) -> i32 {
    let cfg = load_config(&config_path());
    let path = tasks_path();
    let mut file = load_tasks(&path);
    let (today, _) = today_from_unix(now(), cfg.tz_offset_min);
    match args.get(1).map(|s| s.as_str()) {
        Some("add") => {
            let title = match args.get(2) { Some(t) => t.clone(), None => { eprintln!("usage: deskcal add \"title\" [YYYY-MM-DD] [HH:MM]"); return 2; } };
            let date = args.get(3).cloned().unwrap_or_else(|| today.clone());
            let time = args.get(4).cloned();
            let task = Task { id: new_id(now(), title.len() as u64), title, date, time,
                done: false, remind: Some(10), note: String::new(), updated_at: now(), deleted: false };
            println!("added {}", task.id);
            file.upsert(task);
            save_tasks(&path, &file).unwrap();
            if let Err(e) = sync::push(&cfg, &file) { eprintln!("push: {e}"); }
            0
        }
        Some("list") => {
            let date = args.get(2).cloned().unwrap_or(today);
            for t in file.on_date(&date) {
                println!("[{}] {} {} {}", if t.done {"x"} else {" "}, t.time.as_deref().unwrap_or("--:--"), t.title, t.id);
            }
            0
        }
        Some("done") => {
            let id = match args.get(2) { Some(i) => i, None => return 2 };
            for t in file.tasks.iter_mut() { if &t.id == id { t.done = !t.done; t.updated_at = now(); } }
            save_tasks(&path, &file).unwrap();
            if let Err(e) = sync::push(&cfg, &file) { eprintln!("push: {e}"); }
            0
        }
        Some("sync") => match sync::sync_once(&cfg, &path) {
            Ok(m) => { println!("{m}"); 0 }
            Err(e) => { eprintln!("sync failed: {e}"); 1 }
        },
        _ => {
            #[cfg(windows)] { gui::run(); 0 }
            #[cfg(not(windows))] { println!("DeskCal CLI. Commands: add/list/done/sync. GUI is Windows-only."); 0 }
        }
    }
}

fn main() { std::process::exit(cli(&std::env::args().collect::<Vec<_>>())); }

#[cfg(windows)]
mod gui {
    use super::*;
    use std::sync::Mutex;
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    pub struct State {
        cfg: Config, file: TaskFile, year: i64, month: u32,
        selected: String, today: String, typing: Option<String>,
        reminded: Vec<String>, alpha: u8,
    }
    static STATE: Mutex<Option<State>> = Mutex::new(None);
    const W: i32 = 560; const H: i32 = 460; const HEAD: i32 = 44;
    const CW: i32 = W / 7; const CH: i32 = (H - HEAD - 28) / 6;

    fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
    fn rgb(r: u8, g: u8, b: u8) -> u32 { r as u32 | (g as u32) << 8 | (b as u32) << 16 }

    unsafe fn text(hdc: HDC, x: i32, y: i32, s: &str, color: u32, bold: bool, size: i32) {
        let font = CreateFontW(-size, 0, 0, 0, if bold {700} else {400}, 0, 0, 0, 1, 0, 0, 4, 0,
            wide("Microsoft YaHei UI").as_ptr());
        let old = SelectObject(hdc, font as _);
        SetTextColor(hdc, color); SetBkMode(hdc, 1);
        let w = wide(s);
        TextOutW(hdc, x, y, w.as_ptr(), (w.len() - 1) as i32);
        SelectObject(hdc, old); DeleteObject(font as _);
    }
    unsafe fn fill(hdc: HDC, x: i32, y: i32, w: i32, h: i32, color: u32) {
        let brush = CreateSolidBrush(color);
        let rect = RECT { left: x, top: y, right: x + w, bottom: y + h };
        FillRect(hdc, &rect, brush); DeleteObject(brush as _);
    }

    unsafe fn paint(hwnd: HWND) {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let hdc = BeginPaint(hwnd, &mut ps);
        let guard = STATE.lock().unwrap();
        let st = guard.as_ref().unwrap();
        let dark = st.cfg.dark;
        let (bg, fg, sub, accent) = if dark {
            (rgb(28,28,32), rgb(240,240,245), rgb(150,150,160), rgb(10,132,255))
        } else { (rgb(250,250,252), rgb(28,28,30), rgb(120,120,128), rgb(0,122,255)) };
        fill(hdc, 0, 0, W, H, bg);
        text(hdc, 16, 10, &format!("{}年{}月", st.year, st.month), fg, true, 20);
        text(hdc, W - 120, 14, "‹  今天  ›", sub, false, 14);
        for (i, d) in ["一","二","三","四","五","六","日"].iter().enumerate() {
            text(hdc, i as i32 * CW + CW/2 - 7, HEAD - 18, d, sub, false, 12);
        }
        for (i, (date, in_month)) in month_grid(st.year, st.month).iter().enumerate() {
            let (cx, cy) = ((i % 7) as i32 * CW, HEAD + (i / 7) as i32 * CH);
            if *date == st.selected { fill(hdc, cx + 3, cy + 3, CW - 6, CH - 6, if dark {rgb(44,44,52)} else {rgb(232,240,255)}); }
            let day: u32 = date[8..10].parse().unwrap_or(0);
            let is_today = *date == st.today;
            if is_today { // accent circle approximated by rounded rect fill
                let brush = CreateSolidBrush(accent);
                let old = SelectObject(hdc, brush as _);
                Ellipse(hdc, cx + CW/2 - 13, cy + 4, cx + CW/2 + 13, cy + 30);
                SelectObject(hdc, old); DeleteObject(brush as _);
            }
            let color = if is_today { rgb(255,255,255) } else if *in_month { fg } else { sub };
            text(hdc, cx + CW/2 - if day >= 10 {9} else {4}, cy + 7, &day.to_string(), color, is_today, 14);
            // up to 2 task lines + dot count
            let tasks = st.file.on_date(date);
            for (j, t) in tasks.iter().take(2).enumerate() {
                let label: String = format!("{}{}", if t.done {"✓"} else {"•"}, t.title).chars().take(7).collect();
                text(hdc, cx + 6, cy + 32 + j as i32 * 15, &label,
                     if t.done { sub } else { fg }, false, 11);
            }
            if tasks.len() > 2 { text(hdc, cx + 6, cy + 32 + 30, &format!("+{}", tasks.len() - 2), sub, false, 10); }
        }
        let hint = match &st.typing {
            Some(buf) => format!("新待办 {}：{}▌  Enter保存 Esc取消", st.selected, buf),
            None => format!("{} · 双击日期添加 · 点击待办勾选 · 滚轮换月 · 拖动移动", st.selected),
        };
        text(hdc, 16, H - 22, &hint, sub, false, 11);
        EndPaint(hwnd, &ps);
    }

    fn save_and_push(st: &State) {
        let _ = save_tasks(&tasks_path(), &st.file);
        let cfg = st.cfg.clone(); let file = st.file.clone();
        std::thread::spawn(move || { let _ = crate::sync::push(&cfg, &file); });
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            WM_PAINT => { paint(hwnd); 0 }
            WM_ERASEBKGND => 1,
            WM_LBUTTONDOWN => {
                let (x, y) = ((lp & 0xffff) as i16 as i32, ((lp >> 16) & 0xffff) as i16 as i32);
                let mut guard = STATE.lock().unwrap();
                let st = guard.as_mut().unwrap();
                if y < HEAD {
                    if x > W - 130 && x < W - 100 { let (y2, m2) = shift_month(st.year, st.month, -1); st.year = y2; st.month = m2; }
                    else if x >= W - 40 { let (y2, m2) = shift_month(st.year, st.month, 1); st.year = y2; st.month = m2; }
                    else if x >= W - 100 && x < W - 40 {
                        let (t, _) = today_from_unix(now(), st.cfg.tz_offset_min);
                        st.year = t[0..4].parse().unwrap(); st.month = t[5..7].parse().unwrap(); st.selected = t;
                    } else { drop(guard); SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as _, 0); return 0; }
                } else if y < H - 28 {
                    let idx = ((y - HEAD) / CH) * 7 + x / CW;
                    if (0..42).contains(&idx) {
                        let grid = month_grid(st.year, st.month);
                        let date = grid[idx as usize].0.clone();
                        // click on a task line toggles it
                        let line = ((y - HEAD) % CH - 32) / 15;
                        let tasks: Vec<String> = st.file.on_date(&date).iter().map(|t| t.id.clone()).collect();
                        if line >= 0 && (line as usize) < tasks.len().min(2) {
                            let id = tasks[line as usize].clone();
                            for t in st.file.tasks.iter_mut() { if t.id == id { t.done = !t.done; t.updated_at = now(); } }
                            save_and_push(st);
                        }
                        st.selected = date;
                    }
                }
                drop(guard); InvalidateRect(hwnd, std::ptr::null(), 0); 0
            }
            WM_LBUTTONDBLCLK => {
                let mut guard = STATE.lock().unwrap();
                guard.as_mut().unwrap().typing = Some(String::new());
                drop(guard); InvalidateRect(hwnd, std::ptr::null(), 0); 0
            }
            WM_CHAR => {
                let mut guard = STATE.lock().unwrap();
                let st = guard.as_mut().unwrap();
                if let Some(buf) = &mut st.typing {
                    match wp as u32 {
                        13 => { // Enter
                            let title = buf.trim().to_string();
                            if !title.is_empty() {
                                let task = Task { id: new_id(now(), title.len() as u64), title,
                                    date: st.selected.clone(), time: None, done: false,
                                    remind: None, note: String::new(), updated_at: now(), deleted: false };
                                st.file.upsert(task); save_and_push(st);
                            }
                            st.typing = None;
                        }
                        27 => st.typing = None,
                        8 => { buf.pop(); }
                        c if c >= 32 => if let Some(ch) = char::from_u32(c) { buf.push(ch); },
                        _ => {}
                    }
                }
                drop(guard); InvalidateRect(hwnd, std::ptr::null(), 0); 0
            }
            WM_MOUSEWHEEL => {
                let delta = ((wp >> 16) & 0xffff) as i16;
                let mut guard = STATE.lock().unwrap();
                let st = guard.as_mut().unwrap();
                let (y, m) = shift_month(st.year, st.month, if delta > 0 {-1} else {1});
                st.year = y; st.month = m;
                drop(guard); InvalidateRect(hwnd, std::ptr::null(), 0); 0
            }
            WM_TIMER => {
                // poll sync + rollover + reminders (timer = poll_secs, min 15s; reminder check each tick)
                let (cfg, path) = { let g = STATE.lock().unwrap(); let st = g.as_ref().unwrap(); (st.cfg.clone(), tasks_path()) };
                std::thread::spawn(move || { let _ = crate::sync::sync_once(&cfg, &path); });
                let mut guard = STATE.lock().unwrap();
                let st = guard.as_mut().unwrap();
                st.file = load_tasks(&tasks_path());
                let (today, now_min) = today_from_unix(now(), st.cfg.tz_offset_min);
                st.today = today.clone();
                if rollover(&mut st.file, &today, now()) > 0 { save_and_push(st); }
                let due: Vec<(String, String)> = due_reminders(&st.file, &today, now_min)
                    .iter().map(|t| (t.id.clone(), t.title.clone())).collect();
                for (id, title) in due {
                    if !st.reminded.contains(&id) {
                        st.reminded.push(id);
                        let msg = wide(&format!("待办提醒：{title}"));
                        drop(guard);
                        MessageBoxW(hwnd, msg.as_ptr(), wide("DeskCal").as_ptr(), MB_OK | MB_ICONINFORMATION);
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                        return 0;
                    }
                }
                drop(guard); InvalidateRect(hwnd, std::ptr::null(), 0); 0
            }
            WM_ACTIVATE => {
                let layer = { STATE.lock().unwrap().as_ref().map(|s| s.cfg.layer.clone()).unwrap_or_default() };
                if layer == "bottom" { SetWindowPos(hwnd, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
                0
            }
            WM_RBUTTONDOWN => { // right-click: toggle dark skin
                let mut guard = STATE.lock().unwrap();
                let st = guard.as_mut().unwrap();
                st.cfg.dark = !st.cfg.dark;
                let _ = std::fs::write(config_path(), serde_json::to_string_pretty(&st.cfg).unwrap());
                drop(guard); InvalidateRect(hwnd, std::ptr::null(), 0); 0
            }
            WM_DESTROY => { PostQuitMessage(0); 0 }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }

    pub fn run() {
        unsafe {
            let cfg = load_config(&config_path());
            if !config_path().exists() {
                let _ = std::fs::write(config_path(), serde_json::to_string_pretty(&cfg).unwrap());
            }
            if cfg.autostart { set_autostart(); }
            let mut file = load_tasks(&tasks_path());
            let (today, _) = today_from_unix(now(), cfg.tz_offset_min);
            if rollover(&mut file, &today, now()) > 0 { let _ = save_tasks(&tasks_path(), &file); }
            let (year, month) = (today[0..4].parse().unwrap(), today[5..7].parse().unwrap());
            let alpha = if cfg.motion == "off" { 242 } else { 0 }; // fade-in start
            *STATE.lock().unwrap() = Some(State { cfg: cfg.clone(), file, year, month,
                selected: today.clone(), today, typing: None, reminded: vec![], alpha });
            // initial sync in background
            { let c = cfg.clone(); std::thread::spawn(move || { let _ = crate::sync::sync_once(&c, &tasks_path()); }); }

            let hinst = GetModuleHandleW(std::ptr::null());
            let class = wide("DeskCalWindow");
            let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(wndproc), cbClsExtra: 0, cbWndExtra: 0,
                hInstance: hinst, hIcon: LoadIconW(std::ptr::null_mut(), IDI_APPLICATION),
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW), hbrBackground: std::ptr::null_mut(),
                lpszMenuName: std::ptr::null(), lpszClassName: class.as_ptr() };
            RegisterClassW(&wc);
            let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | if cfg.layer == "top" { WS_EX_TOPMOST } else { 0 };
            let hwnd = CreateWindowExW(ex, class.as_ptr(), wide("DeskCal").as_ptr(), WS_POPUP | WS_VISIBLE,
                80, 80, W, H, std::ptr::null_mut(), std::ptr::null_mut(), hinst, std::ptr::null());
            SetLayeredWindowAttributes(hwnd, 0, alpha, LWA_ALPHA);
            if cfg.layer == "bottom" { SetWindowPos(hwnd, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
            // tray icon
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = hwnd; nid.uID = 1; nid.uFlags = NIF_ICON | NIF_TIP;
            nid.hIcon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
            for (i, c) in "DeskCal 桌面日历待办".encode_utf16().take(63).enumerate() { nid.szTip[i] = c; }
            Shell_NotifyIconW(NIM_ADD, &nid);
            // fade-in (spring-ish ease-out steps) unless motion off
            if cfg.motion != "off" {
                for step in 1..=12u8 {
                    let a = (242.0 * (1.0 - (1.0 - step as f32 / 12.0).powi(3))) as u8;
                    SetLayeredWindowAttributes(hwnd, 0, a, LWA_ALPHA);
                    std::thread::sleep(std::time::Duration::from_millis(16));
                }
            }
            SetTimer(hwnd, 1, (cfg.poll_secs.max(15) * 1000) as u32, None);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg); DispatchMessageW(&msg);
            }
            Shell_NotifyIconW(NIM_DELETE, &nid);
        }
    }

    unsafe fn set_autostart() {
        use windows_sys::Win32::System::Registry::*;
        let exe = std::env::current_exe().unwrap_or_default();
        let mut key: HKEY = std::ptr::null_mut();
        let path = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        if RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_SET_VALUE, &mut key) == 0 {
            let val = wide(&exe.to_string_lossy());
            RegSetValueExW(key, wide("DeskCal").as_ptr(), 0, REG_SZ,
                val.as_ptr() as *const u8, (val.len() * 2) as u32);
            RegCloseKey(key);
        }
    }
}

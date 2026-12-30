//! Sync transports. Uses the system `curl` (built into Windows 10+/macOS/Linux)
//! so the exe stays dependency-light. Tokens come from local config/env only.
use deskcal::{Config, TaskFile};
use std::process::{Command, Stdio};
use std::io::Write;

fn curl(args: &[&str], stdin_data: Option<&str>) -> Result<String, String> {
    let mut cmd = Command::new("curl");
    cmd.args(["-sS", "--max-time", "20"]).args(args)
        .stdout(Stdio::piped()).stderr(Stdio::piped());
    if stdin_data.is_some() { cmd.stdin(Stdio::piped()); }
    let mut child = cmd.spawn().map_err(|e| format!("curl spawn: {e}"))?;
    if let Some(data) = stdin_data {
        child.stdin.take().unwrap().write_all(data.as_bytes()).map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() { Ok(String::from_utf8_lossy(&out.stdout).into_owned()) }
    else { Err(format!("curl: {}", String::from_utf8_lossy(&out.stderr).trim())) }
}

fn gist_token(cfg: &Config) -> String {
    std::env::var("DESKCAL_GIST_TOKEN").unwrap_or_else(|_| cfg.gist_token.clone())
}

/// Pull remote tasks; Ok(None) = local-only mode.
pub fn pull(cfg: &Config) -> Result<Option<TaskFile>, String> {
    match cfg.sync.as_str() {
        "gist" => {
            if cfg.gist_id.is_empty() { return Err("gist_id not configured".into()); }
            let auth = format!("Authorization: Bearer {}", gist_token(cfg));
            let url = format!("https://api.github.com/gists/{}", cfg.gist_id);
            let body = curl(&["-H", &auth, "-H", "Accept: application/vnd.github+json", &url], None)?;
            let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
            let content = v["files"]["tasks.json"]["content"].as_str()
                .ok_or("gist has no tasks.json file")?;
            Ok(Some(serde_json::from_str(content).map_err(|e| e.to_string())?))
        }
        "webdav" => {
            if cfg.webdav_url.is_empty() { return Err("webdav_url not configured".into()); }
            let cred = format!("{}:{}", cfg.webdav_user, cfg.webdav_pass);
            let body = curl(&["-u", &cred, &cfg.webdav_url], None)?;
            Ok(Some(serde_json::from_str(&body).map_err(|e| e.to_string())?))
        }
        _ => Ok(None),
    }
}

pub fn push(cfg: &Config, file: &TaskFile) -> Result<(), String> {
    let json = serde_json::to_string_pretty(file).unwrap();
    match cfg.sync.as_str() {
        "gist" => {
            if cfg.gist_id.is_empty() { return Err("gist_id not configured".into()); }
            let auth = format!("Authorization: Bearer {}", gist_token(cfg));
            let url = format!("https://api.github.com/gists/{}", cfg.gist_id);
            let payload = serde_json::json!({"files": {"tasks.json": {"content": json}}}).to_string();
            curl(&["-X", "PATCH", "-H", &auth, "-H", "Accept: application/vnd.github+json",
                   "-d", "@-", &url], Some(&payload))?;
            Ok(())
        }
        "webdav" => {
            if cfg.webdav_url.is_empty() { return Err("webdav_url not configured".into()); }
            let cred = format!("{}:{}", cfg.webdav_user, cfg.webdav_pass);
            curl(&["-u", &cred, "-X", "PUT", "--data-binary", "@-", &cfg.webdav_url], Some(&json))?;
            Ok(())
        }
        _ => Ok(()),
    }
}

/// One sync round: pull -> merge -> save locally -> push merged back.
pub fn sync_once(cfg: &Config, local_path: &std::path::Path) -> Result<String, String> {
    let local = deskcal::load_tasks(local_path);
    match pull(cfg)? {
        None => Ok("local only".into()),
        Some(remote) => {
            let merged = deskcal::merge(&local, &remote);
            deskcal::save_tasks(local_path, &merged).map_err(|e| e.to_string())?;
            push(cfg, &merged)?;
            Ok(format!("synced {} tasks", merged.visible().len()))
        }
    }
}

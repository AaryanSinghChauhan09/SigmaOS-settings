//! SigmaOS-settings — system settings CLI.
//!
//! State: $XDG_DATA_HOME/sigmaos/settings.json (or --file PATH)
//!
//!   list [--category NAME] | get <key> | set <key> <value>
//!   search <query> | reset <key> | reset-category <name>
//!   stats | categories

use sigmaos_settings::settings_manager::{SettingCategory, SettingValue, SettingsManager};
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

macro_rules! p {
    ($($a:tt)*) => {{ let _ = writeln!(std::io::stdout().lock(), $($a)*); }};
}
macro_rules! ep {
    ($($a:tt)*) => {{ let _ = writeln!(std::io::stderr().lock(), $($a)*); }};
}

fn state_path() -> PathBuf {
    std::env::var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".local/share")
        })
        .join("sigmaos/settings.json")
}

fn value_str(v: &SettingValue) -> String {
    match v {
        SettingValue::String(s) => s.clone(),
        SettingValue::Integer(i) => i.to_string(),
        SettingValue::Boolean(b) => b.to_string(),
        SettingValue::Float(f) => f.to_string(),
        SettingValue::StringList(l) => l.join(","),
    }
}

fn parse_value(s: &str) -> SettingValue {
    if s == "true" || s == "false" {
        return SettingValue::Boolean(s == "true");
    }
    if let Ok(i) = s.parse::<i64>() {
        return SettingValue::Integer(i);
    }
    if let Ok(f) = s.parse::<f64>() {
        if s.contains('.') {
            return SettingValue::Float(f);
        }
    }
    SettingValue::String(s.to_string())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut path = state_path();
    let mut rest = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--file" && i + 1 < args.len() {
            path = PathBuf::from(&args[i + 1]);
            i += 2;
        } else {
            rest.push(args[i].clone());
            i += 1;
        }
    }
    if rest.is_empty() {
        ep!("usage: settings list|get|set|search|reset|reset-category|stats|categories ...");
        return ExitCode::from(2);
    }
    let fail = |e: String| {
        ep!("error: {e}");
        ExitCode::FAILURE
    };
    let mut mgr = match std::fs::read_to_string(&path)
        .ok()
        .and_then(|_| SettingsManager::load_from(&path).ok())
    {
        Some(m) => m,
        None => SettingsManager::new(),
    };
    let persist = |m: &SettingsManager| -> Result<(), String> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
        }
        m.save_to(&path)
    };
    let code = match rest[0].as_str() {
        "list" => {
            let cat = rest
                .iter()
                .position(|a| a == "--category")
                .and_then(|p| rest.get(p + 1))
                .and_then(|s| SettingCategory::from_name(s));
            let entries: Vec<_> = match cat {
                Some(c) => mgr.list_by_category(c),
                None => mgr.list_all(),
            };
            for e in entries {
                let ro = if e.is_readonly { " [ro]" } else { "" };
                p!(
                    "{:<10} {:<28} = {:<20} {}{}",
                    e.category.as_str(),
                    e.key,
                    value_str(&e.value),
                    e.description,
                    ro
                );
            }
            p!("-- {} setting(s)", mgr.get_statistics().total_settings);
            ExitCode::SUCCESS
        }
        "categories" => {
            for c in [
                SettingCategory::Appearance,
                SettingCategory::Display,
                SettingCategory::Sound,
                SettingCategory::Network,
                SettingCategory::Power,
                SettingCategory::Privacy,
                SettingCategory::Accessibility,
                SettingCategory::Input,
                SettingCategory::System,
            ] {
                p!("{}", c.as_str());
            }
            ExitCode::SUCCESS
        }
        "get" => {
            let Some(k) = rest.get(1) else {
                return ExitCode::from(2);
            };
            match mgr.get_value(k) {
                Some(v) => {
                    p!("{}", value_str(v));
                    ExitCode::SUCCESS
                }
                None => fail(format!("unknown setting '{k}'")),
            }
        }
        "set" => {
            let (Some(k), Some(v)) = (rest.get(1), rest.get(2)) else {
                return ExitCode::from(2);
            };
            match mgr.set(k, parse_value(v)) {
                Ok(()) => match persist(&mgr) {
                    Ok(()) => {
                        p!("set {k} = {v}");
                        ExitCode::SUCCESS
                    }
                    Err(e) => fail(e),
                },
                Err(e) => fail(e),
            }
        }
        "search" => {
            let Some(q) = rest.get(1) else {
                return ExitCode::from(2);
            };
            for e in mgr.search(q) {
                p!(
                    "{:<10} {:<28} = {} — {}",
                    e.category.as_str(),
                    e.key,
                    value_str(&e.value),
                    e.description
                );
            }
            ExitCode::SUCCESS
        }
        "reset" => {
            let Some(k) = rest.get(1) else {
                return ExitCode::from(2);
            };
            match mgr.reset(k) {
                Ok(()) => match persist(&mgr) {
                    Ok(()) => {
                        p!("reset {k}");
                        ExitCode::SUCCESS
                    }
                    Err(e) => fail(e),
                },
                Err(e) => fail(e),
            }
        }
        "reset-category" => {
            let Some(name) = rest.get(1) else {
                return ExitCode::from(2);
            };
            let Some(c) = SettingCategory::from_name(name) else {
                return fail(format!("unknown category '{name}'"));
            };
            let n = mgr.reset_category(c);
            match persist(&mgr) {
                Ok(()) => {
                    p!("reset {n} setting(s) in {name}");
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        "stats" => {
            let st = mgr.get_statistics();
            p!("total={} readonly={}", st.total_settings, st.readonly_count);
            let mut cats: Vec<_> = st.by_category.iter().collect();
            cats.sort_by_key(|(c, _)| c.as_str());
            for (c, n) in cats {
                p!("  {}: {}", c.as_str(), n);
            }
            ExitCode::SUCCESS
        }
        _ => {
            ep!("unknown command: {}", rest[0]);
            ExitCode::from(2)
        }
    };
    code
}

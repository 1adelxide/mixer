use crate::language::tr;
use gtk::{gdk, prelude::*};
use std::{collections::BTreeMap, fs, path::PathBuf, process::Command};

pub type Bindings = BTreeMap<String, String>;
fn actions() -> [(&'static str, &'static str); 6] {
    [
        ("show", tr("Открыть микшер", "Open mixer")),
        ("toggle", tr("Показать / скрыть", "Show / hide")),
        ("up", tr("Громче", "Volume up")),
        ("down", tr("Тише", "Volume down")),
        ("mute", tr("Звук вкл / выкл", "Toggle mute")),
        ("mic_mute", tr("Микрофон вкл / выкл", "Toggle microphone")),
    ]
}
const MODS: [(&str, u32); 4] = [("CTRL", 4), ("ALT", 8), ("SHIFT", 1), ("SUPER", 64)];
fn path() -> PathBuf {
    gtk::glib::user_config_dir().join("graphite-mixer/shortcuts.toml")
}
fn load() -> Result<Bindings, String> {
    match fs::read_to_string(path()) {
        Ok(text) => toml::from_str(&text).map_err(|e| e.to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Bindings::new()),
        Err(e) => Err(e.to_string()),
    }
}
fn normalize(raw: &str) -> Result<(String, u32, String), String> {
    let mut parts = raw
        .split('+')
        .map(|s| s.trim().to_ascii_uppercase())
        .collect::<Vec<_>>();
    let k = parts.pop().unwrap_or_default();
    let key = match k.as_str() {
        "SPACE" => "space".into(),
        "ENTER" | "RETURN" => "Return".into(),
        "UP" => "Up".into(),
        "DOWN" => "Down".into(),
        "LEFT" => "Left".into(),
        "RIGHT" => "Right".into(),
        "MINUS" | "-" => "minus".into(),
        "EQUAL" | "=" => "equal".into(),
        "COMMA" => "comma".into(),
        "PERIOD" => "period".into(),
        "SLASH" => "slash".into(),
        _ if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() => k,
        _ if k
            .strip_prefix('F')
            .and_then(|v| v.parse::<u8>().ok())
            .is_some_and(|v| (1..=24).contains(&v)) =>
        {
            k
        }
        _ => {
            return Err(tr(
                "Нужна буква A–Z, цифра, F1–F24 или стрелка",
                "Use A–Z, a digit, F1–F24 or an arrow key",
            )
            .into())
        }
    };
    let mut mask = 0;
    for part in parts {
        let bit = MODS
            .iter()
            .find(|(name, _)| *name == part)
            .ok_or(tr(
                "Модификаторы: Ctrl, Alt, Shift, Super",
                "Modifiers: Ctrl, Alt, Shift, Super",
            ))?
            .1;
        if mask & bit != 0 {
            return Err(tr("Модификатор указан дважды", "Duplicate modifier").into());
        }
        mask |= bit;
    }
    if mask & !1 == 0 {
        return Err(tr("Добавь Ctrl, Alt или Super", "Add Ctrl, Alt or Super").into());
    }
    let mut names = MODS
        .iter()
        .filter_map(|(name, b)| (mask & b != 0).then_some(*name))
        .collect::<Vec<_>>();
    names.push(&key);
    Ok((names.join("+"), mask, key))
}
pub struct Editor {
    pub page: gtk::Box,
    fields: Vec<(&'static str, gtk::Entry)>,
    original: Bindings,
}
impl Editor {
    pub fn new() -> Self {
        let page = gtk::Box::new(gtk::Orientation::Vertical, 7);
        page.set_margin_start(16);
        page.set_margin_end(16);
        let original = load().unwrap_or_default();
        let mut fields = Vec::new();
        for (action, title) in actions() {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 5);
            row.add_css_class("option");
            row.append(
                &gtk::Label::builder()
                    .label(title)
                    .xalign(0.)
                    .hexpand(true)
                    .build(),
            );
            let entry = gtk::Entry::builder()
                .width_chars(17)
                .max_width_chars(19)
                .placeholder_text(tr("не задано", "Not set"))
                .build();
            if let Some(v) = original.get(action) {
                entry.set_text(v)
            }
            let keys = gtk::EventControllerKey::new();
            keys.set_propagation_phase(gtk::PropagationPhase::Capture);
            keys.connect_key_pressed(|controller, key, code, state| {
                use gdk::ModifierType as M;
                if !state.intersects(M::CONTROL_MASK | M::ALT_MASK | M::SUPER_MASK) {
                    return gtk::glib::Propagation::Proceed;
                }
                let Some(entry) = controller.widget().and_downcast::<gtk::Entry>() else {
                    return gtk::glib::Propagation::Proceed;
                };
                let base = entry
                    .display()
                    .translate_key(code, M::empty(), 0)
                    .map(|k| k.0)
                    .unwrap_or(key);
                let mut combo = String::new();
                for (flag, name) in [
                    (M::CONTROL_MASK, "Ctrl+"),
                    (M::ALT_MASK, "Alt+"),
                    (M::SHIFT_MASK, "Shift+"),
                    (M::SUPER_MASK, "Super+"),
                ] {
                    if state.contains(flag) {
                        combo.push_str(name)
                    }
                }
                if let Some(k) = base.name() {
                    combo.push_str(&k)
                }
                if let Ok((name, _, _)) = normalize(&combo) {
                    entry.set_text(&name);
                    return gtk::glib::Propagation::Stop;
                }
                gtk::glib::Propagation::Proceed
            });
            entry.add_controller(keys);
            let clear = gtk::Button::with_label("×");
            clear.set_tooltip_text(Some(tr("Убрать сочетание", "Clear shortcut")));
            let weak = entry.downgrade();
            clear.connect_clicked(move |_| {
                if let Some(e) = weak.upgrade() {
                    e.set_text("")
                }
            });
            row.append(&entry);
            row.append(&clear);
            page.append(&row);
            fields.push((action, entry));
        }
        let note=gtk::Label::builder().label(tr("Hyprland · нажми сочетание в поле или введи его текстом, например Ctrl+Alt+M. Кнопка × снимает привязку.", "Hyprland · Press a shortcut in the field or type it, e.g. Ctrl+Alt+M. Click × to clear it.")).wrap(true).max_width_chars(40).xalign(0.).build();
        note.add_css_class("dim-label");
        page.append(&note);
        Self {
            page,
            fields,
            original,
        }
    }
    pub fn changes(&self) -> Result<Option<(Bindings, Bindings)>, String> {
        let mut values = Bindings::new();
        for (action, e) in &self.fields {
            let v = e.text();
            if v.trim().is_empty() {
                continue;
            }
            let (v, _, _) = normalize(&v)?;
            if values.values().any(|s| s == &v) {
                return Err(format!(
                    "{v} {}",
                    tr("назначено дважды", "is assigned twice")
                ));
            }
            values.insert(action.to_string(), v);
        }
        Ok((values != self.original).then(|| (self.original.clone(), values)))
    }
}

fn hypr(args: &[&str]) -> Result<String, String> {
    let result = Command::new("hyprctl")
        .args(args)
        .output()
        .map_err(|_| tr("Недоступен hyprctl", "hyprctl is unavailable"))?;
    if !result.status.success() {
        return Err(tr("Нет подключения к Hyprland", "Cannot connect to Hyprland").into());
    }
    String::from_utf8(result.stdout).map_err(|e| e.to_string())
}
#[derive(serde::Deserialize)]
struct Binding {
    modmask: u32,
    key: String,
    description: String,
}
fn current() -> Result<Vec<Binding>, String> {
    serde_json::from_str(&hypr(&["binds", "-j"])?).map_err(|e| e.to_string())
}
fn check(next: &Bindings, active: &[Binding]) -> Result<(), String> {
    for combo in next.values() {
        let (_, mask, key) = normalize(combo)?;
        if active.iter().any(|b| {
            !b.description.starts_with("graphite-mixer:")
                && b.modmask == mask
                && b.key.eq_ignore_ascii_case(&key)
        }) {
            return Err(format!(
                "{combo} {}",
                tr("уже занято в Hyprland", "is already taken in Hyprland")
            ));
        }
    }
    Ok(())
}
fn write(text: &str) -> Result<(), String> {
    let p = path();
    fs::create_dir_all(p.parent().unwrap()).map_err(|e| e.to_string())?;
    gtk::glib::file_set_contents(&p, text.as_bytes()).map_err(|e| e.to_string())
}
// Runs on the GLib worker pool, never on a GTK callback thread.
pub fn install(old: Bindings, next: Bindings) -> Result<(), String> {
    if load()? != old {
        return Err(tr(
            "Сочетания изменены извне. Открой настройки заново",
            "Shortcuts changed outside the app. Reopen settings.",
        )
        .into());
    }
    check(&next, &current()?)?;
    let before = fs::read_to_string(path()).ok();
    write(&toml::to_string(&next).map_err(|e| e.to_string())?)?;
    let result = (|| {
        hypr(&["reload"])?;
        for _ in 0..15 {
            std::thread::sleep(std::time::Duration::from_millis(80));
            let active = current()?;
            let ours: Vec<_> = active
                .iter()
                .filter(|b| b.description.starts_with("graphite-mixer:"))
                .collect();
            if ours.len() == next.len()
                && next.iter().all(|(action, combo)| {
                    let Ok((_, mask, key)) = normalize(combo) else {
                        return false;
                    };
                    ours.iter().any(|b| {
                        b.description == format!("graphite-mixer:{action}")
                            && b.modmask == mask
                            && b.key.eq_ignore_ascii_case(&key)
                    })
                })
            {
                return Ok(());
            }
        }
        Err(tr(
            "Hyprland не применил сочетания. Проверь mixer-keys.lua",
            "Hyprland did not apply the shortcuts. Check mixer-keys.lua",
        )
        .into())
    })();
    if result.is_err() {
        if let Some(t) = before {
            write(&t)?
        } else {
            fs::remove_file(path()).map_err(|e| e.to_string())?
        }
        hypr(&["reload"])?;
    }
    result
}
#[test]
fn shortcuts() {
    assert_eq!(normalize("Alt + Ctrl + m").unwrap().0, "CTRL+ALT+M");
    assert!(normalize("Shift+A").is_err());
    assert!(normalize("Ctrl+Ctrl+M").is_err());
    assert!(normalize("Alt+M;exec").is_err());
    let existing = Binding {
        modmask: 8,
        key: "0".into(),
        description: String::new(),
    };
    assert!(check(
        &Bindings::from([("show".into(), "ALT+0".into())]),
        &[existing]
    )
    .is_err());
}

#[test]
#[ignore = "Requires installed Hyprland integration and an unused shortcut file"]
fn live_shortcut_roundtrip() {
    assert!(!path().exists());
    let empty = Bindings::new();
    let test = Bindings::from([("show".into(), "CTRL+SUPER+F24".into())]);
    let conflict = Bindings::from([("show".into(), "ALT+0".into())]);
    assert!(install(empty.clone(), conflict)
        .unwrap_err()
        .contains("занято"));
    install(empty.clone(), test.clone()).unwrap();
    install(test, empty).unwrap();
    fs::remove_file(path()).unwrap();
}

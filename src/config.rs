use crate::language::tr;
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub language: crate::language::Language,
    pub accent: String,
    pub background: String,
    pub opacity: f64,
    pub size: i32,
    pub radius: i32,
    pub icons: bool,
    pub percentages: bool,
    pub horizontal: bool,
    pub autostart: bool,
    pub custom_css: String,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            language: Default::default(),
            accent: "#a6a6a6".into(),
            background: "#0d0d0e".into(),
            opacity: 1.0,
            size: 370,
            radius: 1,
            icons: true,
            percentages: true,
            horizontal: false,
            autostart: false,
            custom_css: String::new(),
        }
    }
}
fn path() -> PathBuf {
    gtk::glib::user_config_dir().join("graphite-mixer/config.toml")
}
impl Config {
    pub fn load() -> Result<Self, String> {
        let c: Self = match fs::read_to_string(path()) {
            Ok(t) => toml::from_str(&t).map_err(|e| e.to_string())?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(e) => return Err(e.to_string()),
        };
        c.validate()?;
        Ok(c)
    }
    pub fn validate(&self) -> Result<(), String> {
        for s in [&self.accent, &self.background] {
            if s.len() != 7 || !s.starts_with('#') || !s[1..].bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err(tr(
                    "Укажи цвет в формате #RRGGBB",
                    "Enter a color in #RRGGBB format",
                )
                .into());
            }
        }
        if !(260..=640).contains(&self.size)
            || !(0..=40).contains(&self.radius)
            || !(0.2..=1.).contains(&self.opacity)
        {
            return Err(tr(
                "Проверь размер, радиус и прозрачность",
                "Check size, corner radius and opacity",
            )
            .into());
        }
        Ok(())
    }
    pub fn save(&self) -> std::io::Result<()> {
        let p = path();
        fs::create_dir_all(p.parent().unwrap())?;
        let auto = gtk::glib::user_config_dir().join("autostart/graphite-mixer.desktop");
        if self.autostart {
            fs::create_dir_all(auto.parent().unwrap())?;
            let exe = std::env::current_exe()?;
            let cmd = exe
                .to_string_lossy()
                .replace('%', "%%")
                .replace('"', "\\\"");
            fs::write(
                auto,
                format!("[Desktop Entry]\nType=Application\nName=mixer\nExec=\"{cmd}\" --hidden\n"),
            )?;
        } else if auto.exists() {
            fs::remove_file(auto)?
        }
        let tmp = p.with_extension("tmp");
        fs::write(&tmp, toml::to_string_pretty(self).unwrap())?;
        fs::rename(tmp, p)
    }
}

#[test]
fn config_round_trip() {
    let c = Config {
        horizontal: true,
        custom_css: ".percent { font-weight: bold; }".into(),
        ..Config::default()
    };
    let encoded = toml::to_string(&c).unwrap();
    let parsed: Config = toml::from_str(&encoded).unwrap();
    assert!(parsed.horizontal);
    assert_eq!(parsed.custom_css, c.custom_css);
    assert!(parsed.validate().is_ok());
}
#[test]
fn invalid_settings() {
    for t in ["opacity=nan", "size=0", "radius=-1", "accent='invalid'"] {
        assert!(toml::from_str::<Config>(t).unwrap().validate().is_err());
    }
}

#[test]
fn language_compatibility() {
    use crate::language::Language;
    let mut c: Config = toml::from_str("size = 400").unwrap();
    assert_eq!(c.language, Language::Ru);
    c.language = Language::En;
    let saved = toml::to_string(&c).unwrap();
    assert_eq!(
        toml::from_str::<Config>(&saved).unwrap().language,
        Language::En
    );
}

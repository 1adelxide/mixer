use crate::language::tr;
mod audio;
mod config;
mod fonts;
mod language;
mod shortcuts;
mod textbar;
mod ui;
use adw::prelude::*;
use gtk::{gio, glib};
use ksni::blocking::TrayMethods;
struct Tray;
fn send(cmd: &'static str) {
    glib::idle_add_once(move || ui::action(cmd));
}
impl ksni::Tray for Tray {
    fn id(&self) -> String {
        "graphite-mixer".into()
    }
    fn title(&self) -> String {
        "mixer".into()
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        [16, 24, 32, 48]
            .into_iter()
            .map(|size| {
                let mut data = Vec::new();
                for y in 0..size {
                    for x in 0..size {
                        let col = x * 16 / size;
                        let row = y * 16 / size;
                        let on = match col {
                            2..=4 => row >= 6,
                            7..=9 => row >= 2,
                            12..=14 => row >= 9,
                            _ => false,
                        };
                        let alpha = if on && row < 15 && row % 3 != 0 {
                            255
                        } else {
                            0
                        };
                        data.extend_from_slice(&[alpha, alpha, alpha, alpha]);
                    }
                }
                ksni::Icon {
                    width: size,
                    height: size,
                    data,
                }
            })
            .collect()
    }
    fn activate(&mut self, _: i32, _: i32) {
        send("toggle")
    }
    fn secondary_activate(&mut self, _: i32, _: i32) {
        send("mute")
    }
    fn scroll(&mut self, d: i32, _: ksni::Orientation) {
        send(if d > 0 { "up" } else { "down" })
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        [
            (tr("Микшер", "Mixer"), "toggle"),
            (tr("Вкл / выкл звук", "Toggle mute"), "mute"),
            (tr("Выход", "Quit"), "quit"),
        ]
        .into_iter()
        .map(|(label, cmd)| {
            ksni::menu::StandardItem {
                label: label.into(),
                activate: Box::new(move |_| send(cmd)),
                ..Default::default()
            }
            .into()
        })
        .collect()
    }
}
fn main() -> glib::ExitCode {
    let _fonts = fonts::load();
    let app = adw::Application::builder()
        .application_id("io.github.graphite.Mixer")
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();
    app.connect_startup(|app| {
        adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
        config::Config::load()
            .unwrap_or_default()
            .language
            .activate();
        let tray = Tray.spawn().map_err(|e| eprintln!("Tray: {e}")).ok();
        ui::init(app, tray);
        audio::start();
    });
    app.connect_command_line(|_, cli| {
        let args = cli.arguments();
        let arg = args.get(1).and_then(|s| s.to_str()).unwrap_or("show");
        ui::action(arg.trim_start_matches('-'));
        glib::ExitCode::SUCCESS
    });
    app.run()
}

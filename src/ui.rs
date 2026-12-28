use crate::language::tr;
use crate::textbar::TextBar;
use crate::{
    audio::{self, Key, Meter, Node, Snapshot},
    config::Config,
};
use adw::prelude::*;
use gtk::{
    gdk, gio, glib,
    Orientation::{Horizontal as H, Vertical as V},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
type TrayHandle = ksni::blocking::Handle<crate::Tray>;
struct Ui {
    win: adw::ApplicationWindow,
    toast: adw::ToastOverlay,
    list: gtk::Box,
    top: gtk::Box,
    bottom: gtk::Box,
    scroll: gtk::ScrolledWindow,
    css: gtk::CssProvider,
    cfg: Config,
    data: Snapshot,
    rows: Vec<Row>,
    header_buttons: [gtk::Button; 3],
    heading: gtk::Label,
    tray: Option<TrayHandle>,
    queued: Vec<String>,
}
thread_local! {static UI:RefCell<Option<Ui>>=const{RefCell::new(None)};}
fn with(f: impl FnOnce(&mut Ui)) {
    UI.with_borrow_mut(|u| {
        if let Some(u) = u {
            f(u)
        }
    })
}
pub fn error(msg: &str) {
    with(|u| u.toast.add_toast(adw::Toast::new(msg)))
}
pub fn peak(key: Key, v: f32) {
    with(|u| {
        if let Some(r) = u.rows.iter().find(|r| r.key == key) {
            let level = (v as f64).sqrt().min(1.);
            r.level.set(level);
            let steps = if r.muted.get() {
                0
            } else {
                (level * 4.).round() as usize
            };
            let text = ["", "·", "··", "···", "····"][steps.min(4)];
            if r.activity.text() != text {
                r.activity.set_text(text)
            }
        }
    })
}
pub fn update(data: Snapshot) {
    with(|u| {
        u.data = data;
        u.sync();
        if !u.data.nodes.is_empty() {
            for a in std::mem::take(&mut u.queued) {
                u.adjust(&a)
            }
        }
    })
}
pub fn action(a: &str) {
    with(|u| match a {
        "quit" => u.win.application().unwrap().quit(),
        "hidden" if u.tray.is_some() => (),
        "toggle" if u.win.is_visible() => u.win.set_visible(false),
        "up" | "down" | "mute" | "mic-mute" => {
            if u.data.nodes.is_empty() {
                u.queued.push(a.into())
            } else {
                u.adjust(a)
            }
        }
        _ => u.win.present(),
    })
}
fn button(icon: &str, tip: &str) -> gtk::Button {
    gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tip)
        .css_classes(["flat", "circular"])
        .build()
}
pub fn init(app: &adw::Application, tray: Option<TrayHandle>) {
    let win = adw::ApplicationWindow::builder()
        .application(app)
        .title("mixer")
        .resizable(false)
        .hide_on_close(tray.is_some())
        .css_classes(["graphite"])
        .build();
    let root = gtk::Box::new(V, 0);
    let header = adw::HeaderBar::new();
    header.add_css_class("flat");
    header.set_title_widget(Some(
        &gtk::Label::builder()
            .label("音量ミキサー")
            .css_classes(["jp"])
            .build(),
    ));
    header.set_show_start_title_buttons(false);
    header.set_show_end_title_buttons(false);
    let close = button("window-close-symbolic", tr("Закрыть", "Close"));
    // Center both strokes geometrically, independent of the font baseline.
    let cross = gtk::DrawingArea::builder()
        .content_width(12)
        .content_height(12)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .can_target(false)
        .build();
    cross.set_draw_func(|area, cr, width, height| {
        let c = area.color();
        cr.set_source_rgba(
            c.red().into(),
            c.green().into(),
            c.blue().into(),
            c.alpha().into(),
        );
        cr.translate(width as f64 / 2., height as f64 / 2.);
        cr.set_line_width(1.35);
        for sign in [-1., 1.] {
            cr.move_to(-4., -4. * sign);
            cr.line_to(4., 4. * sign);
        }
        let _ = cr.stroke();
    });
    close.set_child(Some(&cross));
    close.update_property(&[gtk::accessible::Property::Label(tr("Закрыть", "Close"))]);
    let weak = win.downgrade();
    close.connect_clicked(move |_| {
        if let Some(w) = weak.upgrade() {
            w.close()
        }
    });
    header.pack_end(&close);
    let settings = button("emblem-system-symbolic", tr("Настройки", "Settings"));
    settings.set_label("[+]");
    settings.connect_clicked(|_| with(|u| preferences(u)));
    header.pack_start(&settings);
    let layout = button(
        "object-flip-horizontal-symbolic",
        tr("Сменить расположение", "Switch layout"),
    );
    layout.set_label("< >");
    layout.connect_clicked(|_| {
        with(|u| {
            let mut c = u.cfg.clone();
            c.horizontal = !c.horizontal;
            u.apply(c)
        })
    });
    header.pack_end(&layout);
    root.append(&header);
    let top = gtk::Box::new(V, 0);
    let bottom = gtk::Box::new(V, 0);
    root.append(&top);
    let list = gtk::Box::new(V, 0);
    list.add_css_class("channels");
    let scroll = gtk::ScrolledWindow::builder()
        .child(&list)
        .propagate_natural_height(true)
        .propagate_natural_width(true)
        .max_content_height(370)
        .max_content_width(960)
        .build();
    root.append(&scroll);
    root.append(&bottom);
    let toast = adw::ToastOverlay::new();
    toast.set_child(Some(&root));
    win.set_content(Some(&toast));
    let css = gtk::CssProvider::new();
    gtk::style_context_add_provider_for_display(
        &WidgetExt::display(&win),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
    // Pointer hover and keyboard focus must never highlight two rows at once.
    let pointer = gtk::EventControllerMotion::new();
    pointer.set_propagation_phase(gtk::PropagationPhase::Capture);
    pointer.connect_motion(|c, _, _| {
        if let Some(w) = c.widget() {
            w.remove_css_class("keyboard-mode")
        }
    });
    pointer.connect_enter(|c, _, _| {
        if let Some(w) = c.widget() {
            w.remove_css_class("keyboard-mode")
        }
    });
    win.add_controller(pointer);
    let nav = gtk::EventControllerKey::new();
    nav.set_propagation_phase(gtk::PropagationPhase::Capture);
    nav.connect_key_pressed(|c, key, _, _| {
        use gdk::Key;
        if matches!(
            key,
            Key::Tab
                | Key::ISO_Left_Tab
                | Key::Up
                | Key::Down
                | Key::Left
                | Key::Right
                | Key::Home
                | Key::End
                | Key::plus
                | Key::minus
        ) {
            if let Some(w) = c.widget() {
                w.add_css_class("keyboard-mode")
            }
        }
        glib::Propagation::Proceed
    });
    win.add_controller(nav);
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(|_, k, _, _| {
        use gdk::Key;
        action(match k {
            Key::Escape => "quit",
            Key::AudioRaiseVolume => "up",
            Key::AudioLowerVolume => "down",
            Key::AudioMute => "mute",
            Key::AudioMicMute => "mic-mute",
            _ => return glib::Propagation::Proceed,
        });
        glib::Propagation::Stop
    });
    win.add_controller(keys);
    win.connect_visible_notify(|_| {
        glib::idle_add_local_once(|| with(|u| u.sync()));
    });
    let cfg = Config::load().unwrap_or_else(|e| {
        eprintln!("{e}");
        toast.add_toast(adw::Toast::new(tr(
            "Ошибка config.toml",
            "Error reading config.toml",
        )));
        Config::default()
    });
    let u = Ui {
        win,
        toast,
        list,
        top,
        bottom,
        scroll,
        css,
        cfg,
        data: Snapshot::default(),
        rows: vec![],
        header_buttons: [close, settings, layout],
        heading: gtk::Label::builder()
            .label(tr("Потоки", "Streams"))
            .xalign(0.)
            .css_classes(["caption", "section"])
            .build(),
        tray,
        queued: vec![],
    };
    u.style();
    UI.replace(Some(u));
}
impl Ui {
    fn adjust(&self, a: &str) {
        if let Some(n) = self.data.selected((a == "mic-mute") as i32) {
            match a {
                "up" => audio::volume(n.key, n.volume + 5.),
                "down" => audio::volume(n.key, n.volume - 5.),
                _ => audio::command(n.key, 1, (!n.muted) as u32, ""),
            }
        }
    }
    fn apply(&mut self, c: Config) {
        if let Err(e) = c.save() {
            self.toast.add_toast(adw::Toast::new(&e.to_string()));
            return;
        }
        if self.cfg.language != c.language {
            c.language.activate();
            self.heading.set_label(tr("Потоки", "Streams"));
            let [close, settings, layout] = &self.header_buttons;
            close.set_tooltip_text(Some(tr("Закрыть", "Close")));
            close.update_property(&[gtk::accessible::Property::Label(tr("Закрыть", "Close"))]);
            settings.set_tooltip_text(Some(tr("Настройки", "Settings")));
            layout.set_tooltip_text(Some(tr("Сменить расположение", "Switch layout")));
            if let Some(tray) = &self.tray {
                tray.update(|_| ());
            }
        }
        self.cfg = c;
        self.style();
        self.clear();
        self.sync()
    }
    fn style(&self) {
        let c = &self.cfg;
        let bg = gdk::RGBA::parse(&c.background).unwrap();
        self.css.load_from_string(&format!(
            r#"{}
.graphite {{ background: rgba({},{},{},{}); border-radius:{}px; }}
.controls button:checked {{color: {};}}
.graphite button:active, popover .selected {{ color: {}; }}
{}
"#,
            include_str!("style.css"),
            bg.red() * 255.,
            bg.green() * 255.,
            bg.blue() * 255.,
            c.opacity,
            c.radius,
            c.accent,
            c.accent,
            c.custom_css
        ));
        self.top.set_width_request(c.size);
        self.list.set_orientation(if c.horizontal { H } else { V });
        self.scroll.set_policy(
            if c.horizontal {
                gtk::PolicyType::Automatic
            } else {
                gtk::PolicyType::Never
            },
            if c.horizontal {
                gtk::PolicyType::Never
            } else {
                gtk::PolicyType::Automatic
            },
        );
        self.win.set_default_size(-1, -1)
    }
    fn clear(&mut self) {
        for container in [&self.top, &self.bottom, &self.list] {
            while let Some(w) = container.first_child() {
                container.remove(&w)
            }
        }
        self.rows.clear()
    }
    fn sync(&mut self) {
        if !self.win.is_visible() {
            self.clear();
            return;
        }
        let keys: Vec<Key> = self
            .data
            .selected(0)
            .into_iter()
            .chain(self.data.nodes.iter().filter(|n| n.key.0 == 2))
            .chain(self.data.selected(1))
            .map(|n| n.key)
            .collect();
        // Preserve the focus, animation and monitor of every surviving stream.
        if self.rows.iter().map(|r| r.key).ne(keys.iter().copied()) || keys.is_empty() {
            if keys.is_empty() {
                self.clear();
                self.list.append(&gtk::Label::new(Some(tr(
                    "Нет аудиоустройств",
                    "No audio devices",
                ))));
                return;
            }
            if self.rows.is_empty() {
                self.clear();
                self.top.append(&self.heading)
            }
            self.heading.set_visible(keys.iter().any(|k| k.0 != 0));
            let mut existing = std::mem::take(&mut self.rows);
            let mut prev: Option<gtk::Revealer> = None;
            for key in keys {
                let row = if let Some(i) = existing.iter().position(|r| r.key == key) {
                    existing.remove(i)
                } else {
                    let r = Row::new(key, &self.cfg);
                    if key.0 == 0 {
                        self.top.prepend(&r.card);
                        self.bottom.append(&r.output);
                    } else {
                        self.list.insert_child_after(&r.reveal, prev.as_ref());
                        r.reveal.set_reveal_child(true);
                        fade(&r.card, true)
                    }
                    r
                };
                if key.0 != 0 {
                    prev = Some(row.reveal.clone())
                }
                self.rows.push(row)
            }
            for row in existing {
                if row.key.0 == 0 {
                    self.top.remove(&row.card);
                    self.bottom.remove(&row.output)
                } else {
                    let rev = row.reveal;
                    rev.set_sensitive(false);
                    fade(&row.card, false);
                    rev.set_reveal_child(false);
                    let parent = self.list.downgrade();
                    glib::timeout_add_local_once(
                        std::time::Duration::from_millis(185),
                        move || {
                            if let Some(list) = parent.upgrade() {
                                if rev.parent().as_ref() == Some(list.upcast_ref()) {
                                    list.remove(&rev)
                                }
                            }
                        },
                    );
                }
            }
        }
        for row in &mut self.rows {
            if let Some(n) = self.data.nodes.iter().find(|n| n.key == row.key) {
                row.sync(n, &self.data)
            }
        }
    }
}
fn fade(widget: &impl IsA<gtk::Widget>, enter: bool) {
    let start = glib::monotonic_time();
    let from = if enter { 0. } else { widget.opacity() };
    widget.set_opacity(from);
    widget.add_tick_callback(move |w, clock| {
        let t = ((clock.frame_time() - start) as f64 / 155000.).clamp(0., 1.);
        w.set_opacity(if enter { t } else { from * (1. - t) });
        if t >= 1. {
            glib::ControlFlow::Break
        } else {
            glib::ControlFlow::Continue
        }
    });
}
struct Row {
    key: Key,
    card: gtk::Box,
    label: gtk::Label,
    icon: gtk::Image,
    mute: gtk::Button,
    scale: TextBar,
    reveal: gtk::Revealer,
    activity: gtk::Label,
    percent: gtk::Label,
    output: gtk::Box,
    last: Option<u32>,
    level: Cell<f64>,
    route: gtk::MenuButton,

    muted: Rc<Cell<bool>>,
    monitor: String,
    meter: Option<Meter>,
    choices: Vec<(u32, String, String, bool)>,
    identity: String,
}
impl Row {
    fn new(key: Key, c: &Config) -> Self {
        let card = gtk::Box::new(V, 2);
        card.add_css_class("channel");
        card.set_width_request(c.size);
        let master = key.0 == 0;
        if master {
            card.add_css_class("master")
        } else if key.0 == 1 {
            card.add_css_class("input")
        }
        let output = gtk::Box::new(V, 0);
        let devices = gtk::Box::new(H, 6);
        output.append(
            &gtk::Label::builder()
                .label(tr("Устройства", "Devices"))
                .xalign(0.)
                .css_classes(["caption", "section"])
                .build(),
        );
        output.append(&devices);
        devices.add_css_class("device-line");
        output.add_css_class("device");

        let line = gtk::Box::new(H, 6);
        let icon = gtk::Image::new();
        icon.set_pixel_size(14);
        icon.add_css_class("app-icon");
        icon.set_visible(c.icons);
        let device_line = if master { &devices } else { &line };
        let marker = gtk::Label::new(Some(">"));
        marker.add_css_class("marker");
        device_line.append(&marker);
        device_line.append(&icon);
        let label = gtk::Label::builder()
            .hexpand(true)
            .xalign(0.)
            .max_width_chars(12)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .build();
        device_line.append(&label);
        let percent = gtk::Label::new(Some("0%"));
        percent.add_css_class("percent");
        percent.set_visible(c.percentages);
        let activity = gtk::Label::builder()
            .width_chars(4)
            .xalign(1.)
            .css_classes(["activity"])
            .build();
        line.append(&activity);
        let muted = Rc::new(Cell::new(false));
        let m = muted.clone();
        let mute = button(
            "audio-volume-high-symbolic",
            tr("Вкл / выкл звук", "Toggle mute"),
        );
        mute.connect_clicked(move |_| audio::command(key, 1, (!m.get()) as u32, ""));
        mute.add_css_class("mute");
        line.append(&mute);
        let route = gtk::MenuButton::builder()
            .icon_name("pan-down-symbolic")
            .css_classes(["flat", "circular"])
            .build();
        route.set_child(Some(&gtk::Label::new(Some(if master {
            ">"
        } else {
            "..."
        }))));
        device_line.append(&route);
        line.append(&percent);
        if master {
            let title = gtk::Label::builder()
                .label(tr("Громкость", "Volume"))
                .hexpand(true)
                .xalign(0.)
                .css_classes(["caption", "volume-title"])
                .build();
            line.prepend(&title);
        }
        let scale = TextBar::new(key);
        let level = Cell::new(0.);
        card.append(&line);
        card.append(&scale);
        card.set_spacing(if master { 10 } else { 6 });
        let reveal = gtk::Revealer::builder()
            .transition_duration(175)
            .transition_type(if c.horizontal {
                gtk::RevealerTransitionType::SlideRight
            } else {
                gtk::RevealerTransitionType::SlideDown
            })
            .build();
        if !master {
            reveal.set_child(Some(&card))
        }
        let tap = gtk::GestureClick::new();
        let weak = scale.downgrade();
        tap.connect_pressed(move |_, _, _, _| {
            if let Some(w) = weak.upgrade() {
                w.grab_focus();
            }
        });
        card.add_controller(tap);
        Self {
            key,
            card,
            label,
            icon,
            mute,
            scale,
            percent,

            output,
            last: None,
            level,
            route,
            reveal,
            activity,
            muted,
            monitor: String::new(),
            meter: None,
            choices: vec![],
            identity: String::new(),
        }
    }
    fn sync(&mut self, n: &Node, data: &Snapshot) {
        let k = n.key.0;
        let identity = format!("{}:{}:{}", n.name, n.icon, n.title);
        if self.identity != identity {
            self.identity = identity;
            self.label.set_label(&n.title);
            self.label.set_tooltip_text(Some(&n.title));
            if k < 2 {
                self.icon.set_icon_name(Some(if k == 0 {
                    "audio-headphones-symbolic"
                } else {
                    "audio-input-microphone-symbolic"
                }))
            } else {
                app_icon(&self.icon, n)
            }
        }
        self.scale.sync(n.volume);
        let vol = n.volume.round() as u32;
        if self.last != Some(vol) {
            self.percent.set_label(&format!("{vol}%"));
            self.last = Some(vol)
        }
        if n.muted {
            self.card.add_css_class("muted")
        } else {
            self.card.remove_css_class("muted")
        }
        self.muted.set(n.muted);
        self.mute.set_label(if n.muted { "[x]" } else { "[ ]" });
        if n.muted {
            self.activity.set_text("")
        }
        let devices = data.nodes.iter().filter(|d| d.key.0 == (k == 1) as i32);
        let mut choices = vec![];
        let mut monitor = n.monitor.clone();
        for d in devices {
            let active = if k == 2 {
                n.target == d.key.1
            } else {
                n.key == d.key
            };
            if active {
                monitor = d.monitor.clone();
                self.route.set_tooltip_text(Some(&d.title))
            }
            choices.push((d.key.1, d.name.clone(), d.title.clone(), active))
        }
        if self.choices != choices {
            let menu = gtk::Popover::new();
            let box_ = gtk::Box::new(V, 2);
            for (id, name, title, active) in choices.clone() {
                let item = gtk::Button::with_label(&format!(
                    "{} {}",
                    if active { ">" } else { " " },
                    title
                ));
                item.add_css_class("flat");
                if active {
                    item.add_css_class("selected")
                }
                let pop = menu.downgrade();
                let key = n.key;
                item.connect_clicked(move |_| {
                    audio::command(key, 2, id, &name);
                    if let Some(p) = pop.upgrade() {
                        p.popdown()
                    }
                });
                box_.append(&item)
            }
            menu.set_has_arrow(false);
            menu.set_child(Some(&box_));
            menu.connect_map(move |_| {
                fade(&box_, true);
                let start = glib::monotonic_time();
                box_.add_tick_callback(move |b, clock| {
                    let t = ((clock.frame_time() - start) as f64 / 160000.).clamp(0., 1.);
                    b.set_margin_top((8. * (1. - t).powi(2)).round() as i32);
                    if t >= 1. {
                        glib::ControlFlow::Break
                    } else {
                        glib::ControlFlow::Continue
                    }
                });
            });
            self.route.set_popover(Some(&menu));
            self.choices = choices
        }
        if monitor != self.monitor {
            self.monitor = monitor;
            self.meter = None;
            self.level.set(0.);
            if !self.monitor.is_empty() {
                self.meter = audio::meter(n.key, &self.monitor)
            }
        }
    }
}
fn app_icon(img: &gtk::Image, n: &Node) {
    let theme = gtk::IconTheme::for_display(&img.display());
    for s in [&n.icon, &n.name, &n.title.to_lowercase()] {
        if !s.is_empty() && theme.has_icon(s) {
            img.set_icon_name(Some(s));
            return;
        }
    }
    for app in gio::AppInfo::all() {
        if (app.name().eq_ignore_ascii_case(&n.title)
            || (!n.name.is_empty()
                && app
                    .id()
                    .is_some_and(|id| id.eq_ignore_ascii_case(&format!("{}.desktop", n.name)))))
            && app.icon().is_some()
        {
            img.set_from_gicon(&app.icon().unwrap());
            return;
        }
    }
    img.set_icon_name(Some("audio-x-generic-symbolic"))
}
fn preferences(u: &Ui) {
    let w = adw::Window::builder()
        .title(tr("Настройки", "Settings"))
        .css_classes(["controls"])
        .transient_for(&u.win)
        .modal(true)
        .default_width(370)
        .build();
    let escape = gtk::EventControllerKey::new();
    let weak = w.downgrade();
    escape.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape {
            if let Some(window) = weak.upgrade() {
                window.close()
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    w.add_controller(escape);
    let root = gtk::Box::new(V, 8);
    let bar = adw::HeaderBar::new();
    bar.set_title_widget(Some(
        &gtk::Label::builder()
            .label(tr("Настройки", "Settings"))
            .css_classes(["settings-title"])
            .build(),
    ));
    root.append(&bar);
    let pages = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::SlideLeftRight)
        .transition_duration(165)
        .build();
    let form = gtk::Box::new(V, 6);
    form.set_margin_start(16);
    form.set_margin_end(16);
    form.set_margin_bottom(16);
    let row = |s: &str, widget: &gtk::Widget| {
        let line = gtk::Box::new(H, 8);
        line.append(
            &gtk::Label::builder()
                .label(s)
                .xalign(0.)
                .hexpand(true)
                .build(),
        );
        line.add_css_class("option");
        line.append(widget);
        form.append(&line)
    };
    let c = &u.cfg;
    let color = |s: &str, v: &str| {
        let e = gtk::Entry::builder().text(v).width_chars(10).build();
        row(s, e.upcast_ref());
        e
    };
    let language = gtk::DropDown::from_strings(&["Русский", "English"]);
    language.set_selected(u32::from(c.language == crate::language::Language::En));
    row("Язык / Language", language.upcast_ref());
    let accent = color(tr("Акцент", "Accent"), &c.accent);
    let bg = color(tr("Фон", "Background"), &c.background);
    let spin = |s: &str, min, max, v| {
        let e = gtk::SpinButton::with_range(min, max, 1.);
        e.set_value(v);
        row(s, e.upcast_ref());
        e
    };
    let opacity = spin(
        tr("Непрозрачность, %", "Opacity, %"),
        20.,
        100.,
        c.opacity * 100.,
    );
    let size = spin(
        tr("Ширина канала", "Channel width"),
        260.,
        640.,
        c.size as f64,
    );
    let radius = spin(tr("Скругление", "Corner radius"), 0., 40., c.radius as f64);
    let toggle = |s: &str, v| {
        let e = gtk::ToggleButton::builder()
            .active(v)
            .label(if v { "[x]" } else { "[ ]" })
            .build();
        e.connect_toggled(|btn| btn.set_label(if btn.is_active() { "[x]" } else { "[ ]" }));
        row(s, e.upcast_ref());
        e
    };
    let icons = toggle(tr("Иконки", "Icons"), c.icons);
    let percentages = toggle(tr("Проценты", "Percentages"), c.percentages);
    let auto = toggle(tr("Автозапуск", "Start at login"), c.autostart);
    let editor = gtk::Box::new(V, 6);
    editor.set_margin_start(16);
    editor.set_margin_end(16);
    editor.append(&gtk::Label::new(Some("GTK CSS")));
    let css = gtk::TextView::builder().monospace(true).build();
    css.buffer().set_text(&c.custom_css);
    editor.append(
        &gtk::ScrolledWindow::builder()
            .child(&css)
            .vexpand(true)
            .build(),
    );
    let msg = gtk::Label::builder().wrap(true).max_width_chars(40).build();
    let shortcuts = crate::shortcuts::Editor::new();
    pages.add_named(&shortcuts.page, Some("keys"));
    pages.add_named(&form, Some("main"));
    pages.add_named(&editor, Some("css"));
    pages.set_visible_child_name("main");
    let tabs = gtk::Box::new(H, 8);
    tabs.set_margin_start(16);
    for (name, title) in [
        ("main", tr("Интерфейс", "Interface")),
        ("keys", tr("Клавиши", "Shortcuts")),
        ("css", "GTK CSS"),
    ] {
        let tab = gtk::Button::with_label(title);
        tab.set_width_request(100);
        let p = pages.clone();
        tab.connect_clicked(move |_| p.set_visible_child_name(name));
        let weak = tab.downgrade();
        pages.connect_visible_child_name_notify(move |p| {
            if let Some(b) = weak.upgrade() {
                if p.visible_child_name().as_deref() == Some(name) {
                    b.add_css_class("selected");
                    let start = glib::monotonic_time();
                    b.add_tick_callback(move |btn, clock| {
                        let elapsed = clock.frame_time() - start;
                        if elapsed >= 150000 || !btn.has_css_class("selected") {
                            btn.set_label(title);
                            return glib::ControlFlow::Break;
                        }
                        let symbols = ['#', '+', '-', '/', '>'];
                        let frame = elapsed.max(0) as usize / 25000;
                        let count = title.chars().count();
                        let shown = (count * frame / 6).max(1);
                        let text: String = title
                            .chars()
                            .enumerate()
                            .map(|(i, c)| {
                                if i < shown || c == ' ' {
                                    c
                                } else {
                                    symbols[(i + frame) % symbols.len()]
                                }
                            })
                            .collect();
                        btn.set_label(&text);
                        glib::ControlFlow::Continue
                    });
                } else {
                    b.remove_css_class("selected")
                }
            }
        });
        if name == "main" {
            tab.add_css_class("selected")
        }
        tabs.append(&tab)
    }
    root.append(&tabs);
    root.append(&pages);
    root.append(&msg);
    let save = gtk::Button::with_label(tr("Сохранить", "Save"));
    save.add_css_class("suggested-action");
    root.append(&save);
    let weak = w.downgrade();
    save.connect_clicked(move |_| {
        let mut horizontal = false;
        with(|u| horizontal = u.cfg.horizontal);
        let b = css.buffer();
        let cfg = Config {
            language: if language.selected() == 1 {
                crate::language::Language::En
            } else {
                crate::language::Language::Ru
            },
            horizontal,
            accent: accent.text().into(),
            background: bg.text().into(),
            opacity: opacity.value() / 100.,
            size: size.value_as_int(),
            radius: radius.value_as_int(),
            icons: icons.is_active(),
            percentages: percentages.is_active(),
            autostart: auto.is_active(),
            custom_css: b.text(&b.start_iter(), &b.end_iter(), false).into(),
        };
        if let Err(e) = cfg.validate() {
            msg.set_text(&e);
            return;
        }
        let changes = match shortcuts.changes() {
            Ok(c) => c,
            Err(e) => {
                pages.set_visible_child_name("keys");
                msg.set_text(&e);
                return;
            }
        };
        let Some(window) = weak.upgrade() else { return };
        window.set_sensitive(false);
        window.set_deletable(false);
        let note = msg.clone();
        let pages = pages.clone();
        glib::spawn_future_local(async move {
            let result = if let Some((old, next)) = changes {
                gio::spawn_blocking(move || crate::shortcuts::install(old, next))
                    .await
                    .unwrap_or_else(|_| {
                        Err(tr("Ошибка сохранения сочетаний", "Failed to save shortcuts").into())
                    })
            } else {
                Ok(())
            };
            window.set_sensitive(true);
            window.set_deletable(true);
            if let Err(e) = result {
                pages.set_visible_child_name("keys");
                note.set_text(&e);
                return;
            }
            with(|u| u.apply(cfg));
            window.close();
        });
    });

    w.set_content(Some(&root));
    w.present()
}

#[cfg(test)]
#[test]
#[ignore = "Run through tests/smoke.sh in a private PipeWire session"]
fn smoke() {
    assert_eq!(std::env::var("GRAPHITE_PRIVATE").unwrap(), "yes");
    adw::init().unwrap();
    let app = adw::Application::builder()
        .application_id("io.github.graphite.Smoke")
        .build();
    app.register(None::<&gio::Cancellable>).unwrap();
    init(&app, None);
    action("show");
    audio::start();
    let wait = |check: fn(&Ui) -> bool| {
        let start = std::time::Instant::now();
        loop {
            glib::MainContext::default().iteration(false);
            let mut ok = false;
            with(|u| ok = check(u));
            if ok {
                return;
            }
            if start.elapsed().as_secs() > 4 {
                with(|u| eprintln!("{:?}", u.data.nodes));
                panic!("Timed out waiting for PipeWire")
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    wait(|u| u.rows.iter().any(|r| r.key.0 == 2 && r.level.get() > 0.));
    wait(|u| u.data.selected(1).is_some_and(|n| n.name == "mic_a"));
    with(|u| {
        u.rows
            .iter()
            .find(|r| r.key.0 == 1)
            .unwrap()
            .scale
            .set_value(46.)
    });
    wait(|u| {
        u.data
            .selected(1)
            .is_some_and(|n| (n.volume - 46.).abs() < 0.1)
    });
    // Send GTK controller signals only to the private test microphone.
    let mut bar = None;
    with(|u| bar = Some(u.rows.iter().find(|r| r.key.0 == 1).unwrap().scale.clone()));
    let bar = bar.unwrap();
    let controllers = bar.observe_controllers();
    let controller = |t: glib::Type| {
        (0..controllers.n_items())
            .filter_map(|i| controllers.item(i))
            .find(|c| c.type_() == t)
            .unwrap()
    };
    let keyboard = controller(gtk::EventControllerKey::static_type());
    let wheel = controller(gtk::EventControllerScroll::static_type());
    let drag = controller(gtk::GestureDrag::static_type());
    keyboard.emit_by_name::<bool>(
        "key-pressed",
        &[&gdk::Key::Right, &0u32, &gdk::ModifierType::empty()],
    );
    wait(|u| u.data.selected(1).is_some_and(|n| n.volume.round() == 47.));
    wheel.emit_by_name::<bool>("scroll", &[&0f64, &-1f64]);
    wait(|u| u.data.selected(1).is_some_and(|n| n.volume.round() == 49.));
    drag.emit_by_name::<()>("drag-begin", &[&0f64, &5f64]);
    wait(|u| u.data.selected(1).is_some_and(|n| n.volume.round() == 0.));
    let offset = bar.width() as f64 * 0.5;
    drag.emit_by_name::<()>("drag-update", &[&offset, &0f64]);
    drag.emit_by_name::<()>("drag-end", &[&offset, &0f64]);
    wait(|u| {
        u.data
            .selected(1)
            .is_some_and(|n| (48.0..53.0).contains(&n.volume))
    });
    action("mic-mute");
    wait(|u| u.data.selected(1).is_some_and(|n| n.muted));
    audio::command((1, 0), 2, 0, "mic_b");
    wait(|u| u.data.selected(1).is_some_and(|n| n.name == "mic_b"));
    for k in [0, 2] {
        with(|u| {
            u.rows
                .iter()
                .find(|r| r.key.0 == k)
                .unwrap()
                .scale
                .set_value(37.)
        });
        if k == 0 {
            wait(|u| {
                u.data
                    .selected(0)
                    .is_some_and(|n| (n.volume - 37.).abs() < 0.1)
            })
        } else {
            wait(|u| {
                u.data
                    .nodes
                    .iter()
                    .any(|n| n.key.0 == 2 && (n.volume - 37.).abs() < 0.1)
            })
        }
    }
    with(|u| {
        u.rows
            .iter()
            .find(|r| r.key.0 == 2)
            .unwrap()
            .mute
            .emit_clicked()
    });
    wait(|u| u.data.nodes.iter().any(|n| n.key.0 == 2 && n.muted));
    with(|u| {
        let row = u.rows.iter().find(|r| r.key.0 == 2).unwrap();
        let dest = row.choices.iter().find(|d| d.1 == "graphite_b").unwrap();
        audio::command(row.key, 2, dest.0, &dest.1);
    });
    wait(|u| {
        u.rows
            .iter()
            .any(|r| r.key.0 == 2 && r.choices.iter().any(|d| d.1 == "graphite_b" && d.3))
    });
    audio::command((0, 0), 2, 0, "graphite_b");
    wait(|u| u.data.selected(0).is_some_and(|n| n.name == "graphite_b"));
    with(|u| {
        let mut c = u.cfg.clone();
        c.horizontal = true;
        u.apply(c);
        assert!(Config::load().unwrap().horizontal);
        let mut cfg = u.cfg.clone();
        cfg.language = crate::language::Language::En;
        u.apply(cfg);
        assert_eq!(u.heading.text(), "Streams");
        assert!(
            matches!(&ksni::Tray::menu(&crate::Tray)[2], ksni::MenuItem::Standard(item) if item.label == "Quit")
        );
        assert_eq!(
            Config::load().unwrap().language,
            crate::language::Language::En
        );
        let mut cfg = u.cfg.clone();
        cfg.language = crate::language::Language::Ru;
        u.apply(cfg);
        assert_eq!(u.heading.text(), "Потоки");
        u.clear()
    });
}

#[test]
#[ignore = "Requires a graphical session"]
fn keyboard_hover() {
    adw::init().unwrap();
    let app = adw::Application::builder()
        .application_id("io.github.graphite.KeysTest")
        .build();
    app.register(None::<&gio::Cancellable>).unwrap();
    init(&app, None);
    action("show");
    let pump = |ms| {
        let start = std::time::Instant::now();
        while start.elapsed().as_millis() < ms {
            glib::MainContext::default().iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    let win = UI.with_borrow(|u| u.as_ref().unwrap().win.clone());
    pump(150);
    let a = gtk::Box::new(H, 0);
    let b = gtk::Box::new(H, 0);
    for row in [&a, &b] {
        row.add_css_class("channel");
        row.set_focusable(true);
        with(|u| u.list.append(row));
    }
    pump(300);
    a.grab_focus();
    win.add_css_class("keyboard-mode");
    b.set_state_flags(gtk::StateFlags::PRELIGHT, false);
    pump(200);
    assert!(a.color().red() > b.color().red());
    let model = win.observe_controllers();
    let pointer = (0..model.n_items())
        .find_map(|i| model.item(i).and_downcast::<gtk::EventControllerMotion>())
        .unwrap();
    pointer.emit_by_name::<()>("motion", &[&1f64, &1f64]);
    pump(200);
    assert!(b.color().red() > a.color().red());
    with(|u| preferences(u));
    pump(200);
    let list = gtk::Window::list_toplevels();
    let dialog = list
        .iter()
        .find_map(|w| {
            w.downcast_ref::<adw::Window>()
                .filter(|w| w.title().as_deref() == Some(tr("Настройки", "Settings")))
        })
        .unwrap();
    let root = dialog.content().unwrap();
    let stack = root
        .first_child()
        .unwrap()
        .next_sibling()
        .unwrap()
        .next_sibling()
        .unwrap()
        .downcast::<gtk::Stack>()
        .unwrap();
    stack.set_visible_child_name("keys");
    pump(450);
    assert_eq!(stack.visible_child_name().as_deref(), Some("keys"));
    dialog.close();
    win.close();
}

use crate::language::tr;
// A Pango text surface with one shared geometry for painting and hit testing.
use crate::audio::{self, Key};
use gtk::{gdk, glib, prelude::*, subclass::prelude::*};
use std::cell::Cell;

fn cells(width: i32, advance: f64) -> usize {
    ((width as f64 / advance).floor() as usize)
        .saturating_sub(2)
        .max(1)
}
fn position(x: f64, advance: f64, n: usize) -> f64 {
    let end = advance * (n + 1) as f64;
    let x = if x > end { (x - advance).max(end) } else { x };
    ((x - advance) * 100. / (n as f64 * advance))
        .round()
        .clamp(0., 150.)
}
fn parts(n: usize, v: f64) -> (String, String) {
    let filled = (n as f64 * v.clamp(0., 100.) / 100.).round() as usize;
    (
        format!("[{}", "#".repeat(filled)),
        format!("{}]", "-".repeat(n - filled)),
    )
}

mod imp {
    use super::*;
    #[derive(Default)]
    pub struct Bar {
        pub key: Cell<Key>,
        pub target: Cell<f64>,
        pub shown: Cell<f64>,
        pub from: Cell<f64>,
        pub start: Cell<i64>,
        pub running: Cell<bool>,
        pub drag: Cell<bool>,
        pub origin: Cell<f64>,
        pub pending: Cell<i64>,
        pub delayed: Cell<Option<f64>>,
    }
    #[glib::object_subclass]
    impl ObjectSubclass for Bar {
        const NAME: &'static str = "MixerTextBar";
        type Type = super::TextBar;
        type ParentType = gtk::Widget;
    }
    impl ObjectImpl for Bar {}
    impl WidgetImpl for Bar {
        fn measure(&self, o: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            if o == gtk::Orientation::Horizontal {
                (80, 120, -1, -1)
            } else {
                (24, 24, -1, -1)
            }
        }
        fn snapshot(&self, s: &gtk::Snapshot) {
            let w = self.obj();
            let (advance, n) = w.geometry();
            let (left, right) = parts(n, self.shown.get());
            let layout = w.create_pango_layout(Some(&left));
            let (_, h) = layout.pixel_size();
            let color = w.color();
            s.save();
            s.translate(&gtk::graphene::Point::new(
                0.,
                ((w.height() - h) / 2) as f32,
            ));
            s.append_layout(&layout, &color);
            s.translate(&gtk::graphene::Point::new(
                (left.len() as f64 * advance) as f32,
                0.,
            ));
            layout.set_text(&right);
            let mut dim = color;
            dim.set_alpha(color.alpha() * 0.49);
            s.append_layout(&layout, &dim);
            s.restore();
        }
    }
}
glib::wrapper! {
pub struct TextBar(ObjectSubclass<imp::Bar>) @extends gtk::Widget,@implements gtk::Accessible,gtk::Buildable,gtk::ConstraintTarget;
}
impl TextBar {
    fn geometry(&self) -> (f64, usize) {
        let advance =
            (self.create_pango_layout(Some("##########")).pixel_size().0 as f64 / 10.).max(1.);
        (advance, cells(self.width(), advance))
    }
    fn point(&self, x: f64) {
        let (step, n) = self.geometry();
        self.set_value(position(x, step, n))
    }
    pub fn new(key: Key) -> Self {
        let w: Self = glib::Object::builder()
            .property("focusable", true)
            .property("hexpand", true)
            .property("accessible-role", gtk::AccessibleRole::Slider)
            .build();
        w.imp().key.set(key);
        w.add_css_class("textbar");
        w.set_cursor_from_name(Some("ew-resize"));
        w.set_tooltip_text(Some(tr(
            "Громкость · ← → или колесо · за скобкой до 150%",
            "Volume · ← → or scroll · drag past the bracket for up to 150%",
        )));
        w.update_property(&[
            gtk::accessible::Property::ValueMin(0.),
            gtk::accessible::Property::ValueMax(150.),
            gtk::accessible::Property::Label(tr("Громкость", "Volume")),
        ]);
        let drag = gtk::GestureDrag::new();
        drag.connect_drag_begin(|g, x, _| {
            let w = g.widget().and_downcast::<TextBar>().unwrap();
            w.grab_focus();
            w.imp().origin.set(x);
            w.imp().drag.set(true);
            w.point(x);
        });
        drag.connect_drag_update(|g, dx, _| {
            if let Some(w) = g.widget().and_downcast::<TextBar>() {
                w.point(w.imp().origin.get() + dx)
            }
        });
        drag.connect_drag_end(|g, _, _| {
            if let Some(w) = g.widget().and_downcast::<TextBar>() {
                w.imp().drag.set(false)
            }
        });
        drag.connect_cancel(|g, _| {
            if let Some(w) = g.widget().and_downcast::<TextBar>() {
                w.imp().drag.set(false)
            }
        });
        w.add_controller(drag);
        let wheel = gtk::EventControllerScroll::new(
            gtk::EventControllerScrollFlags::BOTH_AXES | gtk::EventControllerScrollFlags::DISCRETE,
        );
        wheel.connect_scroll(|c, dx, dy| {
            if let Some(w) = c.widget().and_downcast::<TextBar>() {
                w.grab_focus();
                w.shift((dx - dy) * 2.)
            }
            glib::Propagation::Stop
        });
        w.add_controller(wheel);
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(|c, k, _, _| {
            if let Some(w) = c.widget().and_downcast::<TextBar>() {
                use gdk::Key;
                match k {
                    Key::Left | Key::Down | Key::minus => w.shift(-1.),
                    Key::Right | Key::Up | Key::plus => w.shift(1.),
                    Key::Home => w.set_value(0.),
                    Key::End => w.set_value(100.),
                    _ => return glib::Propagation::Proceed,
                }
            }
            glib::Propagation::Stop
        });
        w.add_controller(keys);
        w
    }
    fn shift(&self, d: f64) {
        self.set_value(self.imp().target.get() + d)
    }
    pub fn set_value(&self, v: f64) {
        let v = v.round().clamp(0., 150.);
        self.imp().delayed.set(None);
        self.imp().pending.set(glib::monotonic_time() + 120000);
        self.animate(v);
        audio::volume(self.imp().key.get(), v)
    }
    pub fn sync(&self, v: f64) {
        let b = self.imp();
        // A server update can arrive while a drag is in flight. Retain the
        // latest authoritative value even if no subsequent event follows.
        if (b.drag.get() || b.pending.get() > glib::monotonic_time())
            && (b.target.get() - v).abs() > 0.51
        {
            if b.delayed.replace(Some(v)).is_none() {
                let weak = self.downgrade();
                glib::timeout_add_local(std::time::Duration::from_millis(125), move || {
                    let Some(w) = weak.upgrade() else {
                        return glib::ControlFlow::Break;
                    };
                    let state = w.imp();
                    if state.delayed.get().is_none() {
                        return glib::ControlFlow::Break;
                    }
                    if state.drag.get() || state.pending.get() > glib::monotonic_time() {
                        return glib::ControlFlow::Continue;
                    }
                    if let Some(value) = state.delayed.take() {
                        w.animate(value.round())
                    }
                    glib::ControlFlow::Break
                });
            }
            return;
        }
        b.delayed.set(None);
        b.pending.set(0);
        self.animate(v.round())
    }
    fn animate(&self, v: f64) {
        let b = self.imp();
        if b.target.replace(v) == v {
            return;
        }
        self.update_property(&[gtk::accessible::Property::ValueNow(v)]);
        b.from.set(b.shown.get());
        b.start.set(glib::monotonic_time());
        if b.running.replace(true) {
            return;
        }
        self.add_tick_callback(|w, clock| {
            let b = w.imp();
            let t = ((clock.frame_time() - b.start.get()) as f64 / 150000.).clamp(0., 1.);
            b.shown
                .set(b.from.get() + (b.target.get() - b.from.get()) * t * (2. - t));
            w.queue_draw();
            if t >= 1. {
                b.running.set(false);
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }
}
#[test]
fn text_geometry() {
    assert_eq!(parts(28, 36.).0, "[##########");
    assert_eq!(parts(28, 94.).1, "--]");
    assert_eq!(parts(28, 0.).1.len(), 29);
    assert_eq!(position(8., 8., 28), 0.);
    assert_eq!(position(232., 8., 28), 100.);
    assert_eq!(position(236., 8., 28), 100.);
    assert_eq!(position(400., 8., 28), 150.);
}

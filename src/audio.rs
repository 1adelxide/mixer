use crate::language::tr;
use std::{
    cell::RefCell,
    ffi::{c_char, c_void, CStr, CString},
};
pub type Key = (i32, u32);
#[derive(Default, Clone, Debug)]
pub struct Node {
    pub key: Key,
    pub name: String,
    pub title: String,
    pub icon: String,
    pub target: u32,
    pub monitor: String,
    pub volume: f64,
    pub muted: bool,
}
#[derive(Default, Clone)]
pub struct Snapshot {
    pub nodes: Vec<Node>,
    pub devices: [String; 2],
}
impl Snapshot {
    pub fn selected(&self, k: i32) -> Option<&Node> {
        self.nodes
            .iter()
            .find(|n| n.key.0 == k && n.name == self.devices[k as usize])
            .or_else(|| self.nodes.iter().find(|n| n.key.0 == k))
    }
}
extern "C" {
    fn start_audio();
    fn change(k: i32, id: u32, action: i32, value: u32, name: *const c_char);
    fn watch(k: i32, id: u32, dev: *const c_char) -> *mut c_void;
    fn unwatch(m: *mut c_void);
}
pub fn start() {
    unsafe { start_audio() }
}
pub fn command((k, id): Key, action: i32, value: u32, name: &str) {
    if let Ok(s) = CString::new(name) {
        unsafe { change(k, id, action, value, s.as_ptr()) }
    }
}
pub fn volume(key: Key, p: f64) {
    command(key, 0, (p.clamp(0., 150.) * 655.36).round() as u32, "")
}
pub struct Meter(*mut c_void);
impl Drop for Meter {
    fn drop(&mut self) {
        unsafe { unwatch(self.0) }
    }
}
pub fn meter((k, id): Key, name: &str) -> Option<Meter> {
    let s = CString::new(name).ok()?;
    let m = unsafe { watch(k, id, s.as_ptr()) };
    (!m.is_null()).then_some(Meter(m))
}
thread_local! {static BUFFER:RefCell<Vec<Node>>=RefCell::default();}
// Copy borrowed PulseAudio strings before the info callback returns.
unsafe fn string(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}
#[no_mangle]
unsafe extern "C" fn node(
    k: i32,
    id: u32,
    name: *const c_char,
    title: *const c_char,
    icon: *const c_char,
    target: u32,
    monitor: *const c_char,
    v: u32,
    m: i32,
) {
    BUFFER.with_borrow_mut(|b| {
        b.push(Node {
            key: (k, id),
            name: string(name),
            title: string(title),
            icon: string(icon),
            target,
            monitor: string(monitor),
            volume: v as f64 / 655.36,
            muted: m != 0,
        })
    })
}
#[no_mangle]
unsafe extern "C" fn defaults(a: *const c_char, b: *const c_char) {
    let mut nodes = BUFFER.take();
    if a.is_null() && b.is_null() {
        nodes.clear()
    }
    let devices = [string(a), string(b)];
    crate::ui::update(Snapshot { nodes, devices })
}
#[no_mangle]
unsafe extern "C" fn failure(p: *const c_char) {
    let mut msg = string(p);
    if msg == "pipewire-disconnected" {
        msg = tr("Нет связи с PipeWire", "Cannot connect to PipeWire").into();
    }
    eprintln!("{msg}");
    gtk::glib::idle_add_local_once(move || crate::ui::error(&msg));
}
#[no_mangle]
extern "C" fn peak(k: i32, id: u32, v: f32) {
    crate::ui::peak((k, id), v)
}

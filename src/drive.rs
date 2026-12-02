//! A scripted driver, for checking the real interface without a person at it. `NEMO_MONITOR_SCRIPT=FILE` runs one step per line, injecting genuine egui pointer and
//! key events (so clicks go through the same code as a person's), and `shot NAME` saves what the window drew. Only enabled by that variable; nothing here runs otherwise.
//!
//!   wait N            N frames
//!   click TEXT        click the control whose label is TEXT (exact first, then containing), found among the controls drawn in the last frame
//!   key SPEC          Alt+3, Ctrl+Q, 2, Escape …
//!   level N           1, 2 or 3 (beginner, technical, advanced)
//!   shot NAME         save NAME.png in NEMO_MONITOR_SHOTS
//!   has TEXT          write PASS or FAIL to the log: is there a control with that label right now
//!   hasnt TEXT        the opposite
//!   log TEXT          write TEXT to the log
//!   select NAME       select an application in Processes (the same request the Overview makes)
//!   quit

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Rect};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

static ON: AtomicBool = AtomicBool::new(false);
static LAST: Mutex<Vec<(String, Rect)>> = Mutex::new(Vec::new());
static NOW: Mutex<Vec<(String, Rect)>> = Mutex::new(Vec::new());

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// a control draws itself: remember its label and where it is
pub fn reg(label: &str, r: Rect) {
    if on() {
        if let Ok(mut v) = NOW.lock() {
            v.push((label.to_string(), r));
        }
    }
}

pub struct Driver {
    steps: Vec<String>,
    i: usize,
    wait: u32,
    release: Option<(Pos2, Modifiers)>,
    out_dir: std::path::PathBuf,
    log: Vec<String>,
    shot_name: Option<String>,
    tries: u32,
    pub quit: bool,
    pub level: Option<u8>,
}

impl Driver {
    pub fn from_env() -> Option<Driver> {
        let f = std::env::var("NEMO_MONITOR_SCRIPT").ok()?;
        let steps: Vec<String> = std::fs::read_to_string(f).ok()?.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
        ON.store(true, Ordering::Relaxed);
        let out_dir = std::path::PathBuf::from(std::env::var("NEMO_MONITOR_SHOTS").unwrap_or_else(|_| "shots".into()));
        let _ = std::fs::create_dir_all(&out_dir);
        Some(Driver { steps, i: 0, wait: 30, release: None, out_dir, log: vec![], shot_name: None, tries: 0, quit: false, level: None })
    }

    fn say(&mut self, s: String) {
        self.log.push(s);
        let _ = std::fs::write(self.out_dir.join("log.txt"), self.log.join("\n") + "\n");
    }

    fn find(label: &str) -> Option<Rect> {
        let v = LAST.lock().ok()?;
        let l = label.to_lowercase();
        v.iter().find(|(n, _)| n.to_lowercase() == l).or_else(|| v.iter().find(|(n, _)| n.to_lowercase().contains(&l))).map(|(_, r)| *r)
    }

    fn has(label: &str) -> bool {
        Self::find(label).is_some()
    }

    /// called once per frame before the frame is built: may inject events
    pub fn hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        // what was drawn in the last frame becomes what can be clicked now
        if let (Ok(mut now), Ok(mut last)) = (NOW.lock(), LAST.lock()) {
            if !now.is_empty() {
                *last = std::mem::take(&mut *now);
            }
        }
        // a screenshot that came back
        if let Some(name) = self.shot_name.clone() {
            let img = raw.events.iter().find_map(|e| match e {
                Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            });
            if let Some(img) = img {
                let [w, h] = img.size;
                let mut buf = image::RgbaImage::new(w as u32, h as u32);
                for (i, p) in img.pixels.iter().enumerate() {
                    buf.put_pixel((i % w) as u32, (i / w) as u32, image::Rgba([p.r(), p.g(), p.b(), p.a()]));
                }
                let _ = buf.save(self.out_dir.join(format!("{name}.png")));
                self.say(format!("shot {name}"));
                self.shot_name = None;
            } else {
                ctx.request_repaint();
                return;
            }
        }
        if let Some((pos, m)) = self.release.take() {
            raw.events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed: false, modifiers: m });
            ctx.request_repaint();
            return;
        }
        if self.wait > 0 {
            self.wait -= 1;
            ctx.request_repaint();
            return;
        }
        let Some(step) = self.steps.get(self.i).cloned() else {
            self.quit = true;
            return;
        };
        self.i += 1;
        let (cmd, arg) = step.split_once(' ').map(|(a, b)| (a, b.trim())).unwrap_or((step.as_str(), ""));
        match cmd {
            "wait" => self.wait = arg.parse().unwrap_or(10),
            "click" => match Self::find(arg) {
                // the control exists but is scrolled out of view: scroll the page towards it (as a person would with the wheel) and try again
                Some(r) if !ctx.screen_rect().shrink(40.0).contains(r.center()) && self.tries < 25 => {
                    self.tries += 1;
                    let view = ctx.screen_rect();
                    let down = r.center().y > view.center().y;
                    // over the lower part of the page (a card, not a list with a scroll of its own), so the page scrolls rather than a table
                    raw.events.push(Event::PointerMoved(Pos2::new(view.center().x + 60.0, view.bottom() - 70.0)));
                    raw.events.push(Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, if down { -160.0 } else { 160.0 }), modifiers: Modifiers::NONE });
                    self.i -= 1;
                    self.wait = 3;
                }
                Some(r) => {
                    self.tries = 0;
                    let pos = r.center();
                    let m = Modifiers::NONE;
                    raw.events.push(Event::PointerMoved(pos));
                    raw.events.push(Event::PointerButton { pos, button: PointerButton::Primary, pressed: true, modifiers: m });
                    self.release = Some((pos, m));
                    self.wait = 6;
                    self.say(format!("click {arg}"));
                }
                None => {
                    let labels: Vec<String> = LAST.lock().map(|v| v.iter().map(|x| x.0.clone()).collect()).unwrap_or_default();
                    self.say(format!("MISS {arg}   (visible: {})", labels.join(" | ")));
                    self.wait = 3;
                }
            },
            "key" => {
                let mut m = Modifiers::NONE;
                let mut key = None;
                for part in arg.split('+') {
                    match part.to_lowercase().as_str() {
                        "alt" => m.alt = true,
                        "ctrl" => m.ctrl = true,
                        "shift" => m.shift = true,
                        k => key = Key::from_name(&k.to_uppercase()).or_else(|| Key::from_name(k)).or(match k { "1" => Some(Key::Num1), "2" => Some(Key::Num2), "3" => Some(Key::Num3), "4" => Some(Key::Num4), "5" => Some(Key::Num5), "6" => Some(Key::Num6), "7" => Some(Key::Num7), "," => Some(Key::Comma), _ => None }),
                    }
                }
                if let Some(k) = key {
                    raw.modifiers = m;
                    raw.events.push(Event::Key { key: k, physical_key: Some(k), pressed: true, repeat: false, modifiers: m });
                    raw.events.push(Event::Key { key: k, physical_key: Some(k), pressed: false, repeat: false, modifiers: m });
                    self.say(format!("key {arg}"));
                } else {
                    self.say(format!("MISS key {arg}"));
                }
                self.wait = 6;
            }
            "level" => {
                self.level = arg.parse().ok();
                self.wait = 6;
            }
            "shot" => {
                self.shot_name = Some(arg.to_string());
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            }
            "has" | "hasnt" => {
                let ok = Self::has(arg) == (cmd == "has");
                self.say(format!("{} {cmd} {arg}", if ok { "PASS" } else { "FAIL" }));
            }
            "select" => {
                // open an application in Processes, as another page would
                crate::ui::select_app(ctx, arg);
                self.say(format!("select {arg}"));
                self.wait = 10;
            }
            "log" => self.say(format!("log {arg}")),
            "quit" => self.quit = true,
            other => self.say(format!("unknown step {other}")),
        }
        ctx.request_repaint();
    }
}

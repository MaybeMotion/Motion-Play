//! Game controllers (Xbox, PlayStation, Switch Pro and others, through gilrs).
//!
//! A background thread turns controller input into a few simple actions:
//! move, confirm, back, favourite, and View+Menu together for Big Picture.
//! Holding a direction repeats it, like a keyboard. MotionPlay only listens
//! while its own window is in front: while you play, the thread just sleeps,
//! so a button press in your game can never start something in MotionPlay.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use eframe::egui;
use gilrs::{Axis, Button, EventType, Gilrs};

/// Set by the app every frame: true while MotionPlay's window is in front.
pub static LISTEN: AtomicBool = AtomicBool::new(false);

const REPEAT_AFTER: Duration = Duration::from_millis(380);
const REPEAT_EVERY: Duration = Duration::from_millis(110);
/// How far a stick must be pushed to count as a direction (and released to stop).
const STICK_ON: f32 = 0.6;
const STICK_OFF: f32 = 0.35;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pad {
    Up,
    Down,
    Left,
    Right,
    /// A / Cross.
    Confirm,
    /// B / Circle.
    Back,
    /// Y / Triangle.
    Favourite,
    /// View + Menu together.
    BigPicture,
}

fn direction(b: Button) -> Option<Pad> {
    Some(match b {
        Button::DPadUp => Pad::Up,
        Button::DPadDown => Pad::Down,
        Button::DPadLeft => Pad::Left,
        Button::DPadRight => Pad::Right,
        _ => return None,
    })
}

/// Starts listening to controllers. Returns None if Windows' controller support isn't available.
pub fn start(ctx: &egui::Context) -> Option<Receiver<Pad>> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    let (ready_tx, ready_rx) = channel();
    std::thread::spawn(move || {
        let Ok(mut gilrs) = Gilrs::new() else {
            let _ = ready_tx.send(false);
            return;
        };
        let _ = ready_tx.send(true);
        let send = |p: Pad| {
            let _ = tx.send(p);
            ctx.request_repaint();
        };
        let mut held_buttons: HashSet<Button> = HashSet::new();
        // The direction being held (pad or stick), when it started and when it last fired.
        let mut held: Option<(Pad, Instant, Instant)> = None;
        let mut stick = (0.0f32, 0.0f32);
        loop {
            if !LISTEN.load(Ordering::Relaxed) {
                // Not our turn: throw away anything pressed meanwhile, and rest.
                while gilrs.next_event().is_some() {}
                held_buttons.clear();
                held = None;
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
            while let Some(ev) = gilrs.next_event_blocking(Some(Duration::from_millis(40))) {
                match ev.event {
                    EventType::ButtonPressed(b, _) => {
                        held_buttons.insert(b);
                        if let Some(d) = direction(b) {
                            send(d);
                            held = Some((d, Instant::now(), Instant::now()));
                            continue;
                        }
                        let both = held_buttons.contains(&Button::Select) && held_buttons.contains(&Button::Start);
                        match b {
                            Button::Select | Button::Start if both => send(Pad::BigPicture),
                            Button::South => send(Pad::Confirm),
                            Button::East => send(Pad::Back),
                            Button::North => send(Pad::Favourite),
                            _ => {}
                        }
                    }
                    EventType::ButtonReleased(b, _) => {
                        held_buttons.remove(&b);
                        if direction(b).is_some() && held.is_some_and(|(d, ..)| Some(d) == direction(b)) {
                            held = None;
                        }
                    }
                    EventType::AxisChanged(Axis::LeftStickX, v, _) => stick.0 = v,
                    EventType::AxisChanged(Axis::LeftStickY, v, _) => stick.1 = v,
                    _ => {}
                }
                // The left stick works like the d-pad.
                let stick_dir = if stick.0.abs() > stick.1.abs() {
                    if stick.0 > STICK_ON {
                        Some(Pad::Right)
                    } else if stick.0 < -STICK_ON {
                        Some(Pad::Left)
                    } else {
                        None
                    }
                } else if stick.1 > STICK_ON {
                    Some(Pad::Up)
                } else if stick.1 < -STICK_ON {
                    Some(Pad::Down)
                } else {
                    None
                };
                let stick_released = stick.0.abs() < STICK_OFF && stick.1.abs() < STICK_OFF;
                match (stick_dir, held) {
                    (Some(d), None) => {
                        send(d);
                        held = Some((d, Instant::now(), Instant::now()));
                    }
                    (Some(d), Some((h, ..))) if d != h => {
                        send(d);
                        held = Some((d, Instant::now(), Instant::now()));
                    }
                    (None, Some(_)) if stick_released && !held_buttons.iter().any(|b| direction(*b).is_some()) => held = None,
                    _ => {}
                }
            }
            // Holding a direction repeats it.
            if let Some((d, since, last)) = held {
                let now = Instant::now();
                if now - since >= REPEAT_AFTER && now - last >= REPEAT_EVERY {
                    send(d);
                    held = Some((d, since, now));
                }
            }
        }
    });
    match ready_rx.recv_timeout(Duration::from_secs(3)) {
        Ok(true) => Some(rx),
        _ => None,
    }
}

//! Reacts to resume and device arrival/removal.
//!
//! Blocks on the event channel while idle. After an event it waits briefly for
//! USB to settle (more events in that window are merged), then re-applies the
//! current settings to the affected devices with a few bounded retries.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};

use crate::system::{Dev, SysEvent};
use crate::{AppState, KEYBOARD_ID, ZoneDto, log, notify_ui, write_hw};

const SETTLE: Duration = Duration::from_millis(1500);
const RETRY_DELAYS: [Duration; 4] =
    [Duration::from_secs(2), Duration::from_secs(5), Duration::from_secs(10), Duration::from_secs(20)];

/// Devices waiting to be re-applied.
#[derive(Default, Clone, Copy)]
struct Pending {
    board: bool,
    keyboard: bool,
}

impl Pending {
    fn add(&mut self, e: SysEvent) {
        match e {
            SysEvent::Resumed => {
                self.board = true;
                self.keyboard = true;
            }
            SysEvent::Arrived(Dev::Board) => self.board = true,
            SysEvent::Arrived(Dev::Keyboard) => self.keyboard = true,
            SysEvent::Removed(Dev::Board) => self.board = false,
            SysEvent::Removed(Dev::Keyboard) => self.keyboard = false,
        }
    }

    fn any(self) -> bool {
        self.board || self.keyboard
    }

    /// The settings that belong to the pending devices.
    fn filter(self, list: &[ZoneDto]) -> Vec<ZoneDto> {
        list.iter()
            .filter(|s| if s.id == KEYBOARD_ID { self.keyboard } else { self.board })
            .cloned()
            .collect()
    }
}

/// Logs a removal and drops that device's handle; other events are ignored here.
fn handle_removal(app: &AppHandle, st: &AppState, e: SysEvent) {
    if let SysEvent::Removed(dev) = e {
        log::write(&format!("{} disconnected", dev.name()));
        match dev {
            Dev::Board => st.devices.mb.reset_connection(),
            Dev::Keyboard => st.devices.kb.reset_connection(),
        }
        st.set_result(&Err(format!("{} disconnected. Settings will be re-applied when it is back.", dev.name())));
        notify_ui(app);
    }
}

pub fn run(app: AppHandle, rx: Receiver<SysEvent>) {
    while let Ok(first) = rx.recv() {
        let st = app.state::<AppState>();
        let mut pending = Pending::default();
        handle_removal(&app, &st, first);
        pending.add(first);
        if !pending.any() {
            continue;
        }
        log::write(&match first {
            SysEvent::Resumed => "resumed from sleep".to_string(),
            SysEvent::Arrived(d) => format!("{} connected", d.name()),
            SysEvent::Removed(_) => unreachable!(),
        });
        // Let the devices settle; merge any further events.
        let until = Instant::now() + SETTLE;
        loop {
            match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(e) => {
                    handle_removal(&app, &st, e);
                    pending.add(e);
                }
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        if pending.any() {
            reapply_with_retries(&app, &st, &rx, pending);
        }
    }
}

fn reapply_with_retries(app: &AppHandle, st: &AppState, rx: &Receiver<SysEvent>, mut pending: Pending) {
    // Old handles may be stale after resume or a replug.
    if pending.board {
        st.devices.mb.reset_connection();
    }
    if pending.keyboard {
        st.devices.kb.reset_connection();
    }
    for (attempt, delay) in std::iter::once(Duration::ZERO).chain(RETRY_DELAYS).enumerate() {
        if !delay.is_zero() {
            // Wait, but a new event changes what to write and means "try now".
            match rx.recv_timeout(delay) {
                Ok(e) => {
                    handle_removal(app, st, e);
                    pending.add(e);
                    if !pending.any() {
                        return; // everything pending was unplugged; its arrival starts over
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        let list = pending.filter(&st.settings.lock().unwrap());
        let r = write_hw(&st.devices, &list);
        st.set_result(&r);
        notify_ui(app);
        match r {
            Ok(()) => {
                log::write(&format!("settings re-applied (attempt {})", attempt + 1));
                return;
            }
            Err(e) => log::write(&format!("re-apply attempt {} failed: {e}", attempt + 1)),
        }
    }
    log::write("giving up re-applying until the device reconnects");
}

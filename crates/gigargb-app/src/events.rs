//! Reacts to resume and controller arrival/removal.
//!
//! Blocks on the event channel while idle. After an event it waits briefly for
//! the USB device to settle (more events in that window are merged), then
//! re-applies the current settings with a few bounded retries.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};

use crate::system::SysEvent;
use crate::{AppState, log, notify_ui, write_hw};

const SETTLE: Duration = Duration::from_millis(1500);
const RETRY_DELAYS: [Duration; 4] =
    [Duration::from_secs(2), Duration::from_secs(5), Duration::from_secs(10), Duration::from_secs(20)];

pub fn run(app: AppHandle, rx: Receiver<SysEvent>) {
    while let Ok(first) = rx.recv() {
        let st = app.state::<AppState>();
        if first == SysEvent::ControllerRemoved {
            removed(&app, &st);
            continue;
        }
        log::write(match first {
            SysEvent::Resumed => "resumed from sleep",
            _ => "RGB controller connected",
        });
        // Let the device settle; merge any further events.
        let until = Instant::now() + SETTLE;
        loop {
            match rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Ok(SysEvent::ControllerRemoved) => removed(&app, &st),
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        reapply_with_retries(&app, &st, &rx);
    }
}

fn removed(app: &AppHandle, st: &AppState) {
    log::write("RGB controller disconnected");
    st.svc.reset_connection();
    st.set_result(&Err("RGB controller disconnected. Settings will be re-applied when it is back.".into()));
    notify_ui(app);
}

fn reapply_with_retries(app: &AppHandle, st: &AppState, rx: &Receiver<SysEvent>) {
    st.svc.reset_connection(); // the old handle may be stale after resume
    for (attempt, delay) in std::iter::once(Duration::ZERO).chain(RETRY_DELAYS).enumerate() {
        if !delay.is_zero() {
            // Wait, but a new arrival means "try now".
            match rx.recv_timeout(delay) {
                Ok(SysEvent::ControllerRemoved) => {
                    removed(app, st);
                    return; // the next arrival starts over
                }
                Ok(_) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        let list = st.settings.lock().unwrap().clone();
        let r = write_hw(&st.svc, &list);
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
    log::write("giving up re-applying until the controller reconnects");
}

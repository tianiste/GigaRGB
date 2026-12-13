//! The single device-access layer.
//!
//! One dedicated thread owns the controller handle. Every hardware access is
//! a job sent to that thread and run in order, so no two threads ever touch
//! the device. The thread blocks on its queue while idle: no polling.
//!
//! If a call fails with an OS error (device unplugged, controller reset), the
//! handle is dropped, reopened once and the job retried. If that fails too the
//! error is returned and the next job tries to reconnect again.

use std::sync::mpsc::{self, Sender};
use std::thread::JoinHandle;

use crate::device::Controller;
use crate::error::{Error, Result};

type Job = Box<dyn FnOnce(&mut Option<Controller>) + Send>;

pub struct DeviceService {
    tx: Option<Sender<Job>>,
    thread: Option<JoinHandle<()>>,
}

fn run<T>(slot: &mut Option<Controller>, f: &mut dyn FnMut(&Controller) -> Result<T>) -> Result<T> {
    if slot.is_none() {
        *slot = Some(Controller::open()?);
    }
    f(slot.as_ref().unwrap())
}

impl DeviceService {
    pub fn start() -> DeviceService {
        let (tx, rx) = mpsc::channel::<Job>();
        let thread = std::thread::Builder::new()
            .name("gigargb-device".into())
            .spawn(move || {
                let mut slot: Option<Controller> = None;
                for job in rx {
                    job(&mut slot);
                }
            })
            .expect("spawn device thread");
        DeviceService { tx: Some(tx), thread: Some(thread) }
    }

    /// Runs `f` on the device thread and waits for the result.
    pub fn call<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnMut(&Controller) -> Result<T> + Send + 'static,
    {
        let (rtx, rrx) = mpsc::sync_channel(1);
        let mut f = f;
        let job: Job = Box::new(move |slot| {
            let mut r = run(slot, &mut f);
            if let Err(Error::Os { .. }) = r {
                // Stale handle: drop it, reconnect once, retry.
                *slot = None;
                r = run(slot, &mut f);
                if r.is_err() {
                    *slot = None;
                }
            }
            let _ = rtx.send(r);
        });
        self.tx.as_ref().ok_or(Error::ServiceStopped)?.send(job).map_err(|_| Error::ServiceStopped)?;
        rrx.recv().map_err(|_| Error::ServiceStopped)?
    }

    /// Forgets the open handle; the next call reconnects (e.g. after resume).
    pub fn reset_connection(&self) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Box::new(|slot| *slot = None));
        }
    }
}

impl Drop for DeviceService {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

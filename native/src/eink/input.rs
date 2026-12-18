//! `poll(2)` over the touchscreen and the bezel page-button device at once,
//! surfacing one [`InputEvent`]. The ready fd drains without blocking on the
//! other; `Touch::next_event` answers `None` short of a boundary and re-polls.

use std::os::fd::RawFd;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

use super::buttons::{Buttons, PageButton};
use super::touch::{Touch, TouchEvent};
use crate::orientation::Orientation;

/// How long [`Input::event`] blocks before surfacing a `Tick`.
const TICK_MS: libc::c_int = 500;

/// How long [`Input::follow_orientation`] leaves between `detect` reads.
const ORIENT_POLL: Duration = Duration::from_millis(1000);

/// A unified input event from either device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    Touch(TouchEvent),
    Page(PageButton),
    /// `poll` timed out with no input.
    Tick,
}

pub struct Input {
    touch: Touch,
    /// `None` where `Buttons::open` answers none.
    buttons: Option<Buttons>,
    /// The orientation both devices are set to.
    orientation: Orientation,
    /// When `orientation` was read; `None` asks for a read at once.
    checked: Option<Instant>,
    /// [`Input::set_covered`]'s state.
    covered: bool,
    /// The descriptors to wake on beside the input devices, from
    /// [`Input::watch`].
    watched: [RawFd; 2],
}

impl Input {
    pub fn new(touch: Touch, buttons: Option<Buttons>) -> Self {
        Self {
            touch,
            buttons,
            orientation: Orientation::Up,
            checked: None,
            covered: false,
            watched: [-1; 2],
        }
    }

    /// Sets `orientation` on `touch` and `buttons`.
    pub fn set_orientation(&mut self, orientation: Orientation) {
        self.orientation = orientation;
        self.touch.set_orientation(orientation);
        if let Some(buttons) = self.buttons.as_mut() {
            buttons.set_orientation(orientation);
        }
    }

    /// Re-reads [`Orientation::detect`] past `ORIENT_POLL` and applies a change
    /// to both devices, answering whether one landed. A covered `Input` reads
    /// nothing and takes the next read on the uncover.
    pub fn follow_orientation(&mut self) -> bool {
        if self.covered {
            return false;
        }
        if let Some(at) = self.checked
            && at.elapsed() < ORIENT_POLL
        {
            return false;
        }
        self.checked = Some(Instant::now());
        let seen = Orientation::detect();
        if seen == self.orientation {
            return false;
        }
        eprintln!("orientation: {:?} -> {seen:?}", self.orientation);
        self.set_orientation(seen);
        true
    }

    /// [`Input::follow_orientation`] with the `ORIENT_POLL` throttle skipped.
    pub fn follow_orientation_now(&mut self) -> bool {
        self.checked = None;
        self.follow_orientation()
    }

    /// [`Touch::set_covered`] and `Buttons::set_covered` over both devices.
    pub fn set_covered(&mut self, covered: bool) {
        self.covered = covered;
        if !covered {
            self.checked = None;
        }
        self.touch.set_covered(covered);
        if let Some(buttons) = self.buttons.as_mut() {
            buttons.set_covered(covered);
        }
    }

    /// [`Touch::set_keyboard`] over the touchscreen.
    pub fn set_keyboard(&mut self, up: bool) {
        self.touch.set_keyboard(up);
    }

    /// Wake on `fds` as well as on the input devices, answering an
    /// [`InputEvent::Tick`] where one is readable.
    pub fn watch(&mut self, fds: [Option<RawFd>; 2]) {
        self.watched = fds.map(|fd| fd.unwrap_or(-1));
    }

    /// [`Touch::retake`] and `Buttons::retake` over both devices.
    pub fn retake(&mut self) {
        self.touch.retake();
        if let Some(buttons) = self.buttons.as_mut() {
            buttons.retake();
        }
    }

    /// `discard` reads and drops every event queued on both devices. A tap made while an act held
    /// the screen and read nothing was aimed at a frame since gone: it answers nothing.
    pub fn discard(&mut self) -> Result<()> {
        // `Touch::next_event` answers `None` once the queue is empty: its device never blocks.
        while self.touch.next_event()?.is_some() {}
        if let Some(buttons) = self.buttons.as_mut() {
            // The button device blocks on a read, so each is asked for first.
            while readable(buttons.raw_fd()) {
                buttons.read_one()?;
            }
        }
        Ok(())
    }

    /// Block until the next event from either device (see
    /// [`Self::next_deadline`]); the everyday call, with only the idle
    /// `TICK_MS` wake and no arm deadline.
    pub fn event(&mut self) -> Result<InputEvent> {
        self.next_deadline(None)
    }

    /// [`Self::event`] with an [`InputEvent::Tick`] at `deadline`, past a busy
    /// touch fd: the timeout is the remaining time to the absolute `deadline`,
    /// recomputed each iteration. `None` gives a plain `TICK_MS` idle tick.
    pub fn next_deadline(&mut self, deadline: Option<Instant>) -> Result<InputEvent> {
        let touch_fd: RawFd = self.touch.raw_fd();
        loop {
            // At or past `deadline`, through move-jitter that kept `poll` busy.
            if let Some(d) = deadline
                && Instant::now() >= d
            {
                return Ok(InputEvent::Tick);
            }
            let button_fd: RawFd = self.buttons.as_ref().map(|b| b.raw_fd()).unwrap_or(-1);
            let mut fds = [
                libc::pollfd {
                    fd: touch_fd,
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: button_fd,
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: self.watched[0],
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: self.watched[1],
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            // A slot holding -1 is skipped by `poll`.
            let nfds: libc::nfds_t = fds.len() as libc::nfds_t;

            // Remaining time to `deadline`, floored at 1ms against a sub-ms
            // spin, else [`TICK_MS`]. `poll` wakes early on fd readiness.
            let timeout = match deadline {
                Some(d) => (d
                    .saturating_duration_since(Instant::now())
                    .as_millis()
                    .min(i32::MAX as u128) as libc::c_int)
                    .max(1),
                None => TICK_MS,
            };
            let rc = unsafe { libc::poll(fds.as_mut_ptr(), nfds, timeout) };
            if rc < 0 {
                let err = std::io::Error::last_os_error();
                if err.kind() == std::io::ErrorKind::Interrupted {
                    continue; // EINTR — re-arm the poll.
                }
                return Err(err).context("poll(touch, buttons)");
            }
            if rc == 0 {
                return Ok(InputEvent::Tick); // deadline reached, or idle timeout.
            }
            // `deadline` passed while `poll` blocked, with an event in the same
            // wake: the arm wins and the event surfaces next call. A finger
            // lifting on the threshold returns `Tick`, never `Up`.
            if let Some(d) = deadline
                && Instant::now() >= d
            {
                return Ok(InputEvent::Tick);
            }

            // Buttons first. `read_one` answers `None` on a release, autorepeat,
            // SYN or unmapped key, which re-polls.
            if let Some(buttons) = self.buttons.as_mut()
                && fds[1].revents & libc::POLLIN != 0
            {
                if let Some(page) = buttons.read_one()? {
                    return Ok(InputEvent::Page(page));
                }
                continue;
            }

            if fds[0].revents & libc::POLLIN != 0 {
                // `next_event` answers `None` short of a Down/Up boundary — a
                // move-only or partial packet — and re-polls. Touch is opened
                // `O_NONBLOCK` for this.
                if let Some(ev) = self.touch.next_event()? {
                    return Ok(InputEvent::Touch(ev));
                }
                continue;
            }

            // A `watched` slot is readable; the caller drains it.
            if fds[2..].iter().any(|fd| fd.revents & libc::POLLIN != 0) {
                return Ok(InputEvent::Tick);
            }

            // Spurious wake with no POLLIN — poll again.
        }
    }
}

/// `readable`: whether `fd` holds something to read now, asked without waiting.
fn readable(fd: RawFd) -> bool {
    let mut one = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    let rc = unsafe { libc::poll(&mut one, 1, 0) };
    rc > 0 && one.revents & libc::POLLIN != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::{PipeWriter, Write};
    use std::os::fd::{AsRawFd, OwnedFd};

    const EV_SYN: u16 = 0x00;
    const EV_KEY: u16 = 0x01;
    const EV_ABS: u16 = 0x03;
    const ABS_MT_POSITION_X: u16 = 0x35;
    const ABS_MT_POSITION_Y: u16 = 0x36;
    const ABS_MT_TRACKING_ID: u16 = 0x39;
    const KEY_PAGEUP: u16 = 104;

    /// `event`: one `input_event` as both readers take it, its timestamp zero.
    fn event(type_: u16, code: u16, value: i32) -> [u8; 16] {
        let mut raw = [0u8; 16];
        raw[8..10].copy_from_slice(&type_.to_ne_bytes());
        raw[10..12].copy_from_slice(&code.to_ne_bytes());
        raw[12..16].copy_from_slice(&value.to_ne_bytes());
        raw
    }

    /// `tap`: a finger down at `x`, `y` and lifted, each closed by a `SYN_REPORT`.
    fn tap(x: i32, y: i32) -> Vec<u8> {
        [
            event(EV_ABS, ABS_MT_TRACKING_ID, 7),
            event(EV_ABS, ABS_MT_POSITION_X, x),
            event(EV_ABS, ABS_MT_POSITION_Y, y),
            event(EV_SYN, 0, 0),
            event(EV_ABS, ABS_MT_TRACKING_ID, -1),
            event(EV_SYN, 0, 0),
        ]
        .concat()
    }

    /// `pipe`: a device's two ends, the end read as a `File` that blocks as `blocks` says.
    fn pipe(blocks: bool) -> (File, PipeWriter) {
        let (read, write) = std::io::pipe().unwrap();
        let read = File::from(OwnedFd::from(read));
        if !blocks {
            assert_eq!(
                unsafe { libc::fcntl(read.as_raw_fd(), libc::F_SETFL, libc::O_NONBLOCK) },
                0
            );
        }
        (read, write)
    }

    /// `devices`: an `Input` over a touch device that never blocks and a button device that
    /// does, as `Touch::open` and `Buttons::open` take them.
    fn devices() -> (Input, PipeWriter, PipeWriter) {
        let (touch, finger) = pipe(false);
        let (buttons, bezel) = pipe(true);
        let input = Input::new(Touch::over(touch), Some(Buttons::over(buttons)));
        (input, finger, bezel)
    }

    #[test]
    fn what_was_queued_is_dropped_and_what_comes_after_is_read() {
        let (mut input, mut finger, mut bezel) = devices();
        finger.write_all(&tap(100, 200)).unwrap();
        finger.write_all(&tap(300, 400)).unwrap();
        bezel.write_all(&event(EV_KEY, KEY_PAGEUP, 1)).unwrap();
        input.discard().unwrap();
        let soon = Instant::now() + Duration::from_millis(50);
        assert_eq!(input.next_deadline(Some(soon)).unwrap(), InputEvent::Tick);

        finger.write_all(&tap(500, 600)).unwrap();
        let soon = Instant::now() + Duration::from_secs(1);
        assert_eq!(
            input.next_deadline(Some(soon)).unwrap(),
            InputEvent::Touch(TouchEvent::Down { x: 500, y: 600 })
        );
        assert_eq!(
            input.next_deadline(Some(soon)).unwrap(),
            InputEvent::Touch(TouchEvent::Up { x: 500, y: 600 })
        );
    }

    /// A button device read with nothing on it would never answer.
    #[test]
    fn nothing_queued_is_nothing_to_wait_for() {
        let (mut input, _finger, _bezel) = devices();
        let began = Instant::now();
        input.discard().unwrap();
        assert!(began.elapsed() < Duration::from_secs(1));
    }
}

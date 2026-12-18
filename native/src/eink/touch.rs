//! evdev touchscreen reader. Multi-touch protocol B: `Down` and `Up` flush at
//! `SYN_REPORT`; a move between them updates `cur_x/cur_y`. Events are 16 raw
//! bytes. `pick_from_devices` scores `/proc/bus/input/devices` nodes.

use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

use anyhow::{Context, Result, bail};

use crate::orientation::Orientation;

// evdev type/code constants.
const EV_SYN: u16 = 0x00;
const SYN_REPORT: u16 = 0x00;
const EV_ABS: u16 = 0x03;
const ABS_MT_POSITION_X: u16 = 0x35;
const ABS_MT_POSITION_Y: u16 = 0x36;
const ABS_MT_TRACKING_ID: u16 = 0x39;
// Protocol-B contact selector: subsequent `ABS_MT_*` address this slot.
const ABS_MT_SLOT: u16 = 0x2f;
// Touchscreen capability bits in `/proc/bus/input/devices`: `EV_ABS` in
// `B: EV=`, `INPUT_PROP_DIRECT` in `B: PROP=`.
const EV_ABS_BIT: u32 = 3;
const INPUT_PROP_DIRECT: u32 = 1;

const EVENT_BYTES: usize = 16;

/// Side of the screenshot gesture's corner zones, in user-visible pixels.
const SCREENSHOT_CORNER_PX: u32 = 180;

/// Boundary events out of [`Touch::next_event`]: `Down` on a landing contact,
/// `Up` on the lift. A move between the two updates `cur_x/cur_y` silently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchEvent {
    Down {
        x: u32,
        y: u32,
    },
    Up {
        x: u32,
        y: u32,
    },
    /// Two contacts in opposite screen corners, either diagonal. No coords.
    Screenshot,
}

/// Horizontal-swipe direction over one stroke's start→end vector, from
/// [`classify_swipe`]. [`crate::app::App`] maps these to page turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwipeDir {
    /// Right-to-left drag → next page.
    Next,
    /// Left-to-right drag → previous page.
    Prev,
}

impl SwipeDir {
    /// `1` forward, `-1` back.
    pub fn step(self) -> i64 {
        match self {
            Self::Next => 1,
            Self::Prev => -1,
        }
    }
}

// _IOW('E', 0x90, int). Call sites cast with `as _` for `libc::ioctl`.
const EVIOCGRAB: libc::c_int = 0x40044590;

pub struct Touch {
    /// What this reader resolved to, for the log's header block.
    said: String,
    file: File,
    cur_x: i32,
    cur_y: i32,
    /// Set on `ABS_MT_TRACKING_ID >= 0`, cleared as a `Down` flushes.
    down_pending: bool,
    up_pending: bool,
    /// `ABS_MT_SLOT`: slot 0 drives `Down`/`Up`, slot 1 is the secondary.
    cur_slot: usize,
    slot0_active: bool,
    slot1_active: bool,
    slot1_x: i32,
    slot1_y: i32,
    /// Latches the gesture to one firing per two-contact episode.
    screenshot_latched: bool,
    /// After a screenshot fires, swallow the trailing slot-0 `Up`.
    suppress_next_up: bool,
    /// Whether `EVIOCGRAB` is held. A held grab is `file`'s only reader.
    grabbed: bool,
    /// Whether [`Touch::open`]'s `EVIOCGRAB` took. Read by [`Touch::retake`].
    exclusive: bool,
    /// [`Touch::set_covered`]'s state: no grab, no [`Touch::next_event`].
    covered: bool,
    /// [`Touch::set_keyboard`]'s state: no grab.
    keyboard: bool,
    /// Applied by [`Touch::transform_xy`].
    orientation: Orientation,
    fb_xres: u32,
    fb_yres: u32,
}

impl Touch {
    /// What this reader resolved to, for the log's header block.
    pub fn describe(&self) -> &str {
        &self.said
    }

    pub fn open(orientation: Orientation, fb_xres: u32, fb_yres: u32) -> Result<Self> {
        let (path, score) = find_touch_device()?;
        // `O_NONBLOCK` for the `poll(2)` multiplexer in `crate::eink::input`.
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&path)
            .with_context(|| format!("open {}", path.display()))?;
        // `EVIOCGRAB` takes non-NULL to grab and NULL to ungrab.
        let grab_res = unsafe { libc::ioctl(file.as_raw_fd(), EVIOCGRAB as _, 1) };
        let grabbed = grab_res == 0;
        if !grabbed {
            let err = std::io::Error::last_os_error();
            eprintln!(
                "!! touch: EVIOCGRAB failed on {} ({err}) — input is NOT exclusive; \
                 the framework will also act on these touches",
                path.display()
            );
        }
        // One line of what the reader resolved to. The node, the score that
        // chose it and the grab are the same on every launch of one build on
        // one Kindle: they belong in the log's header block, not its body.
        let said = format!(
            "touch={} {} grab={}",
            path.display(),
            match score {
                -1 => "alias".to_string(),
                n => format!("score={n}"),
            },
            match grabbed {
                true => "ok",
                false => "refused",
            },
        );
        Ok(Self::reading(
            said,
            file,
            grabbed,
            orientation,
            fb_xres,
            fb_yres,
        ))
    }

    /// `reading`: a reader of `file` holding no stroke, `grabbed` whether its `EVIOCGRAB` took.
    fn reading(
        said: String,
        file: File,
        grabbed: bool,
        orientation: Orientation,
        fb_xres: u32,
        fb_yres: u32,
    ) -> Self {
        Self {
            said,
            file,
            cur_x: 0,
            cur_y: 0,
            down_pending: false,
            up_pending: false,
            cur_slot: 0,
            slot0_active: false,
            slot1_active: false,
            slot1_x: 0,
            slot1_y: 0,
            screenshot_latched: false,
            suppress_next_up: false,
            grabbed,
            exclusive: grabbed,
            covered: false,
            keyboard: false,
            orientation,
            fb_xres,
            fb_yres,
        }
    }

    /// `over`: a reader of `file` in place of a device, upright on a 1264×1680 panel.
    #[cfg(test)]
    pub(super) fn over(file: File) -> Self {
        Self::reading(String::new(), file, false, Orientation::Up, 1264, 1680)
    }

    /// Raw fd for `poll(2)` multiplexing with the button device (see
    /// [`crate::eink::input`]). The `Touch` keeps ownership; callers only poll
    /// on it, then call [`Touch::next_event`] when it's readable.
    pub fn raw_fd(&self) -> RawFd {
        self.file.as_raw_fd()
    }

    /// Sets the `orientation` [`Touch::transform_xy`] applies to raw coords.
    pub fn set_orientation(&mut self, orientation: Orientation) {
        self.orientation = orientation;
    }

    /// Drops `EVIOCGRAB` and sets `covered` while another window covers this
    /// one; takes the grab back when that window goes.
    pub fn set_covered(&mut self, covered: bool) {
        if covered == self.covered {
            return;
        }
        self.covered = covered;
        self.apply_grab();
        self.forget_stroke();
    }

    /// Drops `EVIOCGRAB` and sets `keyboard`, taking the grab back on
    /// `false`. Ungrabbed, [`Touch::next_event`] answers keyboard touches.
    pub fn set_keyboard(&mut self, up: bool) {
        if up == self.keyboard {
            return;
        }
        self.keyboard = up;
        self.apply_grab();
        self.forget_stroke();
    }

    /// Holds `EVIOCGRAB` while `exclusive` and neither `covered` nor
    /// `keyboard`.
    fn apply_grab(&mut self) {
        let want = self.exclusive && !self.covered && !self.keyboard;
        if want == self.grabbed {
            return;
        }
        let ok =
            unsafe { libc::ioctl(self.file.as_raw_fd(), EVIOCGRAB as _, i32::from(want)) } == 0;
        self.grabbed = ok && want;
        eprintln!(
            "touch: covered={} keyboard={} grabbed={} ioctl={ok}",
            self.covered, self.keyboard, self.grabbed
        );
    }

    /// Retakes `EVIOCGRAB` where `exclusive` holds and `grabbed` does not.
    pub fn retake(&mut self) {
        if self.grabbed || self.covered || self.keyboard || !self.exclusive {
            return;
        }
        self.grabbed = unsafe { libc::ioctl(self.file.as_raw_fd(), EVIOCGRAB as _, 1) } == 0;
        if self.grabbed {
            eprintln!("touch: EVIOCGRAB retaken — exclusive");
        }
    }

    /// Clears the pending `Down`/`Up` boundary and both slots.
    fn forget_stroke(&mut self) {
        self.down_pending = false;
        self.up_pending = false;
        self.cur_slot = 0;
        self.slot0_active = false;
        self.slot1_active = false;
        self.screenshot_latched = false;
        self.suppress_next_up = false;
    }

    /// The available events drained. `Some` on a completed `Down`/`Up` boundary
    /// in orientation-corrected coords, `None` on a move-only or partial
    /// packet, which the caller re-polls. Boundary state lives on `self`.
    pub fn next_event(&mut self) -> Result<Option<TouchEvent>> {
        let mut buf = [0u8; EVENT_BYTES];
        loop {
            match self.file.read(&mut buf) {
                // Covered: the event is read and dropped.
                Ok(EVENT_BYTES) if self.covered => continue,
                Ok(EVENT_BYTES) => {}
                // A read answers whole 16-byte events: a short read is an
                // empty buffer.
                Ok(_) => return Ok(None),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return Ok(None),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e).context("read /dev/input/eventN"),
            }

            // Bytes 0..8 are the timestamp.
            let type_ = u16::from_ne_bytes([buf[8], buf[9]]);
            let code = u16::from_ne_bytes([buf[10], buf[11]]);
            let value = i32::from_ne_bytes([buf[12], buf[13], buf[14], buf[15]]);

            match (type_, code) {
                (EV_SYN, SYN_REPORT) => {
                    // Two contacts in opposite corners: the screenshot
                    // gesture, checked ahead of the single-touch flush and
                    // latched to one firing per two-finger episode.
                    if self.slot0_active && self.slot1_active {
                        if !self.screenshot_latched {
                            let (ax, ay) = self.transform_xy(self.cur_x, self.cur_y);
                            let (bx, by) = self.transform_xy(self.slot1_x, self.slot1_y);
                            if opposite_corners(ax, ay, bx, by, self.fb_xres, self.fb_yres) {
                                self.screenshot_latched = true;
                                // The gesture, not a tap: drop any queued slot-0
                                // boundary and swallow the eventual lift.
                                self.down_pending = false;
                                self.up_pending = false;
                                self.suppress_next_up = true;
                                return Ok(Some(TouchEvent::Screenshot));
                            }
                        }
                    } else {
                        self.screenshot_latched = false;
                    }

                    // Packet boundary, flushing the accumulated pending state.
                    // `up_pending` wins a packet carrying both.
                    if self.up_pending {
                        self.up_pending = false;
                        self.down_pending = false;
                        if self.suppress_next_up {
                            // Post-screenshot lift: drained, not surfaced.
                            self.suppress_next_up = false;
                        } else {
                            let (x, y) = self.transform_coords();
                            return Ok(Some(TouchEvent::Up { x, y }));
                        }
                    } else if self.down_pending {
                        self.down_pending = false;
                        let (x, y) = self.transform_coords();
                        return Ok(Some(TouchEvent::Down { x, y }));
                    }
                    // Move-only packet — keep draining.
                }
                (EV_ABS, ABS_MT_SLOT) => self.cur_slot = value.max(0) as usize,
                (EV_ABS, ABS_MT_TRACKING_ID) => match self.cur_slot {
                    // Slot 0 drives the single-touch Down/Up boundaries (taps,
                    // long-press). Slot 1 only feeds the two-finger gesture.
                    0 => {
                        if value >= 0 {
                            self.slot0_active = true;
                            self.down_pending = true;
                        } else if value == -1 {
                            self.slot0_active = false;
                            self.up_pending = true;
                        }
                    }
                    1 => self.slot1_active = value >= 0,
                    _ => {}
                },
                (EV_ABS, ABS_MT_POSITION_X) => match self.cur_slot {
                    0 => self.cur_x = value,
                    1 => self.slot1_x = value,
                    _ => {}
                },
                (EV_ABS, ABS_MT_POSITION_Y) => match self.cur_slot {
                    0 => self.cur_y = value,
                    1 => self.slot1_y = value,
                    _ => {}
                },
                _ => {}
            }
        }
    }

    fn transform_coords(&self) -> (u32, u32) {
        self.transform_xy(self.cur_x, self.cur_y)
    }

    /// Map raw panel coords to user-visible framebuffer coords for the current
    /// orientation. Shared by the slot-0 `Down`/`Up` path and the two-finger
    /// gesture.
    fn transform_xy(&self, x: i32, y: i32) -> (u32, u32) {
        let raw_x = x.max(0) as u32;
        let raw_y = y.max(0) as u32;
        match self.orientation {
            Orientation::Up => (raw_x, raw_y),
            // Both axes mirrored, matching the orientation-transformed fb
            // writes.
            Orientation::Down => (
                self.fb_xres.saturating_sub(1).saturating_sub(raw_x),
                self.fb_yres.saturating_sub(1).saturating_sub(raw_y),
            ),
        }
    }
}

/// True when two contacts occupy opposite corners — either diagonal
/// (top-right+bottom-left or top-left+bottom-right), in either finger order.
/// A corner is a [`SCREENSHOT_CORNER_PX`]-square box; coords are user-visible.
fn opposite_corners(ax: u32, ay: u32, bx: u32, by: u32, w: u32, h: u32) -> bool {
    let right = w.saturating_sub(SCREENSHOT_CORNER_PX);
    let bottom = h.saturating_sub(SCREENSHOT_CORNER_PX);
    let tl = |x: u32, y: u32| x < SCREENSHOT_CORNER_PX && y < SCREENSHOT_CORNER_PX;
    let tr = |x: u32, y: u32| x >= right && y < SCREENSHOT_CORNER_PX;
    let bl = |x: u32, y: u32| x < SCREENSHOT_CORNER_PX && y >= bottom;
    let br = |x: u32, y: u32| x >= right && y >= bottom;
    (tr(ax, ay) && bl(bx, by))
        || (bl(ax, ay) && tr(bx, by))
        || (tl(ax, ay) && br(bx, by))
        || (br(ax, ay) && tl(bx, by))
}

/// A stroke `(x0, y0)`→`(x1, y1)` as a horizontal page-flip swipe: at least
/// `xres / 5` of horizontal travel, twice as horizontal as vertical, within
/// ≈27° of horizontal. A tap or a vertical drift answers `None`.
pub fn classify_swipe(x0: u32, y0: u32, x1: u32, y1: u32, xres: u32) -> Option<SwipeDir> {
    let dx = x1 as i32 - x0 as i32;
    let dy = y1 as i32 - y0 as i32;
    let min_dx = (xres / 5).max(120) as i32;
    if dx.abs() < min_dx || dx.abs() < dy.abs() * 2 {
        return None;
    }
    Some(if dx < 0 {
        SwipeDir::Next
    } else {
        SwipeDir::Prev
    })
}

impl Drop for Touch {
    fn drop(&mut self) {
        if self.grabbed {
            unsafe {
                libc::ioctl(self.file.as_raw_fd(), EVIOCGRAB as _, 0);
            }
        }
    }
}

/// Names that are never a finger panel.
const PEN_NAMES: [&str; 4] = ["wacom", "digitizer", "stylus", "pen"];

/// Finger-panel names across the fleet. `pt_mt` is the Scribe's Parade
/// multitouch, sitting beside a Wacom pen node.
const TOUCH_NAMES: [&str; 9] = [
    "touch",
    "cyttsp",
    "zforce",
    "atmel",
    "fts",
    "focaltech",
    "goodix",
    "elan",
    "pt_mt",
];

/// The firmware's own alias, which outranks [`pick_from_devices`].
const TOUCH_ALIAS: &str = "/dev/input/touch";

/// The touchscreen node, and the score [`pick_from_devices`] gave it. The
/// firmware's own alias scores nothing: it needed no choosing.
fn find_touch_device() -> Result<(PathBuf, i32)> {
    if std::fs::metadata(TOUCH_ALIAS).is_ok() {
        return Ok((PathBuf::from(TOUCH_ALIAS), -1));
    }
    find_touch_device_by_scan()
}

/// Rank the `eventN` nodes when no firmware alias exists (KOA2, Colorsoft).
fn find_touch_device_by_scan() -> Result<(PathBuf, i32)> {
    let raw = std::fs::read_to_string("/proc/bus/input/devices")
        .context("read /proc/bus/input/devices")?;
    match pick_from_devices(&raw) {
        Some((node, score)) => Ok((PathBuf::from(format!("/dev/input/{node}")), score)),
        None => bail!("no touchscreen entry in /proc/bus/input/devices"),
    }
}

/// The scan's decision, split out from the I/O. Returns the winning
/// `eventN`.
fn pick_from_devices(raw: &str) -> Option<(String, i32)> {
    // `word_bits` indexes every `B: ABS=` bitmap read below.
    let word_bits = bitmap_word_bits(raw);

    let mut best: Option<(i32, String, String)> = None; // (score, event node, name)
    // A qualifying pen-named node, held as a last resort: `pen` is a substring
    // some panel name carries.
    let mut pen_fallback: Option<(String, String)> = None;
    for block in raw.split("\n\n") {
        let name = block
            .lines()
            .find_map(|l| l.strip_prefix("N: Name="))
            .unwrap_or("")
            .to_lowercase();
        let Some(node) = block
            .lines()
            .find_map(|l| l.strip_prefix("H: Handlers="))
            .and_then(|rest| rest.split_whitespace().find(|w| w.starts_with("event")))
        else {
            continue;
        };

        // The power key (no EV_ABS) and accelerometers (no INPUT_PROP_DIRECT)
        // fail this, which is what keeps them out of the running.
        let has_abs = first_hex_word(block, "B: EV=") & (1 << EV_ABS_BIT) != 0;
        let is_direct = first_hex_word(block, "B: PROP=") & (1 << INPUT_PROP_DIRECT) != 0;
        let name_match = TOUCH_NAMES.iter().any(|needle| name.contains(needle));
        if !(name_match || (has_abs && is_direct)) {
            continue;
        }

        // A pen node is held back, not dropped: it is taken only when nothing
        // else qualifies. Which node won is stated once, in the header block.
        if PEN_NAMES.iter().any(|needle| name.contains(needle)) {
            pen_fallback.get_or_insert((node.to_string(), name));
            continue;
        }

        // The multitouch position axes this parser reads. An unreadable
        // bitmap earns no points.
        let has_mt = has_bitmap_bit(block, "B: ABS=", ABS_MT_POSITION_X as u32, word_bits);

        let score = i32::from(name_match) * 4 + i32::from(has_mt) * 2 + i32::from(is_direct);
        if best.as_ref().is_none_or(|(b, _, _)| score > *b) {
            best = Some((score, node.to_string(), name));
        }
    }

    if let Some((score, node, _name)) = best {
        return Some((node, score));
    }
    // Nothing else qualified: a pen-named node is taken last.
    let (node, name) = pen_fallback?;
    eprintln!("?? touch: /dev/input/{node} (name={name:?}) is pen-named and the only candidate");
    Some((node, 0))
}

/// Bit width of the bitmap words in `/proc/bus/input/devices`, from its longest
/// hex word: each prints `%lx` with leading empty words elided, and a word past
/// 8 hex digits is 64-bit.
fn bitmap_word_bits(raw: &str) -> u32 {
    let widest = raw
        .lines()
        .filter(|l| l.starts_with("B: "))
        .flat_map(|l| l.split_whitespace())
        .filter(|w| w.chars().all(|c| c.is_ascii_hexdigit()))
        .map(|w| w.len())
        .max()
        .unwrap_or(0);
    if widest > 8 { 64 } else { 32 }
}

/// One bit of a `/proc/bus/input/devices` bitmap line. Words print
/// most-significant first with the lowest last, and indexing from the end holds
/// across any number of elided words.
fn has_bitmap_bit(block: &str, prefix: &str, bit: u32, word_bits: u32) -> bool {
    let Some(rest) = block.lines().find_map(|l| l.strip_prefix(prefix)) else {
        return false;
    };
    let words: Vec<&str> = rest.split_whitespace().collect();
    let from_end = (bit / word_bits) as usize;
    if from_end >= words.len() {
        return false;
    }
    u64::from_str_radix(words[words.len() - 1 - from_end], 16)
        .map(|w| (w >> (bit % word_bits)) & 1 == 1)
        .unwrap_or(false)
}

/// First hex word of the `prefix` line in a `/proc/bus/input/devices` block
/// (`B: EV=b` → `0xb`), `0` on an absent or unparseable line. EV and PROP fit
/// one word.
fn first_hex_word(block: &str, prefix: &str) -> u64 {
    block
        .lines()
        .find_map(|l| l.strip_prefix(prefix))
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|w| u64::from_str_radix(w, 16).ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `Next` steps forward and `Prev` back.
    #[test]
    fn a_swipe_steps_both_ways() {
        assert_eq!(SwipeDir::Next.step(), 1);
        assert_eq!(SwipeDir::Prev.step(), -1);
    }

    /// Verbatim `/proc/bus/input/devices` from a Kindle Scribe on 5.19.4.0.1:
    /// `WacomDigitizer` precedes `pt_mt`, carrying `EV_ABS` and
    /// `INPUT_PROP_DIRECT`.
    const SCRIBE_DEVICES: &str = "\
I: Bus=0019 Vendor=0001 Product=0001 Version=0100
N: Name=\"bd71828-pwrkey\"
P: Phys=gpio-keys/input0
H: Handlers=event0 perfmgr
B: PROP=0
B: EV=3
B: KEY=100000 0 0 0

I: Bus=0018 Vendor=003d Product=0000 Version=0000
N: Name=\"kx132-accel\"
P: Phys=
H: Handlers=event1 perfmgr
B: PROP=0
B: EV=9
B: ABS=1000007

I: Bus=0018 Vendor=2d1f Product=0158 Version=1827
N: Name=\"WacomDigitizer\"
P: Phys=
H: Handlers=event2 perfmgr
B: PROP=2
B: EV=b
B: KEY=1c03 0 0 0 0 0 0 0 0 0 0
B: ABS=f000003

I: Bus=0000 Vendor=0000 Product=0000 Version=0000
N: Name=\"pt_mt\"
P: Phys=2-0024/input0
H: Handlers=event3 perfmgr
B: PROP=2
B: EV=f
B: KEY=0
B: REL=0
B: ABS=ee18000 0

I: Bus=0018 Vendor=2d1f Product=0158 Version=1827
N: Name=\"stylus-custom\"
P: Phys=
H: Handlers=event4 perfmgr
B: PROP=0
B: EV=b
B: KEY=1c03 0 0 0 0 0 0 0 0 0 0
B: ABS=f000003
";

    #[test]
    fn scribe_picks_the_finger_panel_not_the_pen() {
        assert_eq!(
            pick_from_devices(SCRIBE_DEVICES)
                .map(|(node, _)| node)
                .as_deref(),
            Some("event3"),
            "must pick pt_mt; picking the Wacom node freezes the Kindle"
        );
    }

    /// The discriminator holds on capability alone: a panel name varies.
    #[test]
    fn the_pen_loses_on_capability_even_without_its_name() {
        let anonymised = SCRIBE_DEVICES
            .replace("WacomDigitizer", "acme-input-a")
            .replace("stylus-custom", "acme-input-b")
            .replace("pt_mt", "acme-input-c");
        assert_eq!(
            pick_from_devices(&anonymised)
                .map(|(node, _)| node)
                .as_deref(),
            Some("event3"),
            "ABS_MT axes alone should carry the decision"
        );
    }

    /// `B: ABS=ee18000 0` is two 32-bit words, most-significant first.
    /// `ABS_MT_POSITION_X` (0x35, bit 53) sits in the high word, and the Wacom
    /// node's single word carries no bit 53.
    #[test]
    fn abs_mt_bit_is_read_from_the_right_word() {
        let word_bits = bitmap_word_bits(SCRIBE_DEVICES);
        assert_eq!(word_bits, 32);

        let finger = "B: ABS=ee18000 0";
        let pen = "B: ABS=f000003";
        assert!(has_bitmap_bit(
            finger,
            "B: ABS=",
            ABS_MT_POSITION_X as u32,
            word_bits
        ));
        assert!(!has_bitmap_bit(
            pen,
            "B: ABS=",
            ABS_MT_POSITION_X as u32,
            word_bits
        ));
        // ABS_MT_SLOT (0x2f) and ABS_MT_TRACKING_ID (0x39) are the other axes
        // this parser depends on; both are in the same high word.
        assert!(has_bitmap_bit(finger, "B: ABS=", 0x2f, word_bits));
        assert!(has_bitmap_bit(
            finger,
            "B: ABS=",
            ABS_MT_TRACKING_ID as u32,
            word_bits
        ));
    }

    /// The pen exclusion leaves no Kindle without input. `pen` is a substring
    /// some panel name carries.
    #[test]
    fn a_pen_named_node_is_used_when_it_is_the_only_candidate() {
        let only_pen = "\
I: Bus=0018 Vendor=2d1f Product=0158 Version=1827
N: Name=\"acme-pen-touch\"
P: Phys=
H: Handlers=event2 perfmgr
B: PROP=2
B: EV=f
B: ABS=ee18000 0
";
        assert_eq!(
            pick_from_devices(only_pen).map(|(node, _)| node).as_deref(),
            Some("event2")
        );
    }

    /// …but it stays a last resort: with a real panel present, the pen loses.
    #[test]
    fn a_pen_named_node_still_loses_to_a_real_panel() {
        assert_eq!(
            pick_from_devices(SCRIBE_DEVICES)
                .map(|(node, _)| node)
                .as_deref(),
            Some("event3"),
            "the fallback must not promote the pen when something better exists"
        );
    }

    /// A Kindle with no touch node at all must report that, not pick the power
    /// key or the accelerometer.
    #[test]
    fn no_touch_node_yields_none() {
        let only_pwrkey = SCRIBE_DEVICES
            .split("\n\n")
            .next()
            .unwrap_or_default()
            .to_string();
        assert_eq!(pick_from_devices(&only_pwrkey), None);
    }

    // KOA2 / Colorsoft portrait width.
    const XRES: u32 = 1264;

    #[test]
    fn left_drag_is_next() {
        // Right→left across a third of the screen, near-horizontal.
        assert_eq!(
            classify_swipe(900, 800, 300, 820, XRES),
            Some(SwipeDir::Next)
        );
    }

    #[test]
    fn right_drag_is_prev() {
        assert_eq!(
            classify_swipe(300, 800, 900, 790, XRES),
            Some(SwipeDir::Prev)
        );
    }

    #[test]
    fn short_drag_is_not_a_swipe() {
        // A tap with a little drift — well under the xres/5 floor.
        assert_eq!(classify_swipe(600, 800, 660, 810, XRES), None);
    }

    #[test]
    fn vertical_drag_is_not_a_swipe() {
        // Long but mostly vertical — not a page flip.
        assert_eq!(classify_swipe(600, 300, 540, 900, XRES), None);
    }

    #[test]
    fn shallow_diagonal_still_counts() {
        // dx=400, dy=150 → 400 >= 2·150, horizontal enough to flip.
        assert_eq!(
            classify_swipe(900, 400, 500, 550, XRES),
            Some(SwipeDir::Next)
        );
    }
}

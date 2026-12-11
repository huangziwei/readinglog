//! `look`: the colours a screen is drawn in, off the Kindle's palette for the colour scheme set,
//! and a tone for each book off its cover.

use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};

use readinglog_native::ui::paint::Palette;

/// `Look`: every colour a page and its charts take, as RGB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub paper: [u8; 3],
    pub side: [u8; 3],
    pub card: [u8; 3],
    pub ink: [u8; 3],
    pub soft: [u8; 3],
    pub faint: [u8; 3],
    pub rule: [u8; 3],
    pub edge: [u8; 3],
    /// `l0`: a day with no reading, the colour [`Look::level`] answers at zero.
    pub l0: [u8; 3],
    /// `steps`: the four steps `charts::level` names, lightest first.
    pub steps: [[u8; 3]; 4],
    pub bar: [u8; 3],
    pub mark: [u8; 3],
    pub accent: [u8; 3],
    pub accent_soft: [u8; 3],
}

impl Look {
    /// `light`: paper, ink and rules in warm greys; `palette` for every mark.
    pub fn light(palette: &Palette) -> Self {
        Self {
            paper: [0xFB, 0xFA, 0xF7],
            side: [0xF2, 0xF0, 0xEB],
            card: [0xFF, 0xFF, 0xFF],
            ink: [0x1D, 0x1D, 0x1F],
            soft: [0x6B, 0x6B, 0x70],
            faint: [0xA4, 0xA3, 0xA0],
            rule: [0xE6, 0xE3, 0xDC],
            edge: [0xEE, 0xEB, 0xE5],
            l0: [0xEC, 0xE9, 0xE2],
            steps: [
                palette.steps[0],
                palette.steps[1],
                palette.steps[2],
                palette.steps[3],
            ],
            bar: palette.steps[2],
            mark: palette.mark,
            accent: palette.steps[3],
            accent_soft: palette.steps[1],
        }
    }

    /// `level`: the colour of a day on `level`, zero being no reading.
    pub fn level(&self, level: usize) -> [u8; 3] {
        match level {
            0 => self.l0,
            n => self.steps[(n - 1).min(3)],
        }
    }
}

/// `cover_tone`: a colour standing for the cover at `path`, its most colourful quarter averaged,
/// then held to a lightness a bar on paper reads at.
pub fn cover_tone(path: &Path) -> Option<[u8; 3]> {
    let picture = image::open(path).ok()?.thumbnail(24, 36).to_rgb8();
    let mut pixels: Vec<(f32, [f32; 3])> = picture
        .pixels()
        .map(|p| {
            let rgb = [p[0], p[1], p[2]].map(|c| c as f32 / 255.0);
            let (_, s, l) = hsl(rgb);
            // `s` weighed down near white and near black.
            (s * (1.0 - (2.0 * l - 1.0).abs()), rgb)
        })
        .collect();
    pixels.sort_by(|a, b| b.0.total_cmp(&a.0));
    let take = (pixels.len() / 4).max(1);
    let mut sum = [0.0f32; 3];
    for (_, rgb) in &pixels[..take] {
        for c in 0..3 {
            sum[c] += rgb[c];
        }
    }
    let (h, s, l) = hsl(sum.map(|c| c / take as f32));
    Some(from_hsl(h, s.clamp(0.18, 0.62), l.clamp(0.36, 0.56)))
}

/// `Stamp`: a file's device, inode and length, and its write and change times to the nanosecond.
pub(super) type Stamp = (u64, u64, u64, [i64; 4]);

/// `Tones`: a tone for each cover by its path, beside the file's [`Stamp`] as it was read.
type Tones = HashMap<PathBuf, (Stamp, Option<[u8; 3]>)>;

/// `TONES`: the tones [`cover_tones`] last found.
static TONES: LazyLock<Mutex<Tones>> = LazyLock::new(Mutex::default);

/// `cover_tones`: [`cover_tone`] of each of `covers`, `None` where it names none; a file whose
/// [`Stamp`] stands as `TONES` holds it is not read again, and the rest are read across the cores.
pub fn cover_tones(covers: &[Option<PathBuf>]) -> Vec<Option<[u8; 3]>> {
    let mut tones = TONES.lock().unwrap_or_else(PoisonError::into_inner);
    let stamps: Vec<Option<Stamp>> = covers
        .iter()
        .map(|cover| cover.as_deref().and_then(stamp))
        .collect();
    let mut out = vec![None; covers.len()];
    let mut read = Vec::new();
    for (at, (cover, now)) in covers.iter().zip(&stamps).enumerate() {
        let Some(path) = cover else {
            continue;
        };
        match tones.get(path) {
            Some((was, tone)) if now.as_ref() == Some(was) => out[at] = *tone,
            _ => read.push((at, path.as_path())),
        }
    }
    for (at, tone) in read_tones(&read) {
        out[at] = tone;
    }
    *tones = covers
        .iter()
        .zip(stamps)
        .zip(&out)
        .filter_map(|((cover, now), tone)| Some((cover.clone()?, (now?, *tone))))
        .collect();
    out
}

/// `read_tones`: [`cover_tone`] of each file `read` names, beside its place, the files shared out
/// over as many threads as the machine has cores.
fn read_tones(read: &[(usize, &Path)]) -> Vec<(usize, Option<[u8; 3]>)> {
    let cores = std::thread::available_parallelism().map_or(1, NonZeroUsize::get);
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..cores.min(read.len()))
            .map(|_| {
                scope.spawn(|| {
                    let mut found = Vec::new();
                    while let Some((at, path)) = read.get(next.fetch_add(1, Ordering::Relaxed)) {
                        found.push((*at, cover_tone(path)));
                    }
                    found
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| {
                worker
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    })
}

/// `stamp`: the [`Stamp`] of the file at `path`, `None` where its metadata cannot be read.
pub(super) fn stamp(path: &Path) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    let times = [
        meta.mtime(),
        meta.mtime_nsec(),
        meta.ctime(),
        meta.ctime_nsec(),
    ];
    Some((meta.dev(), meta.ino(), meta.len(), times))
}

/// `title_tone`: a tone for a book with no cover, off its title.
pub fn title_tone(title: &str) -> [u8; 3] {
    let mut hash: u32 = 2166136261;
    for b in title.bytes() {
        hash = (hash ^ b as u32).wrapping_mul(16777619);
    }
    from_hsl((hash % 360) as f32, 0.32, 0.48)
}

/// `rgb`, each channel 0 to 1, as hue in degrees, saturation and lightness.
fn hsl([r, g, b]: [f32; 3]) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = match max {
        m if m == r => 60.0 * (((g - b) / d) % 6.0),
        m if m == g => 60.0 * ((b - r) / d + 2.0),
        _ => 60.0 * ((r - g) / d + 4.0),
    };
    ((h + 360.0) % 360.0, s, l)
}

fn from_hsl(h: f32, s: f32, l: f32) -> [u8; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match h as u32 / 60 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r, g, b].map(|v| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_turns_round_through_its_own_hue() {
        for rgb in [
            [200u8, 40, 40],
            [40, 160, 90],
            [30, 60, 200],
            [128, 128, 128],
        ] {
            let (h, s, l) = hsl(rgb.map(|c| c as f32 / 255.0));
            let back = from_hsl(h, s, l);
            for c in 0..3 {
                assert!(
                    (back[c] as i32 - rgb[c] as i32).abs() <= 1,
                    "{rgb:?} → {back:?}"
                );
            }
        }
    }

    #[test]
    fn a_cover_rewritten_is_read_again() {
        let dir = crate::tests::scratch("cover-tones");
        let (red, blue) = (dir.join("red.png"), dir.join("blue.png"));
        let paint = |at: &Path, rgb: [u8; 3]| {
            image::RgbImage::from_pixel(30, 45, image::Rgb(rgb))
                .save(at)
                .unwrap();
        };
        paint(&red, [200, 30, 30]);
        paint(&blue, [30, 30, 200]);
        let covers = [Some(red.clone()), None, Some(dir.join("gone.png"))];
        let first = cover_tones(&covers);
        assert_eq!(first, [cover_tone(&red), None, None]);
        assert!(first[0].is_some());
        assert_eq!(cover_tones(&covers), first);
        std::fs::copy(&blue, &red).unwrap();
        assert_eq!(cover_tones(&covers)[0], cover_tone(&blue));
        assert_ne!(cover_tone(&blue), first[0]);
    }

    #[test]
    fn a_title_tone_stands_at_one_lightness() {
        let (_, s, l) = hsl(title_tone("Any Title").map(|c| c as f32 / 255.0));
        assert!(
            (l - 0.48).abs() < 0.01 && (s - 0.32).abs() < 0.02,
            "{s} {l}"
        );
    }
}

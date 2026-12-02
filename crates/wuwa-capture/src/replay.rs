//! Deterministic in-memory replay sources, stub OCR engine, and synthetic RGBA HUD frame
//! builder for cross-platform golden CV tests and demo telemetry simulations.

use std::collections::VecDeque;

use crate::ports::{CaptureError, Frame, FrameSource, InputEvent, InputSource, OcrEngine};
use crate::roi::{HudCalibrationProfile, NormalizedRect};

/// Deterministic [`FrameSource`] backed by an in-memory FIFO queue of [`Frame`]s.
#[derive(Debug, Default, Clone)]
pub struct MemoryFrameSource {
    frames: VecDeque<Frame>,
}

impl MemoryFrameSource {
    /// Creates a frame source yielding `frames` in iteration order.
    #[must_use]
    pub fn new(frames: impl IntoIterator<Item = Frame>) -> Self {
        Self {
            frames: frames.into_iter().collect(),
        }
    }

    /// Creates an empty frame source.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Appends a frame to the back of the replay queue.
    pub fn push(&mut self, frame: Frame) {
        self.frames.push_back(frame);
    }

    /// Returns the number of queued frames remaining.
    #[must_use]
    pub fn remaining(&self) -> usize {
        self.frames.len()
    }
}

impl FrameSource for MemoryFrameSource {
    fn next_frame(&mut self) -> Result<Option<Frame>, CaptureError> {
        Ok(self.frames.pop_front())
    }
}

/// Deterministic [`InputSource`] returning recorded [`InputEvent`]s either all on the
/// first poll or in pre-chunked batches across consecutive polls.
#[derive(Debug, Default, Clone)]
pub struct MemoryInputSource {
    batches: VecDeque<Vec<InputEvent>>,
}

impl MemoryInputSource {
    /// Creates an input source returning all `events` on the first [`InputSource::poll_events`]
    /// call and an empty vector on subsequent calls.
    #[must_use]
    pub fn new(events: Vec<InputEvent>) -> Self {
        let mut batches = VecDeque::new();
        if !events.is_empty() {
            batches.push_back(events);
        }
        Self { batches }
    }

    /// Creates an input source yielding one batch per [`InputSource::poll_events`] call.
    #[must_use]
    pub fn from_batches(batches: impl IntoIterator<Item = Vec<InputEvent>>) -> Self {
        Self {
            batches: batches.into_iter().collect(),
        }
    }

    /// Creates an empty input source.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Appends an additional batch of events to the poll queue.
    pub fn push_batch(&mut self, events: Vec<InputEvent>) {
        self.batches.push_back(events);
    }
}

impl InputSource for MemoryInputSource {
    fn poll_events(&mut self) -> Result<Vec<InputEvent>, CaptureError> {
        Ok(self.batches.pop_front().unwrap_or_default())
    }
}

type OcrCallback = Box<dyn Fn(&Frame) -> Result<String, CaptureError> + Send + Sync>;

/// Configurable stub [`OcrEngine`] returning canned text, errors, or closure output.
pub struct StubOcrEngine {
    handler: OcrCallback,
}

impl StubOcrEngine {
    /// Creates a stub OCR engine that always returns `text`.
    #[must_use]
    pub fn fixed(text: impl Into<String>) -> Self {
        let canned = text.into();
        Self {
            handler: Box::new(move |_| Ok(canned.clone())),
        }
    }

    /// Creates a stub OCR engine backed by a custom thread-safe closure.
    #[must_use]
    pub fn with_fn<F>(f: F) -> Self
    where
        F: Fn(&Frame) -> Result<String, CaptureError> + Send + Sync + 'static,
    {
        Self {
            handler: Box::new(f),
        }
    }

    /// Creates a stub OCR engine that always fails with [`CaptureError::OcrFailed`].
    #[must_use]
    pub fn failing(reason: impl Into<String>) -> Self {
        let msg = reason.into();
        Self {
            handler: Box::new(move |_| Err(CaptureError::OcrFailed(msg.clone()))),
        }
    }
}

impl OcrEngine for StubOcrEngine {
    fn read_text(&self, frame: &Frame) -> Result<String, CaptureError> {
        (self.handler)(frame)
    }
}

/// Optional boss HP bar rendering configuration for [`SyntheticHudBuilder`].
#[derive(Debug, Clone, Copy)]
struct SyntheticBossBar {
    hp_pct: f64,
    fill_rgba: [u8; 4],
    track_rgba: [u8; 4],
}

/// Optional slot highlight configuration for [`SyntheticHudBuilder`].
#[derive(Debug, Clone, Copy)]
enum SyntheticSlots {
    Active(u8),
    Equal([u8; 4]),
}

/// Deterministic synthetic RGBA8 HUD frame builder for golden CV tests and demo telemetry.
#[derive(Debug, Clone)]
pub struct SyntheticHudBuilder {
    width: u32,
    height: u32,
    timestamp_ms: u64,
    profile: HudCalibrationProfile,
    background: [u8; 4],
    boss_bar: Option<SyntheticBossBar>,
    slots: Option<SyntheticSlots>,
    extra_rects: Vec<(NormalizedRect, [u8; 4])>,
}

impl SyntheticHudBuilder {
    /// Starts building a synthetic `width x height` frame using `profile`.
    #[must_use]
    pub fn new(width: u32, height: u32, profile: HudCalibrationProfile) -> Self {
        Self {
            width,
            height,
            timestamp_ms: 0,
            profile,
            background: [18, 22, 30, 255],
            boss_bar: None,
            slots: None,
            extra_rects: Vec::new(),
        }
    }

    /// Sets the frame timestamp in milliseconds.
    #[must_use]
    pub const fn timestamp_ms(mut self, timestamp_ms: u64) -> Self {
        self.timestamp_ms = timestamp_ms;
        self
    }

    /// Sets the uniform background RGBA8 fill color.
    #[must_use]
    pub const fn background(mut self, rgba: [u8; 4]) -> Self {
        self.background = rgba;
        self
    }

    /// Draws a crimson boss HP bar inside `profile.boss_hp_bar` filled to `hp_pct` (`0.0..=100.0`).
    #[must_use]
    pub fn boss_hp_pct(mut self, hp_pct: f64) -> Self {
        self.boss_bar = Some(SyntheticBossBar {
            hp_pct: hp_pct.clamp(0.0, 100.0),
            fill_rgba: [215, 48, 48, 255],
            track_rgba: [24, 24, 28, 255],
        });
        self
    }

    /// Draws a gold/yellow shield-overlay boss HP bar filled to `hp_pct` (`0.0..=100.0`).
    #[must_use]
    pub fn boss_hp_shield_pct(mut self, hp_pct: f64) -> Self {
        self.boss_bar = Some(SyntheticBossBar {
            hp_pct: hp_pct.clamp(0.0, 100.0),
            fill_rgba: [235, 205, 70, 255],
            track_rgba: [24, 24, 28, 255],
        });
        self
    }

    /// Highlights the active team slot (`1..=3`) brightly while dimming the other two slots.
    #[must_use]
    pub const fn active_slot(mut self, slot: u8) -> Self {
        self.slots = Some(SyntheticSlots::Active(slot));
        self
    }

    /// Renders all three team slot indicators with identical RGBA color (ambiguous state).
    #[must_use]
    pub const fn equal_slots(mut self, rgba: [u8; 4]) -> Self {
        self.slots = Some(SyntheticSlots::Equal(rgba));
        self
    }

    /// Fills an arbitrary normalized ROI with a solid RGBA8 color.
    #[must_use]
    pub fn fill_rect(mut self, roi: NormalizedRect, rgba: [u8; 4]) -> Self {
        self.extra_rects.push((roi, rgba));
        self
    }

    /// Renders the configured synthetic HUD into a validated [`Frame`].
    pub fn build(self) -> Result<Frame, CaptureError> {
        let pixel_count = usize::try_from(self.width)
            .ok()
            .and_then(|w| {
                usize::try_from(self.height)
                    .ok()
                    .and_then(|h| w.checked_mul(h))
            })
            .ok_or(CaptureError::InvalidFrame {
                width: self.width,
                height: self.height,
            })?;

        if pixel_count == 0 {
            return Err(CaptureError::InvalidFrame {
                width: self.width,
                height: self.height,
            });
        }

        let byte_len = pixel_count
            .checked_mul(4)
            .ok_or(CaptureError::InvalidFrame {
                width: self.width,
                height: self.height,
            })?;

        let mut rgba = Vec::with_capacity(byte_len);
        for _ in 0..pixel_count {
            rgba.extend_from_slice(&self.background);
        }

        if let Some(bar) = self.boss_bar {
            let (x0, y0, w, h) = self
                .profile
                .boss_hp_bar
                .to_pixel_bounds(self.width, self.height)?;
            // Draw thin top & bottom HUD bar bezel lines matching real WuWa boss HP framing
            // so even an empty 0% track stands out cleanly from uniform dark screens.
            let frame_bezel = [125, 130, 140, 255];
            if y0 > 0 {
                paint_pixel_rect(&mut rgba, self.width, x0, y0 - 1, w, 1, frame_bezel);
            }
            if y0 + h < self.height {
                paint_pixel_rect(&mut rgba, self.width, x0, y0 + h, w, 1, frame_bezel);
            }
            paint_pixel_rect(&mut rgba, self.width, x0, y0, w, h, bar.track_rgba);

            let fill_w = ((w as f64) * (bar.hp_pct / 100.0)).round() as u32;
            if fill_w > 0 {
                paint_pixel_rect(
                    &mut rgba,
                    self.width,
                    x0,
                    y0,
                    fill_w.min(w),
                    h,
                    bar.fill_rgba,
                );
            }
        }

        if let Some(slot_mode) = self.slots {
            let slot_rects = [
                (1u8, self.profile.slot_1_indicator),
                (2u8, self.profile.slot_2_indicator),
                (3u8, self.profile.slot_3_indicator),
            ];
            for (slot_id, rect) in slot_rects {
                let color = match slot_mode {
                    SyntheticSlots::Active(active) if active == slot_id => [235, 240, 250, 255],
                    SyntheticSlots::Active(_) => [48, 52, 62, 255],
                    SyntheticSlots::Equal(c) => c,
                };
                let (x0, y0, w, h) = rect.to_pixel_bounds(self.width, self.height)?;
                paint_pixel_rect(&mut rgba, self.width, x0, y0, w, h, color);
            }
        }

        for (roi, color) in self.extra_rects {
            let (x0, y0, w, h) = roi.to_pixel_bounds(self.width, self.height)?;
            paint_pixel_rect(&mut rgba, self.width, x0, y0, w, h, color);
        }

        Frame::try_new(self.timestamp_ms, self.width, self.height, rgba)
    }
}

/// Paints a solid RGBA rectangle into an existing frame buffer.
fn paint_pixel_rect(
    rgba: &mut [u8],
    frame_width: u32,
    x0: u32,
    y0: u32,
    w: u32,
    h: u32,
    color: [u8; 4],
) {
    let fw = frame_width as usize;
    for py in y0..(y0 + h) {
        let row_base = py as usize * fw;
        for px in x0..(x0 + w) {
            let idx = (row_base + px as usize) * 4;
            rgba[idx..idx + 4].copy_from_slice(&color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::CombatAction;
    use crate::roi::measure_boss_hp_pct;

    #[test]
    fn memory_frame_source_yields_frames_in_fifo_order() {
        let profile = HudCalibrationProfile::default_16_9();
        let f1 = SyntheticHudBuilder::new(320, 180, profile.clone())
            .timestamp_ms(100)
            .boss_hp_pct(100.0)
            .build()
            .expect("frame 1");
        let f2 = SyntheticHudBuilder::new(320, 180, profile.clone())
            .timestamp_ms(200)
            .boss_hp_pct(50.0)
            .build()
            .expect("frame 2");

        let mut source = MemoryFrameSource::new([f1]);
        source.push(f2);
        assert_eq!(source.remaining(), 2);

        let first = source
            .next_frame()
            .expect("poll 1")
            .expect("frame 1 present");
        assert_eq!(first.timestamp_ms, 100);
        let (hp1, _) = measure_boss_hp_pct(&first, profile.boss_hp_bar);
        assert!(hp1.is_some_and(|v| (v - 100.0).abs() <= 1.5));

        let second = source
            .next_frame()
            .expect("poll 2")
            .expect("frame 2 present");
        assert_eq!(second.timestamp_ms, 200);
        assert_eq!(source.remaining(), 0);
        assert_eq!(source.next_frame().expect("poll 3"), None);
    }

    #[test]
    fn memory_input_source_supports_single_drain_and_batched_polls() {
        let ev1 = InputEvent {
            timestamp_ms: 500,
            action: CombatAction::Skill,
        };
        let ev2 = InputEvent {
            timestamp_ms: 1_000,
            action: CombatAction::Swap(2),
        };

        let mut single = MemoryInputSource::new(vec![ev1, ev2]);
        assert_eq!(single.poll_events().expect("first poll"), vec![ev1, ev2]);
        assert!(single.poll_events().expect("second poll").is_empty());

        let mut batched = MemoryInputSource::from_batches([vec![ev1], vec![ev2]]);
        assert_eq!(batched.poll_events().expect("batch 1"), vec![ev1]);
        assert_eq!(batched.poll_events().expect("batch 2"), vec![ev2]);
        assert!(batched.poll_events().expect("batch 3").is_empty());
    }

    #[test]
    fn stub_ocr_engine_supports_fixed_closure_and_error_modes() {
        let frame = Frame::try_new(0, 4, 4, vec![0; 4 * 4 * 4]).expect("frame");

        let fixed = StubOcrEngine::fixed("03:15");
        assert_eq!(fixed.read_text(&frame).expect("fixed ocr"), "03:15");

        let dynamic = StubOcrEngine::with_fn(|f| Ok(format!("{}x{}", f.width(), f.height())));
        assert_eq!(dynamic.read_text(&frame).expect("dynamic ocr"), "4x4");

        let failing = StubOcrEngine::failing("no language pack");
        assert_eq!(
            failing.read_text(&frame),
            Err(CaptureError::OcrFailed("no language pack".to_string()))
        );
    }
}

//! Hexagonal 0-Touch capture ports for passive screen capture, read-only input
//! logging, and OCR recognition.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors produced by 0-Touch capture and OCR ports.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum CaptureError {
    /// The underlying capture source is unavailable or disconnected.
    #[error("capture source unavailable: {0}")]
    Unavailable(String),

    /// A captured frame has invalid dimensions or a mismatched RGBA buffer size.
    #[error("invalid frame dimensions or buffer length: {width}x{height}")]
    InvalidFrame { width: u32, height: u32 },

    /// Text recognition failed for a frame or region of interest.
    #[error("OCR recognition failed: {0}")]
    OcrFailed(String),
}

/// High-level combat action observed from read-only OS input logging.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CombatAction {
    /// Switch to the resonator in the given 1-indexed team slot.
    Swap(u8),
    BasicAttack,
    HeavyAttack,
    Skill,
    Liberation,
    Echo,
    Dodge,
    Jump,
}

/// A timestamped combat input event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputEvent {
    pub timestamp_ms: u64,
    pub action: CombatAction,
}

/// An RGBA8 video frame captured passively from the OS compositor or replay source.
///
/// The `width`, `height`, and `rgba` fields are kept private so callers must construct
/// frames through [`Frame::try_new`], preserving the `rgba.len() == width * height * 4`
/// invariant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub timestamp_ms: u64,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl Frame {
    /// Constructs a validated [`Frame`], ensuring non-zero dimensions and an exact
    /// `width * height * 4` RGBA byte length without arithmetic overflow.
    pub fn try_new(
        timestamp_ms: u64,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) -> Result<Self, CaptureError> {
        if width == 0 || height == 0 {
            return Err(CaptureError::InvalidFrame { width, height });
        }

        let expected_len = usize::try_from(width)
            .ok()
            .and_then(|w| usize::try_from(height).ok().and_then(|h| w.checked_mul(h)))
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or(CaptureError::InvalidFrame { width, height })?;

        if rgba.len() != expected_len {
            return Err(CaptureError::InvalidFrame { width, height });
        }

        Ok(Self {
            timestamp_ms,
            width,
            height,
            rgba,
        })
    }

    /// Returns the frame width in pixels.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Returns the frame height in pixels.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Returns the validated RGBA8 pixel buffer.
    #[must_use]
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    /// Consumes the frame and returns the owned RGBA8 pixel buffer.
    #[must_use]
    pub fn into_rgba(self) -> Vec<u8> {
        self.rgba
    }
}

/// Passive screen-capture or deterministic video replay port.
pub trait FrameSource: Send {
    /// Returns the next available frame, or `Ok(None)` when no new frame is ready
    /// or a replay stream has reached its end.
    fn next_frame(&mut self) -> Result<Option<Frame>, CaptureError>;
}

/// Read-only OS input listener or recorded input replay port.
pub trait InputSource: Send {
    /// Drains any combat input events observed since the previous poll.
    fn poll_events(&mut self) -> Result<Vec<InputEvent>, CaptureError>;
}

/// Optical character recognition engine port for extracting text from captured frames.
pub trait OcrEngine: Send + Sync {
    /// Extracts text from the provided frame or cropped region of interest.
    fn read_text(&self, frame: &Frame) -> Result<String, CaptureError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_try_new_accepts_valid_rgba_buffer() {
        let rgba = vec![255u8; 4 * 2 * 4];
        let frame = Frame::try_new(1_250, 4, 2, rgba.clone()).expect("valid frame");
        assert_eq!(frame.timestamp_ms, 1_250);
        assert_eq!(frame.width(), 4);
        assert_eq!(frame.height(), 2);
        assert_eq!(frame.rgba(), rgba.as_slice());
        assert_eq!(frame.into_rgba(), rgba);
    }

    #[test]
    fn frame_try_new_rejects_zero_dimensions() {
        assert_eq!(
            Frame::try_new(0, 0, 10, vec![]),
            Err(CaptureError::InvalidFrame {
                width: 0,
                height: 10
            })
        );
        assert_eq!(
            Frame::try_new(0, 10, 0, vec![]),
            Err(CaptureError::InvalidFrame {
                width: 10,
                height: 0
            })
        );
    }

    #[test]
    fn frame_try_new_rejects_mismatched_buffer_length() {
        let short_buf = vec![0u8; 2 * 2 * 4 - 1];
        assert_eq!(
            Frame::try_new(42, 2, 2, short_buf),
            Err(CaptureError::InvalidFrame {
                width: 2,
                height: 2
            })
        );

        let long_buf = vec![0u8; 2 * 2 * 4 + 4];
        assert_eq!(
            Frame::try_new(42, 2, 2, long_buf),
            Err(CaptureError::InvalidFrame {
                width: 2,
                height: 2
            })
        );
    }

    #[test]
    fn frame_try_new_handles_dimension_overflow_safely() {
        assert_eq!(
            Frame::try_new(0, u32::MAX, u32::MAX, vec![]),
            Err(CaptureError::InvalidFrame {
                width: u32::MAX,
                height: u32::MAX
            })
        );
    }

    #[test]
    fn combat_action_serde_roundtrip() {
        let actions = [
            CombatAction::Swap(1),
            CombatAction::Swap(3),
            CombatAction::BasicAttack,
            CombatAction::HeavyAttack,
            CombatAction::Skill,
            CombatAction::Liberation,
            CombatAction::Echo,
            CombatAction::Dodge,
            CombatAction::Jump,
        ];

        for action in actions {
            let json = serde_json::to_string(&action).expect("serialize CombatAction");
            let decoded: CombatAction =
                serde_json::from_str(&json).expect("deserialize CombatAction");
            assert_eq!(decoded, action);
        }
    }

    #[test]
    fn input_event_serde_roundtrip() {
        let event = InputEvent {
            timestamp_ms: 42_750,
            action: CombatAction::Swap(2),
        };
        let json = serde_json::to_string(&event).expect("serialize InputEvent");
        let decoded: InputEvent = serde_json::from_str(&json).expect("deserialize InputEvent");
        assert_eq!(decoded, event);
    }
}

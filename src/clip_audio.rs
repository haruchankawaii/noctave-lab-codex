use serde::{Deserialize, Serialize};

/// Fade endpoints are in source seconds. Splitting a clip simply splices the
/// same envelope, including when the split occurs inside a fade.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClipFade {
    pub start_seconds: f64,
    pub end_seconds: f64,
}

impl ClipFade {
    pub fn new(start_seconds: f64, end_seconds: f64) -> Option<Self> {
        (start_seconds.is_finite()
            && end_seconds.is_finite()
            && start_seconds >= 0.0
            && end_seconds > start_seconds)
            .then_some(Self {
                start_seconds,
                end_seconds,
            })
    }

    fn progress(self, seconds: f64) -> f32 {
        ((seconds - self.start_seconds) / (self.end_seconds - self.start_seconds)).clamp(0.0, 1.0)
            as f32
    }

    pub fn visible_seconds(self, span: [f64; 2]) -> f64 {
        (self.end_seconds.min(span[1]) - self.start_seconds.max(span[0])).max(0.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioClipEdit {
    pub gain_db: f32,
    pub fade_in: Option<ClipFade>,
    pub fade_out: Option<ClipFade>,
}

impl AudioClipEdit {
    pub const MIN_GAIN_DB: f32 = -60.0;
    pub const MAX_GAIN_DB: f32 = 24.0;

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn validate(self) -> Result<(), String> {
        if !(Self::MIN_GAIN_DB..=Self::MAX_GAIN_DB).contains(&self.gain_db)
            || [self.fade_in, self.fade_out]
                .into_iter()
                .flatten()
                .any(|fade| ClipFade::new(fade.start_seconds, fade.end_seconds).is_none())
        {
            return Err("Invalid clip gain or fade".into());
        }
        Ok(())
    }

    pub(crate) fn gain(self) -> f32 {
        10.0_f32.powf(self.gain_db / 20.0)
    }

    pub(crate) fn envelope(self, source_seconds: f64) -> f32 {
        self.fade_in
            .map_or(1.0, |fade| fade.progress(source_seconds))
            * self
                .fade_out
                .map_or(1.0, |fade| 1.0 - fade.progress(source_seconds))
    }
}

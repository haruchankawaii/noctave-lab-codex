use crate::effects::AudioEffect;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const MIN_BEAT_STEP: f64 = 1e-5;
pub const MAX_VOLUME: f32 = 2.0;

fn default_visible() -> bool {
    true
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutomationCurve {
    #[default]
    Linear,
    Step,
}

impl AutomationCurve {
    pub fn label(self) -> &'static str {
        match self {
            Self::Linear => "Linear",
            Self::Step => "Step",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AutomationTarget {
    Volume,
    Pan,
    Send { bus: Uuid },
    FxMix { effect: Uuid },
    FxParameter { effect: Uuid, parameter: EffectParameter },
    VstParameter { effect: Uuid, parameter: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectParameter {
    SaturationDrive,
    OverdriveDrive,
    DistortionDrive,
    FuzzDrive,
    AmpGain,
    ReverbDecay,
    DelayFeedback,
}

impl EffectParameter {
    fn bounds(self) -> (f32, f32) {
        match self {
            Self::SaturationDrive | Self::OverdriveDrive => (0.0, 36.0),
            Self::DistortionDrive | Self::FuzzDrive => (0.0, 48.0),
            Self::AmpGain => (0.0, 42.0),
            Self::ReverbDecay => (0.2, 12.0),
            Self::DelayFeedback => (0.0, 0.95),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::SaturationDrive | Self::OverdriveDrive | Self::DistortionDrive | Self::FuzzDrive => "Drive",
            Self::AmpGain => "Gain",
            Self::ReverbDecay => "Decay",
            Self::DelayFeedback => "Feedback",
        }
    }
}

impl AutomationTarget {
    pub fn bounds(self) -> (f32, f32) {
        match self {
            Self::Volume | Self::Send { .. } => (0.0, MAX_VOLUME),
            Self::Pan => (-1.0, 1.0),
            Self::FxMix { .. } | Self::VstParameter { .. } => (0.0, 1.0),
            Self::FxParameter { parameter, .. } => parameter.bounds(),
        }
    }

    pub fn default_value(self) -> f32 {
        match self {
            Self::Volume | Self::Send { .. } | Self::FxMix { .. } => 1.0,
            Self::Pan | Self::VstParameter { .. } => 0.0,
            Self::FxParameter { parameter, .. } => match parameter {
                EffectParameter::SaturationDrive => 6.0,
                EffectParameter::OverdriveDrive => 12.0,
                EffectParameter::DistortionDrive | EffectParameter::FuzzDrive => 24.0,
                EffectParameter::AmpGain => 11.0,
                EffectParameter::ReverbDecay => 3.2,
                EffectParameter::DelayFeedback => 0.35,
            },
        }
    }

    pub fn clamp(self, value: f32) -> f32 {
        let (min_v, max_v) = self.bounds();
        if value.is_finite() {
            value.clamp(min_v, max_v)
        } else {
            self.default_value()
        }
    }

    pub fn normalize(self, value: f32) -> f32 {
        let (min_v, max_v) = self.bounds();
        let span = (max_v - min_v).max(1e-6);
        ((self.clamp(value) - min_v) / span).clamp(0.0, 1.0)
    }

    pub fn denormalize(self, norm: f32) -> f32 {
        let (min_v, max_v) = self.bounds();
        self.clamp(min_v + norm.clamp(0.0, 1.0) * (max_v - min_v))
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Volume => "Vol",
            Self::Pan => "Pan",
            Self::Send { .. } => "Send",
            Self::FxMix { .. } => "FX Mix",
            Self::FxParameter { parameter, .. } => parameter.label(),
            Self::VstParameter { .. } => "VST3 parameter",
        }
    }

    pub fn format_value(self, value: f32) -> String {
        let v = self.clamp(value);
        match self {
            Self::Volume | Self::Send { .. } => {
                if v <= 1e-4 {
                    "-inf dB".to_string()
                } else {
                    format!("{:+.1} dB", 20.0 * v.log10())
                }
            }
            Self::Pan => {
                if v.abs() < 0.02 {
                    "C".to_string()
                } else if v < 0.0 {
                    format!("{}L", (-v * 100.0).round() as i32)
                } else {
                    format!("{}R", (v * 100.0).round() as i32)
                }
            }
            Self::FxMix { .. } | Self::VstParameter { .. } => format!("{}%", (v * 100.0).round() as i32),
            Self::FxParameter { parameter, .. } => match parameter {
                EffectParameter::ReverbDecay => format!("{v:.2} s"),
                EffectParameter::DelayFeedback => format!("{:.0}%", v * 100.0),
                _ => format!("{v:.1} dB"),
            },
        }
    }

    pub fn effect(self) -> Option<Uuid> {
        match self {
            Self::FxMix { effect } | Self::FxParameter { effect, .. } | Self::VstParameter { effect, .. } => Some(effect),
            _ => None,
        }
    }

    pub fn base_value(self, rack: &[AudioEffect]) -> f32 {
        if let Self::FxParameter { effect, parameter } = self
            && let Some(value) = rack.iter().find(|fx| fx.id == effect)
                .and_then(|fx| fx.settings.automation_knob())
                .and_then(|(knob, base)| (knob == parameter).then_some(base))
        {
            return value;
        }
        self.default_value()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutomationPoint {
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    pub beat: f64,
    pub value: f32,
    #[serde(default)]
    pub curve: AutomationCurve,
    /// Optional SongSection link for structure-aware edits and duplication.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<Uuid>,
}

impl AutomationPoint {
    pub fn new(beat: f64, value: f32, curve: AutomationCurve, section: Option<Uuid>) -> Self {
        Self {
            id: Uuid::new_v4(),
            beat: if beat.is_finite() { beat.max(0.0) } else { 0.0 },
            value,
            curve,
            section,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AutomationLane {
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    pub target: AutomationTarget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameter_name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<AutomationPoint>,
    #[serde(default)]
    pub bypassed: bool,
    #[serde(default = "default_visible")]
    pub visible: bool,
}

impl AutomationLane {
    pub fn new(target: AutomationTarget) -> Self {
        Self {
            id: Uuid::new_v4(),
            target,
            parameter_name: None,
            points: Vec::new(),
            bypassed: false,
            visible: true,
        }
    }

    /// VST3 interpolates between points. Keep adjacent samples on both sides of
    /// an interior knot so a stepped point does not become a block-long ramp.
    pub(crate) fn processor_points(&self, beats: &[f64], mut point: impl FnMut(usize, f64)) {
        let Some(&first) = beats.first() else { return };
        point(0, f64::from(self.value_at(first, 0.0)));
        let mut emitted = 0;
        for marker in self.points.iter().skip(self.points.partition_point(|marker| marker.beat <= first)) {
            let offset = beats.partition_point(|beat| *beat < marker.beat);
            if offset == beats.len() { break; }
            for index in [offset - 1, offset] {
                if index > emitted {
                    point(index, f64::from(self.value_at(beats[index], 0.0)));
                    emitted = index;
                }
            }
        }
        let last = beats.len() - 1;
        if last > emitted {
            let value = self.value_at(beats[last], 0.0);
            if value != self.value_at(beats[emitted], 0.0) {
                point(last, f64::from(value));
            }
        }
    }

    pub fn sort_points(&mut self) {
        self.points
            .sort_by(|a, b| a.beat.total_cmp(&b.beat).then_with(|| a.id.cmp(&b.id)));
        // Keep consecutive beat positions strictly distinct so interpolation never divides by zero.
        let mut prev_beat = -1.0_f64;
        for pt in &mut self.points {
            if !pt.beat.is_finite() || pt.beat < 0.0 {
                pt.beat = 0.0;
            }
            if pt.beat <= prev_beat + MIN_BEAT_STEP {
                pt.beat = prev_beat + MIN_BEAT_STEP;
            }
            pt.value = self.target.clamp(pt.value);
            prev_beat = pt.beat;
        }
    }

    pub fn insert_or_update_point(
        &mut self,
        beat: f64,
        value: f32,
        curve: AutomationCurve,
        section: Option<Uuid>,
    ) -> Uuid {
        let clamped_beat = if beat.is_finite() { beat.max(0.0) } else { 0.0 };
        let clamped_val = self.target.clamp(value);
        if let Some(existing) = self
            .points
            .iter_mut()
            .find(|pt| (pt.beat - clamped_beat).abs() < 0.005)
        {
            existing.value = clamped_val;
            existing.curve = curve;
            existing.section = section.or(existing.section);
            let id = existing.id;
            self.sort_points();
            return id;
        }
        let point = AutomationPoint::new(clamped_beat, clamped_val, curve, section);
        let id = point.id;
        self.points.push(point);
        self.sort_points();
        id
    }

    /// Allocation-free evaluation of this automation lane at a musical beat position.
    pub fn value_at(&self, beat: f64, fallback: f32) -> f32 {
        if self.bypassed || self.points.is_empty() {
            return fallback;
        }
        let b = if beat.is_finite() { beat.max(0.0) } else { 0.0 };
        let first = &self.points[0];
        if b <= first.beat {
            return self.target.clamp(first.value);
        }
        let last = &self.points[self.points.len() - 1];
        if b >= last.beat {
            return self.target.clamp(last.value);
        }
        let idx = self.points.partition_point(|pt| pt.beat <= b);
        if idx == 0 {
            return self.target.clamp(first.value);
        }
        let p0 = &self.points[idx - 1];
        let p1 = &self.points[idx];
        match p0.curve {
            AutomationCurve::Step => self.target.clamp(p0.value),
            AutomationCurve::Linear => {
                let dt = (p1.beat - p0.beat).max(MIN_BEAT_STEP);
                let frac = ((b - p0.beat) / dt).clamp(0.0, 1.0) as f32;
                self.target.clamp(p0.value + (p1.value - p0.value) * frac)
            }
        }
    }

    pub fn validate(
        &self,
        known_buses: &[Uuid],
        known_effects: &[AudioEffect],
        known_sections: &[Uuid],
    ) -> Result<(), String> {
        match self.target {
            AutomationTarget::Volume | AutomationTarget::Pan => {}
            AutomationTarget::Send { bus } => {
                if !known_buses.contains(&bus) {
                    return Err("Automation send target bus no longer exists".into());
                }
            }
            AutomationTarget::FxMix { effect } => {
                if !known_effects.iter().any(|fx| fx.id == effect) {
                    return Err("Automation FX Mix target effect no longer exists".into());
                }
            }
            AutomationTarget::FxParameter { effect, parameter } => {
                if !known_effects.iter().any(|fx| {
                    fx.id == effect && fx.settings.automation_knob().is_some_and(|(knob, _)| knob == parameter)
                }) {
                    return Err("Automation knob target is unavailable on this effect".into());
                }
            }
            AutomationTarget::VstParameter { effect, .. } => {
                if !known_effects.iter().any(|fx| fx.id == effect && matches!(fx.settings, crate::effects::EffectSettings::Vst3 { .. })) {
                    return Err("Automation parameter target is not a VST3 insert".into());
                }
            }
        }
        let (min_v, max_v) = self.target.bounds();
        let mut previous = -1.0_f64;
        for pt in &self.points {
            if !pt.beat.is_finite() || pt.beat < 0.0 {
                return Err("Automation point beat must be finite and nonnegative".into());
            }
            if pt.beat <= previous {
                return Err("Automation points must be strictly sorted by beat".into());
            }
            if !pt.value.is_finite() || !(min_v..=max_v).contains(&pt.value) {
                return Err(format!(
                    "Automation point value for {} must be between {min_v} and {max_v}",
                    self.target.short_label()
                ));
            }
            if let Some(sec) = pt.section
                && !known_sections.contains(&sec)
            {
                return Err("Automation point section link no longer exists".into());
            }
            previous = pt.beat;
        }
        Ok(())
    }
}

pub fn validate_lanes(
    lanes: &[AutomationLane],
    known_buses: &[Uuid],
    known_effects: &[AudioEffect],
    known_sections: &[Uuid],
    ids: &mut std::collections::HashSet<Uuid>,
) -> Result<(), String> {
    let mut targets = std::collections::HashSet::new();
    for lane in lanes {
        if !ids.insert(lane.id) {
            return Err("Duplicate automation lane identifier".into());
        }
        if !targets.insert(lane.target) {
            return Err(format!(
                "Duplicate automation lane for target {}",
                lane.target.short_label()
            ));
        }
        for pt in &lane.points {
            if !ids.insert(pt.id) {
                return Err("Duplicate automation point identifier".into());
            }
        }
        lane.validate(known_buses, known_effects, known_sections)?;
    }
    Ok(())
}

/// Evaluates an optional active automation lane matching `target` without allocation.
pub fn lane_value_at(
    lanes: &[AutomationLane],
    target: AutomationTarget,
    beat: f64,
    fallback: f32,
) -> f32 {
    lanes
        .iter()
        .find(|lane| lane.target == target && !lane.bypassed && !lane.points.is_empty())
        .map_or(fallback, |lane| lane.value_at(beat, fallback))
}

/// Returns the lane matching `target`, creating and appending it if missing.
pub fn ensure_lane_mut(lanes: &mut Vec<AutomationLane>, target: AutomationTarget) -> &mut AutomationLane {
    if let Some(idx) = lanes.iter().position(|lane| lane.target == target) {
        return &mut lanes[idx];
    }
    lanes.push(AutomationLane::new(target));
    lanes.last_mut().expect("just pushed automation lane")
}

/// Structure-aware duplication: copies automation points falling within `[source_start,
/// source_start + length_beats]` into `[dest_start, dest_start + length_beats]`.
pub fn duplicate_section_lanes(
    lanes: &mut [AutomationLane],
    source_start: f64,
    length_beats: f64,
    dest_start: f64,
    dest_section: Option<Uuid>,
) {
    let source_end = source_start + length_beats;
    let dest_end = dest_start + length_beats;
    for lane in lanes {
        let copied: Vec<AutomationPoint> = lane
            .points
            .iter()
            .filter(|pt| pt.beat >= source_start - 1e-6 && pt.beat <= source_end + 1e-6)
            .map(|pt| {
                let offset = (pt.beat - source_start).clamp(0.0, length_beats);
                AutomationPoint {
                    id: Uuid::new_v4(),
                    beat: (dest_start + offset).max(0.0),
                    value: lane.target.clamp(pt.value),
                    curve: pt.curve,
                    section: dest_section.or(pt.section),
                }
            })
            .collect();
        if copied.is_empty() {
            continue;
        }
        lane.points
            .retain(|pt| pt.beat < dest_start - 1e-6 || pt.beat > dest_end + 1e-6);
        lane.points.extend(copied);
        lane.sort_points();
    }
}

/// Moves automation points linked to `section_id` when that section moves horizontally.
pub fn shift_section_points(lanes: &mut [AutomationLane], section_id: Uuid, delta_beats: f64) {
    if delta_beats.abs() < 1e-9 || !delta_beats.is_finite() {
        return;
    }
    for lane in lanes {
        let mut changed = false;
        for pt in &mut lane.points {
            if pt.section == Some(section_id) {
                pt.beat = (pt.beat + delta_beats).max(0.0);
                changed = true;
            }
        }
        if changed {
            lane.sort_points();
        }
    }
}

/// Scales automation points linked to `section_id` proportionally when section boundaries resize.
pub fn scale_section_points(
    lanes: &mut [AutomationLane],
    section_id: Uuid,
    old_start: f64,
    old_len: f64,
    new_start: f64,
    new_len: f64,
) {
    if old_len <= MIN_BEAT_STEP || new_len <= MIN_BEAT_STEP {
        return;
    }
    for lane in lanes {
        let mut changed = false;
        for pt in &mut lane.points {
            if pt.section == Some(section_id) {
                let frac = ((pt.beat - old_start) / old_len).clamp(0.0, 1.0);
                pt.beat = (new_start + frac * new_len).max(0.0);
                changed = true;
            }
        }
        if changed {
            lane.sort_points();
        }
    }
}

/// Removes stale send/effect lanes or cleared section links after structural edits.
pub fn prune_lanes(
    lanes: &mut Vec<AutomationLane>,
    known_buses: &std::collections::HashSet<Uuid>,
    known_effects: &std::collections::HashSet<Uuid>,
    known_sections: &std::collections::HashSet<Uuid>,
) {
    lanes.retain(|lane| match lane.target {
        AutomationTarget::Volume | AutomationTarget::Pan => true,
        AutomationTarget::Send { bus } => known_buses.contains(&bus),
        AutomationTarget::FxMix { effect } | AutomationTarget::FxParameter { effect, .. }
        | AutomationTarget::VstParameter { effect, .. } => known_effects.contains(&effect),
    });
    for lane in lanes {
        for pt in &mut lane.points {
            if let Some(sec) = pt.section
                && !known_sections.contains(&sec)
            {
                pt.section = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vst_processor_points_keep_step_jumps_on_the_correct_sample() {
        let mut lane = AutomationLane::new(AutomationTarget::VstParameter {
            effect: Uuid::new_v4(), parameter: 73,
        });
        lane.insert_or_update_point(0.0, 0.25, AutomationCurve::Step, None);
        lane.insert_or_update_point(1.0, 0.75, AutomationCurve::Linear, None);
        lane.insert_or_update_point(2.0, 1.0, AutomationCurve::Linear, None);
        let mut points = Vec::new();
        lane.processor_points(&[0.5, 0.75, 1.0, 1.25, 1.5], |offset, value| points.push((offset, value)));
        assert_eq!(points, [(0, 0.25), (1, 0.25), (2, 0.75), (4, 0.875)]);
    }

    #[test]
    fn linear_and_step_interpolation_clamp_edges_cleanly() {
        let mut lane = AutomationLane::new(AutomationTarget::Volume);
        assert_eq!(lane.value_at(4.0, 0.75), 0.75);

        lane.insert_or_update_point(2.0, 0.4, AutomationCurve::Linear, None);
        lane.insert_or_update_point(6.0, 1.2, AutomationCurve::Step, None);
        lane.insert_or_update_point(8.0, 0.2, AutomationCurve::Linear, None);

        assert!((lane.value_at(0.5, 1.0) - 0.4).abs() < 1e-6);
        assert!((lane.value_at(4.0, 1.0) - 0.8).abs() < 1e-6);
        assert!((lane.value_at(7.5, 1.0) - 1.2).abs() < 1e-6);
        assert!((lane.value_at(12.0, 1.0) - 0.2).abs() < 1e-6);

        lane.bypassed = true;
        assert_eq!(lane.value_at(4.0, 0.9), 0.9);
    }

    #[test]
    fn structure_aware_duplication_and_section_moves_preserve_relative_timing() {
        let sec_a = Uuid::new_v4();
        let sec_b = Uuid::new_v4();
        let mut lane = AutomationLane::new(AutomationTarget::Pan);
        lane.insert_or_update_point(4.0, -0.8, AutomationCurve::Linear, Some(sec_a));
        lane.insert_or_update_point(7.0, 0.6, AutomationCurve::Step, Some(sec_a));
        lane.insert_or_update_point(1.0, 0.0, AutomationCurve::Linear, None);

        let mut lanes = vec![lane];
        duplicate_section_lanes(&mut lanes, 4.0, 4.0, 16.0, Some(sec_b));

        assert!((lanes[0].value_at(16.0, 0.0) - (-0.8)).abs() < 1e-6);
        assert!((lanes[0].value_at(17.5, 0.0) - (-0.1)).abs() < 1e-6);
        assert!((lanes[0].value_at(19.5, 0.0) - 0.6).abs() < 1e-6);

        shift_section_points(&mut lanes, sec_b, 4.0);
        assert!(lanes[0]
            .points
            .iter()
            .any(|pt| pt.section == Some(sec_b) && (pt.beat - 20.0).abs() < 1e-6));
        // Unlinked point at beat 1.0 stays untouched.
        assert!(lanes[0]
            .points
            .iter()
            .any(|pt| pt.section.is_none() && (pt.beat - 1.0).abs() < 1e-6));
    }
}

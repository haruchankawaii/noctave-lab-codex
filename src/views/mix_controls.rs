use super::colors;
use crate::effects::EffectSettings as S;
use egui::{RichText, Ui};
use uuid::Uuid;
fn field(ui: &mut Ui, label: &str, v: &mut f32, lo: f32, hi: f32, unit: &str) -> bool {
    let mut changed = false;
    ui.vertical(|ui| {
        ui.label(RichText::new(label).size(11.).color(colors().secondary));
        changed = ui
            .add_sized(
                [78., 24.],
                egui::DragValue::new(v)
                    .speed((hi - lo) / 400.)
                    .range(lo..=hi)
                    .max_decimals(2)
                    .suffix(unit),
            )
            .changed();
    });
    changed
}
pub(super) fn dynamics(ui: &mut Ui, id: Uuid, s: &mut S) -> bool {
    let mut change = false;
    ui.push_id(id, |ui| {
        let presets = S::presets(s.kind());
        egui::ComboBox::from_id_salt("voicing")
            .width(220.)
            .selected_text(
                presets
                    .iter()
                    .find(|x| x.settings == *s)
                    .map_or("Custom", |x| x.name),
            )
            .show_ui(ui, |ui| {
                for p in presets {
                    if ui.selectable_label(*s == p.settings, p.name).clicked() {
                        *s = p.settings;
                        change = true;
                    }
                }
            });
        let db = f32::from_bits(
            crate::mix_dynamics::meter(id).swap(0, std::sync::atomic::Ordering::Relaxed),
        );
        let label = if matches!(s,S::DynamicEq{range_db,..} if *range_db>0.) {
            "Boost"
        } else {
            "Reduction"
        };
        ui.add(
            egui::ProgressBar::new((db / 18.).min(1.))
                .text(format!("{label}   {db:.1} dB"))
                .fill(colors().accent),
        );
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(65));
        egui::Grid::new("dynamics")
            .num_columns(3)
            .min_col_width(78.)
            .spacing([8., 5.])
            .show(ui, |ui| match s {
                S::DynamicEq {
                    frequency_hz,
                    q,
                    range_db,
                    threshold_db,
                    attack_ms,
                    release_ms,
                    listen,
                } => {
                    change |= field(ui, "Frequency", frequency_hz, 20., 20000., " Hz");
                    change |= field(ui, "Q", q, 0.25, 16., "");
                    change |= field(ui, "Range", range_db, -18., 9., " dB");
                    ui.end_row();
                    change |= field(ui, "Threshold", threshold_db, -72., 0., " dB");
                    change |= field(ui, "Attack", attack_ms, 0.1, 150., " ms");
                    change |= field(ui, "Release", release_ms, 5., 2000., " ms");
                    ui.end_row();
                    change |= ui
                        .toggle_value(listen, "Solo band")
                        .on_hover_text("Monitor the isolated band. Turn off before export.")
                        .changed();
                }
                S::BusCompressor {
                    ratio,
                    detector_hp,
                    makeup_db,
                    mix,
                    threshold_db,
                    attack_ms,
                    release_ms,
                    rms,
                } => {
                    change |= field(ui, "Threshold", threshold_db, -72., 0., " dB");
                    change |= field(ui, "Ratio", ratio, 1., 20., ":1");
                    change |= field(ui, "Key HP", detector_hp, 0., 500., " Hz");
                    ui.end_row();
                    change |= field(ui, "Attack", attack_ms, 0.1, 150., " ms");
                    change |= field(ui, "Release", release_ms, 5., 2000., " ms");
                    change |= field(ui, "Makeup", makeup_db, -12., 18., " dB");
                    ui.end_row();
                    let mut pct = *mix * 100.;
                    if field(ui, "Parallel", &mut pct, 0., 100., "%") {
                        *mix = pct * 0.01;
                        change = true
                    }
                    change |= ui.selectable_value(rms, true, "RMS").changed();
                    change |= ui.selectable_value(rms, false, "Peak").changed();
                }
                _ => {}
            });
    });
    change
}

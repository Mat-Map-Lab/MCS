//! Values MCS warns about in red wherever the parameter is edited (src/vehicle/paramWarnings.tsx).

use eframe::egui::{Frame, Margin, RichText, Ui};
use mcs_vehicle::modes::Firmware;

use crate::params::View;
use crate::theme;

/// FENCE_OPTIONS bit 0: no mode change after a fence breach until back inside the fence
/// (<https://ardupilot.org/plane/docs/common-geofencing-landing-page.html>). Rover ignores it.
fn danger(name: &str, value: f64, fw: Option<Firmware>) -> Option<String> {
    let bits = value as i64;
    (name == "FENCE_OPTIONS" && bits & 1 != 0 && fw != Some(Firmware::ArduRover)).then(|| {
        format!(
            "You will not have control of the aircraft after a fence breach: with this set to {bits}, every mode change is refused until the aircraft is \
             back inside the fence. Setting it to {} is strongly recommended.",
            bits & !1
        )
    })
}

/// For the vehicle's value, else for the one about to be written: it stays until the vehicle has
/// a safe one.
pub fn of(p: &View, name: &str, edited: Option<f64>) -> Option<String> {
    let has = p.list.param(name).map(|p| p.value);
    [has, edited].into_iter().flatten().find_map(|v| danger(name, v, p.firmware()))
}

pub fn ui(ui: &mut Ui, text: &str) {
    let t = theme::of(ui.ctx());
    let frame = Frame::new()
        .fill(t.danger.gamma_multiply(0.18))
        .stroke(eframe::egui::Stroke::new(1.0, t.danger))
        .corner_radius(4.0);
    frame.inner_margin(Margin::symmetric(10, 6)).show(ui, |ui| {
        ui.label(RichText::new(format!("⚠ {text}")).font(theme::bold(t.font_size)).color(t.danger_text));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fence_bit_except_on_rover() {
        let plane = danger("FENCE_OPTIONS", 3.0, Some(Firmware::ArduPlane));
        assert!(plane.is_some_and(|w| w.contains("Setting it to 2 ")));
        assert_eq!(danger("FENCE_OPTIONS", 2.0, None), None);
        assert_eq!(danger("FENCE_OPTIONS", 1.0, Some(Firmware::ArduRover)), None);
    }
}

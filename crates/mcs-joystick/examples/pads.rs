//! What MCS sees of this PC's game controllers (XInput and HID), for a few seconds: move the
//! sticks and press buttons to see them change.
//!
//!   cargo run -p mcs-joystick --example pads        (from the repository root)

use mcs_joystick::pad::{PadSource, SystemPads};

fn main() {
    let mut pads = SystemPads::default();
    let devices = pads.scan();
    if devices.is_empty() {
        println!("no game controllers");
        return;
    }
    for d in &devices {
        let axes: Vec<String> = d.axes.iter().map(|a| format!("{}{}", a.name, if a.lever { " (lever)" } else { "" })).collect();
        println!(
            "{} [{}] {:?}\n  axes: {}\n  buttons: {}",
            d.name,
            d.id,
            d.kind,
            axes.join(", "),
            d.buttons.len()
        );
    }
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(500));
        for d in &devices {
            match pads.read(&d.id) {
                Some(s) => {
                    let held: Vec<&str> = s.buttons.iter().enumerate().filter(|(_, b)| **b).map(|(i, _)| d.buttons[i].as_str()).collect();
                    println!(
                        "{}: axes {:?} held {:?}",
                        d.id,
                        s.axes.iter().map(|a| (a * 100.0).round() / 100.0).collect::<Vec<_>>(),
                        held
                    );
                }
                None => println!("{}: not heard yet", d.id),
            }
        }
    }
}

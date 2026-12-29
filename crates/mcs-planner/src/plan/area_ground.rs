//! The lowest and highest ground under one survey's area, for working out its photos. Looked up off
//! the UI thread (`home_ground`) while somebody asks; no part of the mission.

use super::*;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum AreaGround {
    #[default]
    Waiting,
    /// No terrain data there.
    Unknown,
    /// m above mean sea level.
    Between(f64, f64),
}

#[derive(Default)]
pub(super) struct AskedGround {
    area: Vec<[f64; 2]>,
    found: AreaGround,
}

impl Plan {
    /// Ask for a survey's; the answer, once there is one for the area as it is now.
    pub fn area_ground(&mut self, id: u32) -> AreaGround {
        let Some(area) = self.shown_survey(id).map(|v| &v.area).filter(|a| a.len() >= 3) else {
            return AreaGround::Unknown;
        };
        if self.asked_ground.area != *area {
            self.asked_ground = AskedGround {
                area: area.clone(),
                found: AreaGround::Waiting,
            };
        }
        self.asked_ground.found
    }

    /// Look it up again when next asked.
    pub fn forget_area_ground(&mut self) {
        self.asked_ground = AskedGround::default();
    }

    /// The area waiting for an answer.
    pub fn area_ground_asked(&self) -> Option<&[[f64; 2]]> {
        let a = &self.asked_ground;
        (a.found == AreaGround::Waiting && !a.area.is_empty()).then_some(&a.area)
    }

    pub fn set_area_ground(&mut self, area: &[[f64; 2]], found: Option<(f64, f64)>) {
        if self.asked_ground.area == area {
            self.asked_ground.found = found.map_or(AreaGround::Unknown, |(low, high)| AreaGround::Between(low, high));
        }
    }
}

//! The demo plane's parameters: some of ArduPlane's thousand.

use std::collections::BTreeMap;

use mavlink::dialects::ardupilotmega::MavParamType;
use num_traits::FromPrimitive;

/// By line: name, value, MAV_PARAM_TYPE, default.
const LIST: &str = include_str!("params.txt");

/// By name: the value, its type and the default.
pub struct Params(BTreeMap<&'static str, (f64, MavParamType, f64)>);

impl Default for Params {
    fn default() -> Self {
        Self::read(1)
    }
}

impl Params {
    /// `column`: of the values to start with, after the name.
    fn read(column: usize) -> Self {
        let one = |line: &'static str| {
            let of: Vec<&str> = line.split(' ').collect();
            let number = |i: usize| of.get(i)?.parse::<f64>().ok();
            Some((*of.first()?, (number(column)?, MavParamType::from_f64(number(2)?)?, number(3)?)))
        };
        Self(LIST.lines().filter_map(one).collect())
    }

    /// What ArduPlane starts with: a simulator whose storage was wiped.
    pub fn wiped() -> Self {
        Self::read(3)
    }

    /// 0: it has no such parameter.
    pub fn get(&self, name: &str) -> f64 {
        self.0.get(name).map_or(0.0, |p| p.0)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Its place in the list.
    pub fn index(&self, name: &str) -> Option<usize> {
        self.0.keys().position(|k| *k == name)
    }

    pub fn at(&self, index: usize) -> Option<(&'static str, f64, MavParamType)> {
        self.0.iter().nth(index).map(|(n, (v, t, _))| (*n, *v, *t))
    }

    pub fn set(&mut self, name: &str, value: f64) {
        if let Some(p) = self.0.get_mut(name) {
            p.0 = value;
        }
    }

    /// ArduPilot's packed file of them all ([`crate::params::unpack_pck`]).
    pub fn packed(&self) -> Vec<u8> {
        let count = (self.0.len() as u16).to_le_bytes();
        let mut out = [&crate::params::PCK_MAGIC_DEFAULTS.to_le_bytes()[..], &count, &count].concat();
        for (name, (value, kind, default)) in &self.0 {
            let (code, size) = match kind {
                MavParamType::MAV_PARAM_TYPE_INT8 => (1, 1),
                MavParamType::MAV_PARAM_TYPE_INT16 => (2, 2),
                MavParamType::MAV_PARAM_TYPE_INT32 => (3, 4),
                _ => (4, 4),
            };
            let bytes = |v: f64| match code {
                4 => (v as f32).to_le_bytes(),
                _ => (v as i32).to_le_bytes(),
            };
            // 1: the default follows. No name is shortened by the one before.
            out.extend([code | 1 << 4, (name.len() as u8 - 1) << 4]);
            out.extend(name.bytes());
            out.extend(bytes(*value).iter().take(size));
            out.extend(bytes(*default).iter().take(size));
        }
        out
    }
}

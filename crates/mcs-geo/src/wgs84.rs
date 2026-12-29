//! The WGS 84 ellipsoid's two defining constants (NGA.STND.0036, "World Geodetic System 1984").

/// Semi-major axis: the radius at the equator, m.
pub const A: f64 = 6_378_137.0;
/// Flattening.
pub const F: f64 = 1.0 / 298.257_223_563;

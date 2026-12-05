//! MCS plugins: programs outside MCS, in any language, that MCS starts and talks to.
//!
//! A plugin never runs inside MCS: it is its own process, started with no console window at
//! below-normal priority, tied to MCS's lifetime by a kill-on-close job object, with a time
//! limit and capped output ([`run`]). Its pages are served from its run folder by the app's
//! `mcsplugin://` protocol ([`paths::resolve`]) into a sandboxed iframe, never into MCS's own
//! page. This crate knows nothing about vehicles or maps: the app gives a plugin its inputs
//! (mission file, terrain folder) and shows its outputs.
//!
//! Phase 0 (now): one hard-wired plugin, AntennaLOS, run from a panel, to measure whether a
//! plugin's work or page slows MCS down. Manifests and discovery come next.

pub mod paths;
pub mod run;

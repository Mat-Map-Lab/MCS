//! MCS plugins: programs outside MCS, in any language, that MCS starts and talks to.
//!
//! A plugin never runs inside MCS: it is its own process, started with no console window at
//! below-normal priority, tied to MCS's lifetime by a kill-on-close job object, with a time
//! limit and capped output ([`run`]). It chooses how it is seen: a panel it describes and MCS draws
//! ([`view`]), a window of its own, or pages in the user's browser ([`pages`]). This crate knows
//! nothing about vehicles or maps: the app gives a plugin its inputs (mission file, terrain folder)
//! and shows its outputs.
//!
//! A plugin is a folder with a manifest ([`manifest`]: what to run, its inputs, its settings),
//! listed by the [`registry`] (folders the user added, and MCS's own plugins folder). A plugin can
//! also be a [`service`]: kept running, talking to MCS in JSON lines.

// In a browser std panics on the clock and has no files: this one has both.
#[cfg(target_arch = "wasm32")]
extern crate mcs_web_std as std;

pub mod manifest;
pub mod pages;
pub mod paths;
pub mod registry;
pub mod run;
pub mod service;
pub mod view;

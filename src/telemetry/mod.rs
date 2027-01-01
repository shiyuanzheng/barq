// Copyright (C) 2026 Barq Contributors
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Hardware telemetry data layer adapted from Argus (AGPL-3.0-or-later)
//! for Barq's snapshot-driven sampler architecture.

pub mod battery;
pub mod cpu;
pub mod disk;
pub mod gpu;
pub mod memory;
pub mod net;
pub mod recorder;
pub mod scale;
pub mod sensors;

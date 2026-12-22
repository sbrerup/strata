//! Can somebody walk from here to there through a project?

use strata_core::survey::{site_block, survey};
use strata_core::{Area, Pos, Result, World};

pub use strata_build::walk::{Walk as WalkRoute, WalkOptions, trace_route};

/// Walk through the design together with the surveyed site around it.
pub fn trace_project(
    w: &World,
    area: Area,
    start: Pos,
    finish: Pos,
    options: WalkOptions,
) -> Result<WalkRoute> {
    let site = survey(w)?;
    trace_route(|p| site_block(w, site.as_deref(), p), area, start, finish, options)
}

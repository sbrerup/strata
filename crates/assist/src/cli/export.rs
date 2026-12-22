//! `strata --agent export`: a build for the game, checked by reading it back before a
//! byte is written.

use super::{Options, batch, forget_session, prepare_draft, receipt, shown};
use crate::read;
use crate::session::{Session, file_name, new_output, write_new};
use serde_json::{Value, json};
use std::path::Path;
use strata_assets::Assets;
use strata_core::format::{Format, export_bytes, load_bytes};
use strata_core::intent::clear_count;
use strata_core::objects::delivery_bounds;
use strata_core::survey::SURVEY;
use strata_core::{Result, fail};
use strata_picture::Furnisher;
use strata_picture::render::export_picture;
use strata_plan::revisions::compare;

pub fn run(input: Option<&Path>, name: &str, options: &Options) -> Result<Value> {
    let format = match name {
        "bp" => Format::Axiom,
        "litematic" => Format::Litematica,
        _ => return Err(usage()),
    };
    if options.editor {
        return Err(usage());
    }
    if options.approve.is_some() && options.png.is_some() {
        fail!("Omit --png when approving an export.");
    }
    if options.approve.is_some() != options.output.is_some() {
        fail!("To export, repeat with --approve REVIEW_TOKEN and --output new.{name}.");
    }
    let new = |path: &Option<String>, extension| {
        path.as_ref().map(|path| new_output(Path::new(path), extension)).transpose()
    };
    let (output, png) = (new(&options.output, name)?, new(&options.png, "png")?);

    let assets = Assets::open();
    let (mut session, digest) = Session::load(input, assets.clone())?;
    let id = options.draft.as_ref().map(|plan| prepare_draft(&mut session, plan)).transpose()?;
    let model = session.draft.as_ref().map_or(&session.world, |d| &d.preview.model).clone();
    let area = delivery_bounds(&model);
    if !area.valid() {
        fail!("Nothing to export. Supply a build or --draft @plan.json.");
    }
    let mut answer = json!({});
    if let Some(checks) = &options.checks {
        let mut batch = batch(checks)?;
        if let Some((id, _)) = id {
            batch.insert("proposal_id".into(), id.into());
        }
        answer = session.call("batch", &batch.into())?;
        forget_session(&mut answer);
    }

    // Check the bytes that would be written, with cleared cells, contents and objects.
    let (picture, mut warnings) = export_picture(&Furnisher::new(&assets), &model, area);
    if png.is_some() && picture.is_none() {
        fail!("No visible preview. Omit --png to review the export report. {}", warnings.join(" "));
    }
    let bytes = export_bytes(&model, format, area, picture.as_ref())?;
    let opened = load_bytes(&bytes)?;
    let changes = compare(&model, &opened)?;
    if !changes.is_same_build() {
        fail!("The exported design changed on reimport. Review the project in Strata. {}", changes.summary());
    }
    let clears = clear_count(&model, area)?;
    let standalone = read::check(&opened, area, true, true)?;
    if clears > 0 {
        warnings.push(format!(
            "Placement can remove existing blocks in {clears} empty cells. Verify the origin."
        ));
    }
    let notes = [
        (
            model.extensions.contains_key(SURVEY),
            "Full design without terrain. Use the editor for site changes or installed objects.",
        ),
        (!model.parts.is_empty(), "Part links are omitted. Keep the native project for editing."),
        (
            !model.author.is_empty() || !model.description.is_empty(),
            "Project author and description are included.",
        ),
        (standalone["issues"] != 0, "Review the standalone findings before delivery."),
    ];
    warnings.extend(notes.into_iter().filter(|(applies, _)| *applies).map(|(_, text)| text.to_owned()));
    let export = json!({
        "format": name,
        "title": model.title,
        "bounds": read::bounds(area),
        "blocks": model.count,
        "clear_cells": clears,
        "objects": model.entities.len(),
        "standalone": standalone,
        "roundtrip_verified": true,
        "thumbnail": picture.is_some(),
        "warnings": warnings,
    });
    let draft = session.draft.as_ref();
    let reviewed = draft.map(|d| receipt::of_draft(digest, &session.world, &d.preview)).transpose()?;
    let token = receipt::of_export(digest, &export, reviewed.as_deref(), picture.as_ref());
    answer["export"] = export;
    if let (Some(approved), Some(output)) = (&options.approve, output) {
        if *approved != token {
            fail!("Review token mismatch. Preview this input, plan and export format again.");
        }
        write_new(&output, &bytes)?;
        answer["saved"] = true.into();
        answer["file"] = file_name(&output).into();
        return Ok(answer);
    }
    if let (Some(png), Some(picture)) = (png, &picture) {
        let Ok(bytes) = picture.png() else { fail!("Unable to encode the export preview.") };
        write_new(&png, &bytes)?;
        answer["png"] = shown(&png);
    }
    if let Some(draft) = draft {
        answer["plan"] = draft.preview.plan.to_value();
        answer["report"] = draft.preview.report.clone();
    }
    answer["review_token"] = token.into();
    Ok(answer)
}
fn usage() -> strata_core::Error {
    strata_core::Error::new(
        "Use export bp or export litematic with a file or --draft. See --agent help export.",
    )
}

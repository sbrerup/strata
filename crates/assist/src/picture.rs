//! The `render_view` tool: pictures of the project or a draft, and what is at a pixel.

use crate::Preview;
use crate::read::{bounds, flag, has, number, region_in, scope, whole};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use strata_assets::Assets;
use strata_core::{Result, World, fail};
use strata_picture::render::{Pick, View};
use strata_picture::sheet::{Sheet, cut, review_frame};
use strata_picture::{Furnisher, png};

/// Answers with `png_base64`, or with `cells` when `pixels` are given. A draft is shown
/// around its changes unless the question names a region.
pub fn view(w: &World, draft: Option<&Preview>, args: &Value, assets: &Arc<Assets>) -> Result<Value> {
    let (shown, before) = match draft {
        Some(draft) => (&draft.model, Some(w)),
        None => (w, None),
    };
    let named = has(args, "area") || has(args, "part");
    let mut area = match draft {
        Some(draft) if !named && draft.extent.valid() => draft.extent,
        _ => scope(shown, args)?,
    };
    if draft.is_some() && !named {
        area = review_frame(w, area)?;
    }
    if let Some(y) = args.get("cut_y") {
        area = cut(area, whole(y).unwrap_or(0).clamp(i32::MIN.into(), i32::MAX.into()) as i32)?;
    }
    if has(args, "quarter_turns") && has(args, "views") {
        fail!("Choose either quarter_turns or views.");
    }
    let comparing = flag(args, "compare");
    if comparing && before.is_none() {
        fail!("Supply a proposal_id to compare the original and draft.");
    }
    let views = args["views"].as_array().into_iter().flatten().map(View::from_json);
    let mut views = views.collect::<Result<Vec<_>>>()?;
    if views.is_empty() {
        views = match args.get("quarter_turns") {
            Some(turns) => vec![View::turn(whole(turns).unwrap_or(0))?],
            None => Sheet::usual_views(comparing).to_vec(),
        };
    }
    let sheet = Sheet { world: shown, before: before.filter(|_| comparing), area, views: &views };
    let (width, height) = sheet.size();
    let mut out = json!({
        "area": bounds(area),
        "views": views.iter().map(|v| v.to_json()).collect::<Value>(),
        "columns": sheet.columns(),
        "width": width,
        "height": height,
    });
    let furnisher = furnisher(assets);
    let warnings = if let Some(pixels) = args.get("pixels") {
        let (cells, warnings) = pick(&sheet, &furnisher, pixels)?;
        out["cells"] = cells;
        warnings
    } else {
        let sheet = sheet.render(&furnisher)?;
        out["png_base64"] = to_base64(&png(&sheet.picture)?).into();
        sheet.warnings
    };
    if !warnings.is_empty() {
        out["warnings"] = warnings.into();
    }
    if comparing {
        out["layout"] = "original left, draft right, one angle per row".into();
    }
    Ok(out)
}
/// The furnisher of the last picture, so that sign texts and letters are made once.
fn furnisher(assets: &Arc<Assets>) -> Arc<Furnisher> {
    static LAST: Mutex<Option<(Arc<Assets>, u64, Arc<Furnisher>)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let generation = assets.generation();
    if let Some((owner, made, furnisher)) = &*last
        && Arc::ptr_eq(owner, assets)
        && *made == generation
    {
        return furnisher.clone();
    }
    let new = Arc::new(Furnisher::new(assets));
    *last = Some((assets.clone(), generation, new.clone()));
    new
}
/// The blocks at some pixels of the whole sheet, in the order asked.
fn pick(sheet: &Sheet, f: &Furnisher, pixels: &Value) -> Result<(Value, Vec<&'static str>)> {
    let pixels = pixels.as_array().map_or(&[][..], Vec::as_slice);
    let axis = |v: &Value| whole(v).and_then(|n| u32::try_from(n).ok()).unwrap_or(u32::MAX);
    let at: Vec<[u32; 2]> = pixels.iter().map(|p| [axis(&p[0]), axis(&p[1])]).collect();
    let (picks, warnings) = sheet.pick(f, &at)?;
    let cell = |(found, pixel): (&strata_picture::sheet::SheetPick, &Value)| {
        let world = sheet.before.filter(|_| found.before).unwrap_or(sheet.world);
        let mut cell = json!({});
        match found.pick {
            Pick::Block { at, normal } => {
                let points = json!({ "points": [[at.x, at.y, at.z]] });
                cell = region_in(world, None, None, &points)?["cells"][0].take();
                let thousandths = (normal * 1000.0).round().to_array();
                cell["normal"] = thousandths.map(|n| number(f64::from(n) / 1000.0)).to_vec().into();
            }
            Pick::Detail => cell["detail"] = true.into(),
            Pick::Nothing => {}
        }
        cell["pixel"] = pixel.clone();
        cell["view"] = found.view.to_json();
        if sheet.before.is_some() {
            cell["panel"] = if found.before { "original" } else { "draft" }.into();
        }
        Ok(cell)
    };
    let cells = picks.iter().zip(pixels).map(cell).collect::<Result<Vec<_>>>()?;
    Ok((cells.into(), warnings))
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
/// How a picture travels inside an answer.
pub fn to_base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let bits = (0..3).fold(0, |bits, i| bits << 8 | u32::from(group.get(i).copied().unwrap_or(0)));
        for i in 0..4 {
            let letter = BASE64[(bits >> (18 - 6 * i) & 63) as usize];
            out.push(if i <= group.len() { letter.into() } else { '=' });
        }
    }
    out
}
/// None when the text is not what `to_base64` writes.
pub fn from_base64(text: &str) -> Option<Vec<u8>> {
    let body = text.trim_end_matches('=');
    if !text.len().is_multiple_of(4) || text.len() - body.len() > 2 {
        return None;
    }
    let (mut out, mut bits, mut have) = (Vec::with_capacity(body.len() / 4 * 3), 0u32, 0);
    for letter in body.bytes() {
        let digit = match letter {
            b'A'..=b'Z' => letter - b'A',
            b'a'..=b'z' => letter - b'a' + 26,
            b'0'..=b'9' => letter - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(digit);
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_both_ways() {
        for (plain, coded) in [
            (&b""[..], ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (b"Strata", "U3RyYXRh"),
            (&[255, 239, 190, 251], "/++++w=="),
        ] {
            assert_eq!(to_base64(plain), coded);
            assert_eq!(from_base64(coded).unwrap(), plain);
        }
        for bad in ["a b=", "Zg=", "Zg", "Z===", "Zm9v\n", "Zm9v===="] {
            assert_eq!(from_base64(bad), None, "{bad}");
        }
    }
}

//! `render_view`: sizes, layout, pixels and refusals. Pictures themselves are compared in
//! strata-picture. Pixels need the models of a Minecraft client.

use crate::*;
use std::sync::LazyLock;
use strata_assets::Assets;
use strata_assist::picture::{from_base64, to_base64, view};

fn plain() -> Arc<Assets> {
    static PLAIN: LazyLock<Arc<Assets>> = LazyLock::new(Assets::without_client);
    PLAIN.clone()
}
fn client() -> Option<Arc<Assets>> {
    static ASSETS: LazyLock<Arc<Assets>> = LazyLock::new(Assets::open);
    if !ASSETS.has_client() {
        println!("Skipped: no Minecraft client was found.");
        return None;
    }
    Some(ASSETS.clone())
}

#[test]
fn answers_match_the_old_program() {
    let Some(assets) = client() else { return };
    let recorded: Value = serde_json::from_str(include_str!("../data/pictures.json")).unwrap();
    let (before, draft) = oak_roof();
    let mut wrong = Vec::new();
    for case in recorded.as_array().unwrap() {
        let file = case["file"].as_str().unwrap();
        let mut new = match file {
            "cottage+" => view(&before, Some(&draft), &case["args"], &assets),
            _ => view(&open(file), None, &case["args"], &assets),
        }
        .unwrap();
        new.as_object_mut().unwrap().remove("png_base64");
        wrong.extend(difference(&case["result"], &new, file));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
#[test]
fn pixels_name_the_blocks_behind_them() {
    let Some(assets) = client() else { return };
    let (w, draft) = oak_roof();
    let ask = |args: Value| view(&w, Some(&draft), &args, &assets).unwrap();
    let probes = ask(json!({ "compare": true, "pixels": [[300, 116], [825, 116], [270, 500]] }));
    let field =
        |key: &str| probes["cells"].as_array().unwrap().iter().map(|c| c[key].clone()).collect::<Value>();
    assert_eq!(field("state"), json!(["spruce_stairs[facing=west]", "oak_stairs[facing=west]", "oak_slab"]));
    assert_eq!(field("view"), json!([0, 0, 2]));
    assert_eq!(field("panel"), json!(["original", "draft", "original"]));
    assert_eq!(
        (&probes["cells"][0]["at"], &probes["cells"][1]["at"]),
        (&json!([4, 7, 3]), &json!([4, 7, 3]))
    );
    let link = json!({ "part": "Roof profile", "copy_index": 2, "source_at": [4, 7, 0] });
    assert_eq!((&probes["cells"][0]["link"], &probes["cells"][1]["link"]), (&link, &link));
    let views = json!(["top", "south", "west", 1]);
    let pixels = [[262, 200], [745, 200], [262, 600], [788, 600]];
    let cut = ask(json!({ "views": views, "cut_y": 4, "pixels": pixels }));
    assert_eq!(cut["area"], json!([[0, 0, 0], [6, 4, 8]]));
    assert_eq!(cut["views"], views);
    assert_eq!((&cut["cells"][0]["at"], &cut["cells"][0]["normal"]), (&json!([3, 4, 4]), &json!([0, 1, 0])));
    assert!(at(&cut["cells"]).iter().all(|p| p.y <= 4));
    assert!(cut.get("png_base64").is_none());
}
#[test]
fn a_draft_is_shown_around_its_changes_beside_the_original() {
    let (w, draft) = oak_roof();
    let ask = |args: Value| view(&w, Some(&draft), &args, &plain()).unwrap();
    let sheet = ask(json!({ "compare": true }));
    assert_eq!(
        (&sheet["width"], &sheet["height"], &sheet["columns"]),
        (&json!(1050), &json!(800), &json!(2))
    );
    assert_eq!((&sheet["views"], &sheet["area"]), (&json!([0, 2]), &json!([[0, 0, 0], [6, 8, 8]])));
    assert_eq!(sheet["layout"], "original left, draft right, one angle per row");
    let png = from_base64(sheet["png_base64"].as_str().unwrap()).unwrap();
    let side = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
    assert_eq!((side(16), side(20)), (1050, 800));
    let one = ask(json!({}));
    assert_eq!((&one["width"], &one["height"], &one["views"]), (&json!(840), &json!(640), &json!([0])));
    assert!(one.get("layout").is_none());
    let named = ask(json!({ "part": "Roof profile", "quarter_turns": 2 }));
    assert_eq!((&named["area"], &named["views"]), (&json!([[0, 5, 0], [6, 8, 0]]), &json!([2])));
}
#[test]
fn wrong_questions_are_refused() {
    let (w, draft) = oak_roof();
    let refused = |args: Value, message: &str| {
        refuse(view(&w, Some(&draft), &args, &plain()), message);
    };
    refused(json!({ "views": [0], "quarter_turns": 0 }), "Choose either quarter_turns or views.");
    refused(json!({ "cut_y": -1 }), "cut_y must include");
    refused(json!({ "views": [true] }), "");
    refused(json!({ "views": ["outside"] }), "");
    // The fourth panel stays empty.
    refused(json!({ "views": [0, 1, 2], "pixels": [[524, 399], [525, 400]] }), "pixels[1] is outside");
    for pixel in [json!([840, 40]), json!([5, 640]), json!([2.5, 2]), json!([-1, 0]), json!([]), json!(null)]
    {
        refused(json!({ "pixels": [pixel] }), "pixels[0] is outside the rendered views");
    }
    refuse(view(&w, None, &json!({ "compare": true }), &plain()), "Supply a proposal_id to compare");
    refuse(view(&World::default(), None, &json!({}), &plain()), "");
}
#[test]
fn base64_goes_there_and_back() {
    let bytes: Vec<u8> = (0..=255).chain([0, 255, 254]).collect();
    for n in [0, 1, 2, 3, 4, 257, 258, 259] {
        assert_eq!(from_base64(&to_base64(&bytes[..n])).unwrap(), bytes[..n]);
    }
    assert_eq!(to_base64(b"Strata"), "U3RyYXRh");
    assert_eq!(to_base64(b"any!!"), "YW55ISE=");
    for bad in ["U3Ry YXRh", "U3R", "====", "U===", "U3RyYXR\n", "é===", "U=Ry"] {
        assert!(from_base64(bad).is_none(), "{bad}");
    }
}

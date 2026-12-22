//! Paths, terrain and districts built over surveys, revised and mixed with work by
//! hand, as the first Strata did it.
use crate::*;
use strata_build::{district, paths, terrain, walk::WalkOptions};
use strata_core::format::{load_bytes, project_bytes};
use strata_core::survey::survey;
use strata_core::{Result, reading_order};

fn change(w: &mut World, c: &Value) -> Result {
    let site = survey(w)?;
    let site = site.as_deref();
    if c["op"] == "path" {
        let saved = paths::saved(w)?;
        let uid = c["uid"].as_str().unwrap();
        let mut path = super::paths::recorded(c);
        path.name = c["name"].as_str().unwrap().into();
        path.joints = [0, 1].map(|end| {
            let (peer, point) = (c["joints"][end]["path"].as_str()?, int(&c["joints"][end]["point"]));
            Some(paths::Joint { path: peer.into(), point: usize::try_from(point).ok() })
        });
        path.abutments = c["abutments"].as_array().map(|a| [pos(&a[0]), pos(&a[1])]);
        path.owned = saved.get(uid).map(|p| p.owned.clone()).unwrap_or_default();
        path.uid = uid.into();
        let plan = paths::plan(w, site, &saved, &path)?;
        paths::apply(w, &plan)
    } else if c["op"] == "terrain" {
        let plan = terrain::plan(w, site, area(&c["area"]), &super::terrain::recorded(c))?;
        terrain::apply(w, &plan)
    } else {
        let mut settings = super::district::recorded(c);
        settings.landmarks = c["landmarks"].as_array().unwrap().iter().map(area).collect();
        let before = district::saved(w)?;
        let plan = district::plan(w, site, &settings, before.as_ref(), WalkOptions::default())?;
        district::apply(w, &plan)
    }
}
/// Every block, cleared cell and cell that a path or district owns.
fn listing(w: &World) -> String {
    let mut out = String::new();
    let mut blocks = Vec::new();
    w.visit(w.bounds(), |p, id| blocks.push((reading_order(p), id)));
    blocks.sort_unstable_by_key(|b| b.0);
    blocks.iter().for_each(|(p, id)| out += &format!("{p:?} {}\n", id.name()));
    let cleared = w.intent.regions.iter().flat_map(|r| r.area.cells().filter(|p| r.covers(*p)));
    let cleared: std::collections::BTreeSet<_> = cleared.map(reading_order).collect();
    cleared.iter().for_each(|p| out += &format!("clear {p:?}\n"));
    let district = district::saved(w).unwrap().map(|d| (String::new(), d.owned));
    let paths = paths::saved(w).unwrap().into_iter().map(|(uid, p)| (uid, p.owned));
    for (owner, owned) in paths.chain(district) {
        let mut cells: Vec<_> = owned.iter().map(|(p, c)| (reading_order(*p), c)).collect();
        cells.sort_unstable_by_key(|c| c.0);
        for (p, c) in cells {
            let state = |c: strata_build::managed::Cell| format!("{} {}", c.block.name(), c.clear);
            out += &format!("{owner} {p:?} {} {}\n", state(c.before), state(c.after));
        }
    }
    out
}
#[test]
fn matches_the_first_version() {
    let chains = cases(include_bytes!("../data/surveyed.json.gz"));
    assert_eq!(chains.len(), 10);
    for (i, chain) in chains.iter().enumerate() {
        let start = chain["start"].as_str().unwrap();
        let byte = |i| u8::from_str_radix(&start[i..i + 2], 16).unwrap();
        let mut w = load_bytes(&(0..start.len()).step_by(2).map(byte).collect::<Vec<_>>()).unwrap();
        for (step, c) in chain["steps"].as_array().unwrap().iter().enumerate() {
            let label = format!("chain {i}, step {step}, {}", c["op"]);
            for hand in c["hand"].as_array().unwrap() {
                let (p, name) = (pos(&hand["at"]), hand["block"].as_str());
                w.put(p, name.map_or(Id::AIR, block)).unwrap();
                if let Some(clear) = hand["clear"].as_bool() {
                    w.intent.mark(Area::at(p), clear, "Hand").unwrap();
                }
            }
            let before = listing(&w);
            let done = w.edit("Step", |w| change(w, c));
            if let Some(error) = c["error"].as_str() {
                assert_eq!(done.unwrap_err().0, error, "{label}");
                assert!(listing(&w) == before, "{label}: a refusal changes nothing");
                continue;
            }
            done.unwrap();
            let after = listing(&w);
            assert_eq!(hex(&after), c["sha256"].as_str().unwrap(), "{label}");
            if !w.history.is_empty() {
                w.undo();
                assert!(listing(&w) == before, "{label}: undo");
                w.redo();
                assert!(listing(&w) == after, "{label}: redo");
            }
            w = load_bytes(&project_bytes(&w).unwrap()).unwrap();
        }
    }
}

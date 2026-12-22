//! Merging drafts and sharing them through a folder.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};
use strata_core::format::{load_bytes, load_file, project_bytes, write_file};
use strata_core::objects::delivery_bounds;
use strata_core::{Area, Id, Part, Pos, Tag, World, block};
use strata_plan::revisions::{
    SavedView, approved_design, approved_id, checkpoint, pin, pins, revision_design,
};
use strata_plan::team::*;

const GATE: Pos = Pos::new(0, 1, 0);
const WEST: Pos = Pos::new(-5, 1, 0);
const EAST: Pos = Pos::new(5, 1, 0);

fn view() -> SavedView {
    SavedView {
        target: [0.0; 3],
        yaw: 0.0,
        pitch: 0.5,
        distance: 20.0,
        ortho: false,
        clip: false,
        shadows: true,
        grid: true,
        terrain: true,
        night: false,
        plane: Pos::ZERO,
        axis: 1,
        palette: vec![block("stone"); 9],
        slot: 0,
        selection: None,
        client: None,
    }
}
fn approve(w: &mut World, name: &str) -> String {
    w.edit("Approve revision", |w| checkpoint(w, name, true, &view())).unwrap()
}
fn put(w: &mut World, p: Pos, name: &str) {
    w.put(p, block(name)).unwrap();
}
fn again(w: &World) -> World {
    load_bytes(&project_bytes(w).unwrap()).unwrap()
}
fn castle() -> World {
    let mut w = World::default();
    for p in Area::new(Pos::new(-9, 0, -1), Pos::new(9, 0, 1)).cells() {
        put(&mut w, p, "stone");
    }
    put(&mut w, GATE, "oak_planks");
    w.parts_mut().push(Part::new("Gatehouse", Area::new(Pos::new(-1, 0, -1), Pos::new(1, 4, 1))));
    approve(&mut w, "Castle");
    w
}
/// A folder that goes away with the test.
struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("strata-team-{}", strata_core::parts::new_uid()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn peers(news: Option<News>) -> (PeerView, bool) {
    match news {
        Some(News::Peers(view, toast)) => (view, toast),
        other => panic!("{other:?}"),
    }
}

#[test]
fn two_wings_of_a_castle() {
    let shared = Folder::new();
    let mut local = castle();
    let base = approved_id(&local).unwrap().to_owned();
    let mut peer = again(&local);
    let mut session = Session::new(&local, &shared.0, "  west wing! ").unwrap();
    let name = session.file().file_name().unwrap().to_str().unwrap().to_owned();
    assert!(name.starts_with("west-wing--") && name.ends_with(".draft.strata"), "{name}");
    assert_eq!(name.len(), "west-wing-".len() + 1 + 10 + ".draft.strata".len());
    assert_eq!(
        peers(session.tick(local.revision, &local)),
        (PeerView { revision: local.revision, ..PeerView::default() }, false)
    );
    local
        .edit("West wing", |w| {
            put(w, WEST, "stone_bricks");
            put(w, GATE, "spruce_planks");
            pin(w, Some(Area::at(GATE)), "Deepen the arch")
        })
        .unwrap();
    {
        // Windows cannot replace a draft while a peer reads it.
        let _reader = File::open(session.file()).unwrap();
        assert!(!matches!(session.tick(local.revision, &local), Some(News::Ended(_))));
    }
    session.tick(local.revision, &local);
    let branch = load_file(session.file()).unwrap().world;
    assert_eq!(branch.get(WEST), local.get(WEST));
    assert_eq!(session.tick(local.revision, &local), None, "nothing is new");

    put(&mut peer, EAST, "bricks");
    put(&mut peer, GATE, "dark_oak_planks");
    peer.intent.mark(Area::new(Pos::new(6, 1, 0), Pos::new(6, 2, 0)), true, "").unwrap();
    pin(&mut peer, Some(Area::at(EAST)), "East wing complete").unwrap();
    let path = shared.0.join("east.draft.strata");
    write_file(&peer, &path, delivery_bounds(&peer), None).unwrap();
    let (seen, toast) = peers(session.tick(local.revision, &local));
    assert!(toast && seen.clashes == [GATE] && seen.changed.contains(&EAST) && seen.peers.len() == 1);
    assert_eq!((seen.peers[0].label(), seen.revision), ("east.draft.strata".into(), local.revision));

    let mut review = DraftReview::new(&local, Arc::new(peer.snapshot())).unwrap();
    assert_eq!((review.rows.len(), review.rows[0].at, local.get(EAST)), (1, Some(GATE), Id::AIR));
    assert_eq!(review.rows[0].key, "block/0  1  0");
    assert!(review.heading().starts_with("1 unresolved conflict    ·    1 added   ·   0 changed"));
    assert_eq!(review.merge(&view()).unwrap_err().0, "Resolve all conflicts before merging.");
    review.choose([0], Some(false)).unwrap();
    assert!(review.plan.ready() && review.plan.result.get(GATE) == local.get(GATE));
    assert_eq!(review.plan.result.get(EAST), peer.get(EAST));
    review.choose([0], None).unwrap();
    assert!(!review.plan.ready());
    review.choose([0], Some(true)).unwrap();
    assert_eq!(review.incoming_line(GATE), "0, 1, 0    minecraft:spruce_planks → minecraft:dark_oak_planks");
    assert_eq!(review.incoming_line(Pos::new(6, 2, 0)), "6, 2, 0    Leave untouched → Clear");
    let merge = review.merge(&view()).unwrap();
    let mut moved_on = local.clone();
    moved_on.edit("Edit", |w| w.put(Pos::ZERO, Id::AIR)).unwrap();
    let error = moved_on.edit(Merge::EDIT, |w| merge.clone().apply(w)).unwrap_err().0;
    assert_eq!(error, "The draft changed. Compare the drafts again before merging.");
    local.edit(Merge::EDIT, |w| merge.apply(w)).unwrap();
    assert_eq!(local.get(GATE), peer.get(GATE));
    assert_eq!((local.get(WEST), local.get(EAST)), (branch.get(WEST), peer.get(EAST)));
    assert!(pins(&local).len() == 2 && local.intent.clears(Pos::new(6, 2, 0)));
    assert_eq!(approved_id(&local), Some(&*base));
    assert!(approved_design(&local).unwrap().unwrap().get(EAST).is_air(), "an approval never changes");
    assert_eq!(local.undo().as_deref(), Some("Merge peer draft"));
    assert_eq!((local.get(EAST), local.get(GATE)), (Id::AIR, branch.get(GATE)));
    local.redo();

    approve(&mut local, "Combined castle");
    let ended = News::Ended("Approval changed    ·    Rejoin to share the new revision".into());
    assert_eq!(session.tick(local.revision, &local), Some(ended));
    let reopened = again(&local);
    let approved = approved_design(&reopened).unwrap().unwrap();
    assert_eq!(
        [WEST, EAST, GATE].map(|p| approved.get(p)),
        [branch.get(WEST), peer.get(EAST), peer.get(GATE)]
    );
    assert_eq!(pins(&approved).len(), 2);
    assert!(load_file(&path).unwrap().world.get(WEST).is_air(), "the peer's branch is their own");
    assert!(revision_design(&reopened, &base).unwrap().unwrap().get(EAST).is_air());
    let error = merge_drafts(&local, &peer, &Choices::new()).unwrap_err().0;
    assert!(error.starts_with("Both drafts need the same approved checkpoint."));
}

#[test]
fn a_folder_that_went_away() {
    let shared = Folder::new();
    let mut w = castle();
    let mut session = Session::new(&w, &shared.0, "west").unwrap();
    peers(session.tick(w.revision, &w));
    fs::remove_dir_all(&shared.0).unwrap();
    w.edit("Edit", |w| w.put(Pos::new(0, 5, 0), block("stone"))).unwrap();
    for _ in 0..4 {
        assert_eq!(session.tick(w.revision, &w), None);
    }
    let Some(News::Ended(text)) = session.tick(w.revision, &w) else { panic!() };
    assert!(text.starts_with("Sharing stopped    ·    "), "{text}");

    assert_eq!(Session::new(&w, &shared.0, "west").err().unwrap().0, "Select a shared project folder.");
    fs::create_dir(&shared.0).unwrap();
    for name in ["", "  ", "!?", "é"] {
        let error = Session::new(&w, &shared.0, name).err().unwrap().0;
        assert_eq!(error, "Name the branch or component using letters or numbers.");
    }
    let error = Session::new(&World::default(), &shared.0, "west").err().unwrap().0;
    assert_eq!(error, "Approve a common revision before sharing.");
}

#[test]
fn a_damaged_peer_is_named() {
    let shared = Folder::new();
    let mut w = castle();
    let mut good = again(&w);
    put(&mut good, EAST, "bricks");
    write_file(&good, &shared.0.join("Good.DRAFT.strata"), Area::EMPTY, None).unwrap();
    fs::write(shared.0.join("bad.draft.strata"), b"half a file").unwrap();
    fs::write(shared.0.join("notes.strata"), b"not a draft").unwrap();
    fs::create_dir(shared.0.join("folder.draft.strata")).unwrap();
    let mut other = World::default();
    approve(&mut other, "Another project");
    write_file(&other, &shared.0.join("other.draft.strata"), Area::EMPTY, None).unwrap();
    let mut session = Session::new(&w, &shared.0, "west").unwrap();
    let (first, toast) = peers(session.tick(1, &w));
    assert!(toast && first.changed == [EAST] && first.peers.iter().all(|p| p.problem.is_empty()));
    let mut named = None;
    for i in 2..12 {
        if let Some(news) = session.tick(1, &w) {
            assert!(named.is_none() && i == 5, "reported once");
            named = Some(peers(Some(news)));
        }
    }
    let (view, toast) = named.unwrap();
    assert!(!toast && view.changed == [EAST] && view.peers.len() == 3);
    assert!(view.peers.iter().any(|p| p.label().starts_with("bad.draft.strata    ·    ")));
    // A fixed file is read again, and one that leaves disappears.
    fs::copy(shared.0.join("Good.DRAFT.strata"), shared.0.join("bad.draft.strata")).unwrap();
    let (view, _) = peers(session.tick(1, &w));
    assert!(view.changed == [EAST, EAST] && view.peers.iter().all(|p| p.problem.is_empty()));
    fs::remove_file(shared.0.join("Good.DRAFT.strata")).unwrap();
    assert_eq!(peers(session.tick(1, &w)).0.peers.len(), 2);
    // Our own edits do not announce the same changes again.
    w.edit("Edit", |w| w.put(Pos::new(0, 5, 0), block("stone"))).unwrap();
    let (view, toast) = peers(session.tick(2, &w));
    assert!(!toast && view.changed == [EAST] && view.revision == 2);
}

fn wait(share: &mut Sharing, bell: &std::sync::mpsc::Receiver<()>, what: &str) -> News {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(news) = share.news().pop() {
            return news;
        }
        match bell.recv_timeout(end.saturating_duration_since(Instant::now())) {
            Ok(()) => {}
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => panic!("no news: {what}"),
        }
    }
}
#[test]
fn sharing_in_the_background() {
    let shared = Folder::new();
    let mut w = castle();
    let (ring, bell) = channel();
    let mut share = Sharing::start(&w, &shared.0, "west", move || ring.send(()).unwrap_or_default()).unwrap();
    assert!(matches!(wait(&mut share, &bell, "start"), News::Peers(v, false) if v.peers.is_empty()));
    assert!(share.file.exists());
    let mut peer = again(&w);
    put(&mut peer, EAST, "bricks");
    write_file(&peer, &shared.0.join("east.draft.strata"), Area::EMPTY, None).unwrap();
    w.edit("West", |w| w.put(WEST, block("glass"))).unwrap();
    w.begin("Not finished");
    share.update(&w);
    w.cancel();
    share.update(&w);
    let News::Peers(view, true) = wait(&mut share, &bell, "peer") else { panic!() };
    assert_eq!((view.changed, view.revision), (vec![EAST], w.revision));
    assert_eq!(load_file(&share.file).unwrap().world.get(WEST), block("glass"));
    approve(&mut w, "Next");
    share.update(&w);
    assert!(matches!(wait(&mut share, &bell, "approval"), News::Ended(_)));
    let file = share.file.clone();
    let now = Instant::now();
    share.finish();
    assert!(now.elapsed() < Duration::from_secs(1) && file.exists(), "the last file stays");
}
#[test]
fn the_last_edit_before_closing_is_shared() {
    let shared = Folder::new();
    let mut w = castle();
    let (ring, bell) = channel();
    let mut share = Sharing::start(&w, &shared.0, "west", move || ring.send(()).unwrap_or_default()).unwrap();
    wait(&mut share, &bell, "start");
    w.edit("West", |w| w.put(WEST, block("glass"))).unwrap();
    share.update(&w);
    let file = share.file.clone();
    share.finish();
    assert_eq!(load_file(&file).unwrap().world.get(WEST), block("glass"));
}

/// Two programs write and read the same folder as fast as they can.
#[test]
fn two_programs_at_once() {
    let Ok(folder) = std::env::var("STRATA_TEAM_TEST") else {
        let shared = Folder::new();
        let w = castle();
        let start = shared.0.join("start.strata");
        write_file(&w, &start, Area::EMPTY, None).unwrap();
        let run = |name: &str| {
            std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "two_programs_at_once", "--nocapture"])
                .env("STRATA_TEAM_TEST", &shared.0)
                .env("STRATA_TEAM_NAME", name)
                .spawn()
                .unwrap()
        };
        let mut both = [run("east"), run("west")];
        assert!(both.iter_mut().all(|c| c.wait().unwrap().success()));
        return;
    };
    let (folder, name) = (Path::new(&folder), std::env::var("STRATA_TEAM_NAME").unwrap());
    let mut w = load_file(&folder.join("start.strata")).unwrap().world;
    let (own, other) = if name == "east" { (EAST, WEST) } else { (WEST, EAST) };
    let mut session = Session::new(&w, folder, &name).unwrap();
    let mut seen = 0;
    let end = Instant::now() + Duration::from_secs(3);
    for i in 0.. {
        if i < 40 {
            w.edit("Edit", |w| w.put(own + Pos::Y * (i % 4), block(["stone", "bricks"][i as usize / 4 % 2])))
                .unwrap();
        }
        match session.tick(w.revision, &w) {
            Some(News::Peers(view, _)) => {
                assert!(view.peers.iter().all(|p| p.problem.is_empty()), "{view:?}");
                seen += usize::from(view.changed.contains(&other));
            }
            Some(News::Ended(text)) => panic!("{name}: {text}"),
            None => {}
        }
        if i >= 40 && seen > 0 && Instant::now() > end - Duration::from_secs(1) {
            break;
        }
        assert!(Instant::now() < end + Duration::from_secs(5), "{name} never saw the other");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn regions_parts_and_settings() {
    let mut base = castle();
    let sky = |x: i32| Area::new(Pos::new(x, 9, 0), Pos::new(x + 2, 9, 0));
    base.intent.mark(sky(-9), true, "Sky").unwrap();
    base.extensions_mut().insert("UnitPrices".into(), Tag::map([("minecraft:stone", Tag::Double(2.0))]));
    approve(&mut base, "Second");
    let (mut ours, mut theirs) = (again(&base), again(&base));
    // Nothing of ours: the peer's regions with their names. Something of ours: only the cells.
    theirs.intent.mark(sky(0), true, "Court").unwrap();
    let plan = merge_drafts(&ours, &theirs, &Choices::new()).unwrap();
    assert!(plan.ready() && plan.result.intent == theirs.intent && plan.incoming == 3);
    ours.intent.mark(sky(5), true, "Hall").unwrap();
    let plan = merge_drafts(&ours, &theirs, &Choices::new()).unwrap();
    let names: Vec<_> = plan.result.intent.regions.iter().map(|r| (&*r.name, r.area)).collect();
    assert_eq!(names, [("Sky", sky(-9)), ("Hall", sky(5)), ("", sky(0))]);

    ours.parts_mut()[0].name = "Gate".into();
    theirs.parts_mut().clear();
    theirs.parts_mut().push(Part::new("East tower", Area::at(EAST)));
    theirs.extensions_mut().remove("UnitPrices");
    let plan = merge_drafts(&ours, &theirs, &Choices::new()).unwrap();
    let uid = &ours.parts[0].uid;
    assert_eq!(plan.conflicts.len(), 1);
    assert_eq!(plan.conflicts[0].key, format!("Part/{uid}"));
    assert_eq!((&*plan.conflicts[0].ours, &*plan.conflicts[0].theirs), ("Local version", "Removed"));
    assert!(!plan.result.extensions.contains_key("UnitPrices") && plan.result.parts.len() == 2);
    let choices = Choices::from([(format!("Part/{uid}"), true)]);
    let plan = merge_drafts(&ours, &theirs, &choices).unwrap();
    assert!(plan.ready() && plan.result.parts.len() == 1);

    // Two parts of one name fit in neither draft, so the result cannot be merged.
    let mut clash = again(&base);
    clash.parts_mut().push(Part::new("Keep", Area::at(WEST)));
    ours = again(&base);
    ours.parts_mut().push(Part::new("Keep", Area::at(EAST)));
    let plan = merge_drafts(&ours, &clash, &Choices::new()).unwrap();
    let shown = plan.problem.clone().unwrap().message;
    assert!(!plan.ready() && plan.conflicts.is_empty() && !shown.is_empty());
    let review = DraftReview::new(&ours, Arc::new(clash)).unwrap();
    assert_eq!(review.heading(), shown);
    assert_eq!(review.merge(&view()).unwrap_err().0, shown);

    let mut twice = again(&base);
    let stand = Tag::map([("id", "minecraft:armor_stand".into()), ("UUID", Tag::Ints(vec![1, 2, 3, 4]))]);
    twice.entities_mut().extend([stand.clone(), stand]);
    let error = merge_drafts(&base, &twice, &Choices::new()).unwrap_err().0;
    assert_eq!(error, "An entity UUID occurs more than once. Resolve the duplicate first.");
}

/// Both sides cleared scattered cells, and the peer builds again in a cleared box.
#[test]
fn cleared_cells_of_both_sides() {
    let mut w = castle();
    let hole = Area::new(Pos::new(40, 0, 0), Pos::new(49, 1, 9));
    w.edit("Clear", |w| w.intent.mark(hole, true, "Hole")).unwrap();
    approve(&mut w, "Castle");
    let (mut ours, mut theirs) = (w.snapshot(), again(&w));
    let dots = |by: i32| (0..200).map(move |i| Pos::new(60 + i % 20 * 2 + by, i / 100, i / 20 % 5 * 2));
    let clear = |w: &mut World, by| dots(by).try_for_each(|p| w.intent.mark(Area::at(p), true, ""));
    ours.edit("Clear", |w| clear(w, 0)).unwrap();
    theirs.edit("Clear", |w| clear(w, 1)).unwrap();
    let left = Area::new(Pos::new(42, 0, 2), Pos::new(44, 0, 3));
    theirs.edit("Keep", |w| w.intent.mark(left, false, "")).unwrap();
    let merged = merge_drafts(&ours, &theirs, &Choices::default()).unwrap();
    assert!(merged.conflicts.is_empty() && merged.incoming == 206, "{}", merged.incoming);
    let out = &merged.result.intent;
    assert!(out.regions.len() < ours.intent.regions.len() + 12, "{}", out.regions.len());
    for p in hole.cells().chain(dots(0)).chain(dots(1)).chain([Pos::new(60, 5, 0), Pos::new(61, 0, 1)]) {
        let wanted = !left.has(p) && (hole.has(p) || dots(0).chain(dots(1)).any(|d| d == p));
        assert_eq!(out.clears(p), wanted, "{p:?}");
    }
}
#[test]
fn chest_contents_travel_with_the_block() {
    let mut base = World::default();
    let data = |n: i32| Some(Arc::new(Tag::map([("Lock", n.into())])));
    base.put_with(GATE, block("chest"), data(1)).unwrap();
    base.put_with(EAST, block("chest"), data(1)).unwrap();
    approve(&mut base, "Chests");
    let mut theirs = again(&base);
    theirs.put_with(GATE, block("chest"), data(2)).unwrap();
    theirs.put(EAST, Id::AIR).unwrap();
    theirs.put(EAST, block("chest")).unwrap();
    let plan = merge_drafts(&base, &theirs, &Choices::new()).unwrap();
    assert_eq!((plan.incoming, plan.result.tile(GATE)), (2, theirs.tile(GATE)));
    assert_eq!(plan.result.tile(EAST), None, "an emptied chest arrives empty");
}

#[test]
fn a_component_library() {
    let library = Folder::new();
    let w = castle();
    let gatehouse = w.parts[0].source;
    let (path, ask) = component_path(&library.0.join("Main gate v1.2"));
    assert!(path.ends_with("Main gate v1.2.strata") && !ask);
    save_component(&w, gatehouse, &path).unwrap();
    assert_eq!(component_path(&library.0.join("Main gate v1.2")), (path.clone(), true));
    assert_eq!(component_path(&path), (path.clone(), false), "the file dialog has asked");
    let kit = load_file(&path).unwrap().world;
    assert_eq!((&*kit.title, kit.count, kit.parts.len()), ("Main gate v1.2", 10, 1));
    assert_eq!((&*kit.parts[0].name, kit.parts[0].source.lo), ("Gatehouse", Pos::ZERO));
    let wing = component(&w, Area::new(Pos::new(5, 0, -1), Pos::new(9, 0, 1)), "Wing").unwrap();
    assert_eq!((&*wing.parts[0].name, wing.parts[0].source.size()), ("Wing", Pos::new(5, 1, 3)));
    assert!(component(&w, Area::EMPTY, "Nothing").is_err());
}

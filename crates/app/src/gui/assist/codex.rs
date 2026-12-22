//! Plans from the user's own Codex. Strata shows what a request contains before anything is
//! sent, and a small window waits for the answer.

use super::found::Found;
use super::review::{self, Inbox, News};
use super::{Source, problem, reading, say, says};
use crate::gui::controls::{check_with, heading, muted, tiny};
use crate::gui::dialog::{Dialog, Footer, Pressed};
use crate::gui::editor::Editor;
use crate::gui::theme;
use crate::gui::widgets::{Button, HEIGHT, Kind, Name};
use egui::{ColorImage, CornerRadius, Pos2, Rect, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2};
use serde_json::Value;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use strata_assets::Assets;
use strata_assist::Plan;
use strata_assist::codex::{Brief, Codex, Notice, Request, reference};
use strata_core::format::Picture;
use strata_core::{Error, Result, fail};
use strata_picture::Furnisher;
use strata_picture::render::{View, render};

const SHARE: &str = "assistShare";
const PENDING: &str = "assistPending";
const CANCELLED: &str = "Codex request cancelled.";
const NOT_CONNECTED: &str = "Connect Codex from Assist before requesting a refinement.";

/// What Strata needs from Codex. Tests bring their own.
pub trait Client {
    fn sign_in(&self);
    fn ask(&self, request: Request);
    fn cancel(&self);
    fn browser_failed(&self);
    fn sign_out(&self);
    /// The address and workspace of the account.
    fn details(&self) -> String;
    /// Show the page where the user signs in. False when that is impossible.
    fn browse(&self, page: &str) -> bool;
}
impl Client for Codex {
    fn sign_in(&self) {
        Self::sign_in(self);
    }
    fn ask(&self, request: Request) {
        Self::ask(self, request);
    }
    fn cancel(&self) {
        Self::cancel(self);
    }
    fn browser_failed(&self) {
        Self::browser_failed(self);
    }
    fn sign_out(&self) {
        Self::sign_out(self);
    }
    fn details(&self) -> String {
        self.account().map_or(String::new(), |a| a.details())
    }
    /// The library has checked that this is the sign-in page of OpenAI.
    fn browse(&self, page: &str) -> bool {
        let (program, first) = if cfg!(windows) {
            ("rundll32.exe", Some("url.dll,FileProtocolHandler"))
        } else if cfg!(target_os = "macos") {
            ("open", None)
        } else {
            ("xdg-open", None)
        };
        std::process::Command::new(program).args(first).arg(page).spawn().is_ok()
    }
}
/// Hands over what Codex tells, from any thread.
pub type Tell = Arc<dyn Fn(Notice) + Send + Sync>;
type Start = Box<dyn Fn(Tell) -> Box<dyn Client>>;
type Done = Box<dyn FnOnce(&mut Editor, Result<Vec<Plan>>)>;

struct Waiting {
    connecting: bool,
    status: String,
    done: Done,
}
#[derive(Default)]
pub struct State {
    start: Option<Start>,
    client: Option<Box<dyn Client>>,
    inbox: Option<Receiver<Notice>>,
    /// "ChatGPT Plus", and whose it is.
    pub account: Option<(String, String)>,
    waiting: Option<Waiting>,
    /// Results still to come for what the user cancelled.
    stale: usize,
}
impl super::State {
    /// Use another Codex than the one that is installed.
    pub fn use_codex(&mut self, start: impl Fn(Tell) -> Box<dyn Client> + 'static) {
        self.codex = State { start: Some(Box::new(start)), ..State::default() };
    }
}
fn client(ed: &mut Editor) -> &dyn Client {
    let state = &mut ed.assist.codex;
    let wake = ed.workers.wake.clone();
    &**state.client.get_or_insert_with(|| {
        let (send, inbox) = channel();
        state.inbox = Some(inbox);
        let tell = move |notice| {
            let _ = send.send(notice);
            wake();
        };
        match &state.start {
            Some(start) => start(Arc::new(tell)),
            None => Box::new(Codex::start(tell)),
        }
    })
}
fn wait(ed: &mut Editor, connecting: bool, done: Done) {
    let status = if connecting { "Connecting to Codex…" } else { "Waiting for Codex…" }.to_owned();
    ed.assist.codex.waiting = Some(Waiting { connecting, status, done });
    ed.show_dialog(Pending);
}

pub fn connect(ed: &mut Editor) {
    client(ed).sign_in();
    wait(
        ed,
        true,
        Box::new(|ed, result| match result {
            Ok(_) => ed.assist.panel.focus = true,
            Err(e) => problem(ed, e.0),
        }),
    );
}
pub fn disconnect(ed: &mut Editor) {
    client(ed).sign_out();
    ed.assist.codex.account = None;
    ed.assist.panel.status = None;
}
/// The project that the answer was for is gone.
pub fn give_up(ed: &mut Editor) {
    let state = &mut ed.assist.codex;
    if state.waiting.take().is_some() {
        state.stale += 1;
        if let Some(client) = &state.client {
            client.cancel();
        }
    }
}
pub fn tick(ed: &mut Editor) {
    let notices: Vec<_> = ed.assist.codex.inbox.iter().flat_map(Receiver::try_iter).collect();
    for notice in notices {
        let state = &mut ed.assist.codex;
        let connecting = state.waiting.as_ref().is_some_and(|w| w.connecting);
        match notice {
            Notice::Status(text) => {
                if let Some(waiting) = &mut state.waiting {
                    waiting.status = text;
                }
            }
            Notice::SignIn { url } => {
                if let (true, Some(client)) = (connecting, &state.client)
                    && !client.browse(&url)
                {
                    client.browser_failed();
                }
            }
            Notice::Account { name, .. } if name.is_empty() => state.account = None,
            Notice::Account { name, .. } => {
                let details = state.client.as_ref().map_or(String::new(), |c| c.details());
                state.account = Some((name, details));
                if connecting {
                    finish(ed, Ok(vec![]));
                } else {
                    state.stale = state.stale.saturating_sub(1);
                }
            }
            Notice::Plans(plans) => finish(ed, Ok(plans)),
            Notice::Failed(text) => finish(ed, Err(Error(text))),
        }
    }
}
fn finish(ed: &mut Editor, result: Result<Vec<Plan>>) {
    let state = &mut ed.assist.codex;
    if state.stale > 0 {
        state.stale -= 1;
    } else if let Some(waiting) = state.waiting.take() {
        (waiting.done)(ed, result);
    }
}

/// Ask for plans from the prompt of the panel, once the user has seen what that sends.
pub fn ask(ed: &mut Editor, prompt: String) {
    let reference = ed.assist.panel.reference.as_ref();
    let palette = reference.map_or(vec![], |r| r.palette.clone());
    let request = Request {
        world: review::copy(&ed.world),
        prompt: prompt.clone(),
        image: reference.map(|r| r.image.clone()),
        palette: palette.clone(),
        ..Request::default()
    };
    let project = ed.projects;
    let done = move |ed: &mut Editor, plans: Result<Vec<Plan>>| match plans {
        _ if ed.projects != project => {}
        Ok(plans) => review::open(ed, Source::Codex, prompt, plans, palette),
        Err(e) if e.0 == CANCELLED => say(ed, &e.0),
        Err(e) => problem(ed, e.0),
    };
    share(ed, move || Ok(request), Box::new(done));
}

/// What the user wants to change about a proposal.
pub struct Refinement {
    pub prompt: String,
    pub plan: Plan,
    pub report: Value,
    pub palette: Vec<String>,
    /// Also show Codex what it proposed.
    pub angles: Option<Arc<Found>>,
}
pub fn refine(ed: &mut Editor, wish: Refinement, inbox: Inbox) {
    let done = {
        let (inbox, prompt) = (inbox.clone(), wish.prompt.clone());
        move |_: &mut Editor, plans: Result<Vec<Plan>>| {
            inbox.replace(Some(match plans {
                Ok(plans) => News::Plans(prompt, plans),
                Err(e) => News::Problem(e.0),
            }));
        }
    };
    if ed.assist.codex.account.is_none() {
        inbox.replace(Some(News::Problem(NOT_CONNECTED.into())));
        return;
    }
    let (world, assets) = (review::copy(&ed.world), ed.assets.clone());
    let prepare = move || {
        let image = wish.angles.map(|found| angles(&found, &assets)).transpose()?;
        let about = "Two opposing views of the proposed design. Review geometry and the check report before \
                     revising.";
        Ok(Request {
            world,
            prompt: wish.prompt,
            current: Some(wish.plan),
            report: Some(wish.report),
            image_about: image.is_some().then(|| about.to_owned()),
            image,
            palette: wish.palette,
            tools: false,
        })
    };
    share(ed, prepare, Box::new(done));
}
/// The proposal from two opposite corners, beside each other.
fn angles(found: &Found, assets: &Arc<Assets>) -> Result<Vec<u8>> {
    let f = Furnisher::new(assets);
    let (width, height) = (512, 390);
    let row = width as usize * 4;
    let mut pair = Picture { width: width * 2, height, rgba: vec![255; row * 2 * height as usize] };
    for (i, turn) in [1, 3].into_iter().enumerate() {
        let drawn = render(&f, &found.preview.model, found.frame, View::turn(turn)?, (width, height))?;
        let rows = drawn.picture.rgba.chunks_exact(row);
        for (to, from) in pair.rgba.chunks_exact_mut(row * 2).zip(rows) {
            to[i * row..][..row].copy_from_slice(from);
        }
    }
    reference::flat(pair).png()
}

/// Show what leaves this computer, and send it if the user agrees.
fn share(ed: &mut Editor, prepare: impl FnOnce() -> Result<Request> + Send + 'static, done: Done) {
    let project = ed.projects;
    let work = move || {
        let request = prepare()?;
        let brief = Brief::new(&request)?;
        let picture = match &brief.picture {
            Some(png) => Some(super::cards::image(&reference::open(png)?)),
            None => None,
        };
        let full = serde_json::to_string_pretty(&brief.text).unwrap_or_default();
        if full.is_empty() {
            fail!("The design brief is too large to send. Select a smaller area.")
        }
        Ok((request, brief.summary(), full, picture))
    };
    ed.later(work, move |ed, result| {
        if ed.projects != project {
            return;
        }
        match result {
            Ok((request, summary, full, picture)) => ed.show_dialog(Share {
                request: Some(request),
                summary,
                full,
                picture,
                texture: None,
                everything: false,
                tools: false,
                sent: false,
                done: Some(done),
            }),
            Err(e) => done(ed, Err(e)),
        }
    });
}

struct Share {
    request: Option<Request>,
    summary: String,
    /// The text exactly as it is sent.
    full: String,
    picture: Option<ColorImage>,
    texture: Option<TextureHandle>,
    everything: bool,
    tools: bool,
    sent: bool,
    done: Option<Done>,
}
impl Dialog for Share {
    fn id(&self) -> &'static str {
        SHARE
    }
    fn title(&self) -> String {
        "Review model request".into()
    }
    fn size(&self) -> Vec2 {
        vec2(630.0, 555.0)
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        let (name, details) = ed.assist.codex.account.clone().unwrap_or_default();
        let width = ui.available_width();
        heading(ui, &format!("Send to Codex   ·   {name}"));
        if !details.is_empty() {
            says(tiny(ui, &details), "assistIdentity", &details);
        }
        muted(
            ui,
            "This request uses your Codex allowance. Review the project details and any attached image. You can \
             inspect the proposal before applying it.",
        );
        check_with(ui, &mut self.everything, "Show full request", "").named("assistFullRequest");
        let hint = "Allows up to 8 extra calls to read block states, coordinates, survey geometry, routes and \
                    check results across this project. Uses your Codex allowance. No additional images or files \
                    are sent.";
        // The controls below keep their place, whatever the text above needs.
        let picture = self.picture.as_ref().map(|p| {
            let size = vec2(p.width() as f32, p.height() as f32);
            size * (500.0 / size.x).min(145.0 / size.y).min(1.0)
        });
        let below = 24.0 + 40.0 + 46.0 + picture.map_or(0.0, |p| p.y + 8.0);
        let text = if self.everything { &self.full } else { &self.summary };
        let height = (ui.available_height() - below - 2.0).max(90.0);
        reading(ui, "assistPayload", text, vec2(width, height));
        let ask = "Let Codex inspect geometry and test drafts for this request";
        check_with(ui, &mut self.tools, ask, "").named("assistToolConsent");
        tiny(ui, hint);
        if let (Some(size), Some(picture)) = (picture, &self.picture) {
            let texture = self.texture.get_or_insert_with(|| {
                ui.ctx().load_texture("reference", picture.clone(), TextureOptions::LINEAR)
            });
            let (_, rect) = ui.allocate_space(vec2(width, size.y));
            let all = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
            let at = Rect::from_center_size(rect.center(), size);
            ui.painter().image(texture.id(), at, all, egui::Color32::WHITE);
        }
        match (Footer { primary: "Send to Codex", careful: true, ..Footer::default() }).show(ui) {
            Pressed::Primary => self.sent = true,
            Pressed::Cancel => {}
            _ => return true,
        }
        false
    }
    fn closed(&mut self, ed: &mut Editor) {
        let (Some(mut request), Some(done)) = (self.request.take(), self.done.take()) else { return };
        if !self.sent {
            return;
        }
        request.tools = self.tools;
        client(ed).ask(request);
        wait(ed, false, done);
    }
}
/// Nothing else can be done until the answer is there or the user gives up.
struct Pending;
impl Dialog for Pending {
    fn id(&self) -> &'static str {
        PENDING
    }
    fn title(&self) -> String {
        "Strata Assist".into()
    }
    fn size(&self) -> Vec2 {
        vec2(375.0, 0.0)
    }
    fn show(&mut self, ui: &mut Ui, ed: &mut Editor) -> bool {
        let Some(waiting) = &ed.assist.codex.waiting else { return false };
        let width = ui.available_width();
        says(crate::gui::controls::note(ui, &waiting.status, theme::TEXT), "assistWaiting", &waiting.status);
        let (_, bar) = ui.allocate_space(vec2(width, 4.0));
        ui.painter().rect_filled(bar, CornerRadius::same(2), theme::rgb(0x37_3e_47));
        // Back and forth, because nobody knows how long it takes.
        let time = ui.input(|i| i.time);
        let at = 0.5 - 0.5 * (time * 1.8).cos() as f32;
        let part = Rect::from_min_size(bar.min + vec2(at * width * 0.7, 0.0), vec2(width * 0.3, 4.0));
        ui.painter().rect_filled(part, CornerRadius::same(2), theme::PRIMARY);
        ui.ctx().request_repaint();
        ui.add_space(4.0);
        let (_, row) = ui.allocate_space(vec2(width, HEIGHT));
        let cancel = Button { text: "Cancel", name: "assistCancel", kind: Kind::Boxed, ..Button::default() };
        let place = Rect::from_min_max(pos2(row.max.x - 90.0, row.min.y), row.max);
        !cancel.show(ui, place).clicked()
    }
    fn closed(&mut self, ed: &mut Editor) {
        let state = &mut ed.assist.codex;
        let Some(waiting) = state.waiting.take() else { return };
        // Closed by the user, so what still comes is not for anybody.
        state.stale += 1;
        if let Some(client) = &state.client {
            client.cancel();
        }
        (waiting.done)(ed, Err(Error::new(CANCELLED)));
    }
}

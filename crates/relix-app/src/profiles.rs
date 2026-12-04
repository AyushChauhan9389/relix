//! Profiles (ADR 0011): several viewers on one account. The main profile is the one every install
//! has; the others are its "profiles" records. This is their list, the PIN rules, "Who's
//! watching?" and the Profiles tab of Settings.

use std::time::{Duration, Instant};

use freya::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::focus::{Field, Focusable};
use crate::home::button;
use crate::store::Store;
use crate::theme::{self, Rgb, theme};
use crate::{Ctx, sync};

/// The main profile and four more.
pub const MAX: usize = 5;

pub const COLOURS: [Rgb; 8] = [(229, 57, 53), (251, 140, 0), (253, 216, 53), (67, 160, 71), (0, 172, 193), (30, 136, 229), (142, 36, 170), (216, 27, 96)];

macro_rules! avatars {
    ($set:literal) => {
        [
            include_bytes!(concat!("../assets/avatars/", $set, "-0.svg")) as &[u8],
            include_bytes!(concat!("../assets/avatars/", $set, "-1.svg")),
            include_bytes!(concat!("../assets/avatars/", $set, "-2.svg")),
            include_bytes!(concat!("../assets/avatars/", $set, "-3.svg")),
            include_bytes!(concat!("../assets/avatars/", $set, "-4.svg")),
            include_bytes!(concat!("../assets/avatars/", $set, "-5.svg")),
            include_bytes!(concat!("../assets/avatars/", $set, "-6.svg")),
            include_bytes!(concat!("../assets/avatars/", $set, "-7.svg")),
        ]
    };
}

/// The avatar pictures by theme: id, name, pictures. All CC0 (assets/avatars/CREDITS.md).
pub const AVATARS: [(&str, &str, [&[u8]; 8]); 4] = [
    ("lorelei", "People", avatars!("lorelei")),
    ("notionists", "Sketch", avatars!("notionists")),
    ("pixel-art", "Pixel", avatars!("pixel-art")),
    ("thumbs", "Buddies", avatars!("thumbs")),
];

/// The picture saved as `id` ("lorelei-3").
fn picture(id: &str) -> Option<&'static [u8]> {
    let (set, n) = id.rsplit_once('-')?;
    AVATARS.iter().find(|(s, ..)| *s == set)?.2.get(n.parse::<usize>().ok()?).copied()
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Info {
    pub name: String,
    /// Which of [`COLOURS`] its circle wears.
    pub colour: u8,
    /// Its picture, one of [`AVATARS`] ("lorelei-3"); none shows its initial on its colour.
    #[serde(default)]
    pub avatar: Option<String>,
    /// [`pin_hash`] of its PIN, when it has one.
    #[serde(default)]
    pub pin: Option<String>,
    /// May install, remove and reorder the account's addons (the main profile always may).
    #[serde(default = "yes")]
    pub manage_addons: bool,
    /// When it was added, for the list's order.
    #[serde(default)]
    pub created: u64,
}

/// A profile's key among the main profile's "profiles" records: its id, or "main" for the main
/// one (whose local id differs from device to device).
fn key<'a>(main: &str, id: &'a str) -> &'a str {
    if id == main { "main" } else { id }
}

/// Every profile, the main one first, then in the order they were added.
pub fn list(store: &Store, main: &str) -> Vec<(String, Info)> {
    let mut saved: Vec<(String, Info)> = store.list::<Option<Info>>(main, "profiles").unwrap_or_default().into_iter().filter_map(|(id, i)| Some((id, i?))).collect();
    let me = saved.iter().position(|(id, _)| id == "main").map(|i| saved.remove(i).1);
    saved.sort_by(|a, b| a.1.created.cmp(&b.1.created).then(a.0.cmp(&b.0)));
    let me = me.unwrap_or(Info { name: "Me".into(), colour: 0, avatar: None, pin: None, manage_addons: true, created: 0 });
    std::iter::once((main.to_owned(), me)).chain(saved).collect()
}

pub fn get(store: &Store, main: &str, id: &str) -> Option<Info> {
    list(store, main).into_iter().find(|(p, _)| p == id).map(|(_, i)| i)
}

/// Saves a profile; `None` deletes it (the main one can't be).
pub fn save(store: &Store, main: &str, id: &str, info: Option<&Info>) {
    if info.is_none() && id == main {
        return;
    }
    if let Err(e) = store.put(main, "profiles", key(main, id), &info) {
        crate::log!("saving profile: {e}");
    }
}

/// A PIN as it's stored. It keeps people out of each other's profiles in the app; four digits
/// are no secret to someone holding the device's files.
pub fn pin_hash(main: &str, id: &str, pin: &str) -> String {
    Sha256::digest(format!("relix-pin:{}:{pin}", key(main, id))).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn valid_pin(pin: &str) -> bool {
    pin.len() == 4 && pin.bytes().all(|b| b.is_ascii_digit())
}

/// "Ask for PIN again": every time the profile is chosen, after this long away from it, or never
/// on this device. A device setting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Again {
    Always,
    After(Duration),
    Never,
}

pub const AGAIN: [(&str, &str, Again); 4] = [
    ("always", "Every time", Again::Always),
    ("15", "After 15 minutes away", Again::After(Duration::from_secs(15 * 60))),
    ("60", "After 1 hour away", Again::After(Duration::from_secs(60 * 60))),
    ("never", "Never on this device", Again::Never),
];

pub fn again(store: &Store) -> Again {
    let saved = store.meta("pin_again").ok().flatten().unwrap_or_default();
    AGAIN.iter().find(|(id, ..)| *id == saved).map_or(Again::Always, |(.., a)| *a)
}

/// When each profile was last used in this run (keys and clicks), for [`Again::After`].
static USED: std::sync::Mutex<Vec<(String, Instant)>> = std::sync::Mutex::new(Vec::new());

/// The profile is being used right now.
pub fn touch(id: &str) {
    let mut used = USED.lock().unwrap();
    match used.iter_mut().find(|(p, _)| p == id) {
        Some((_, at)) => *at = Instant::now(),
        None => used.push((id.to_owned(), Instant::now())),
    }
}

fn away(id: &str) -> Option<Duration> {
    USED.lock().unwrap().iter().find(|(p, _)| p == id).map(|(_, at)| at.elapsed())
}

/// Whether choosing this profile asks for its PIN now.
pub fn needs_pin(store: &Store, main: &str, id: &str, info: &Info) -> bool {
    let Some(hash) = &info.pin else { return false };
    match again(store) {
        Again::Always => true,
        Again::After(limit) => away(id).is_none_or(|a| a > limit),
        // Until the PIN changes.
        Again::Never => store.meta(&format!("pin_seen:{}", key(main, id))).ok().flatten().as_ref() != Some(hash),
    }
}

/// The right PIN was typed for this profile.
fn unlocked(store: &Store, main: &str, id: &str, info: &Info) {
    touch(id);
    if let Some(hash) = &info.pin {
        let _ = store.set_meta(&format!("pin_seen:{}", key(main, id)), Some(hash));
    }
}

/// Whether a PIN profile sat unused past "Ask for PIN again" and should lock itself.
pub fn idle_out(store: &Store, id: &str, info: &Info) -> bool {
    matches!(again(store), Again::After(limit) if info.pin.is_some() && away(id).is_some_and(|a| a > limit))
}

/// At startup: the profile this device last used, and whether "Who's watching?" comes first
/// (several profiles, or the only one has a PIN to ask for).
pub fn start(store: &Store, main: &str) -> (String, Info, bool) {
    let all = list(store, main);
    let last = store.meta("active_profile").ok().flatten().unwrap_or_default();
    let (id, info) = all.iter().find(|(id, _)| *id == last).unwrap_or(&all[0]).clone();
    let locked = all.len() > 1 || needs_pin(store, main, &id, &info);
    (id, info, locked)
}

/// A profile's circle: its picture, or its initial on its colour.
pub fn avatar(info: &Info, size: f32) -> Rect {
    let circle = rect().width(Size::px(size)).height(Size::px(size)).corner_radius(size / 2.).center().overflow(Overflow::Clip);
    if let Some(svg) = info.avatar.as_deref().and_then(picture) {
        return circle.child(SvgViewer::new(svg).width(Size::px(size)).height(Size::px(size)));
    }
    let initial: String = info.name.trim().chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into());
    circle
        .background(COLOURS[info.colour as usize % COLOURS.len()])
        .child(label().text(initial).font_size(size * 0.45).font_weight(FontWeight::BOLD).color((255, 255, 255)))
}

/// Wrong PINs in a row before the pad rests.
const TRIES: u8 = 5;
const REST: Duration = Duration::from_secs(30);

thread_local! {
    /// "Who's watching?" asking for a PIN: what Back does there (lib.rs handle_key).
    static BACK: std::cell::RefCell<Option<Box<dyn Fn()>>> = const { std::cell::RefCell::new(None) };
}

/// Back (Esc, a gamepad's B, Android's Back) on "Who's watching?": from a PIN to the profiles.
/// Whether it went somewhere.
pub fn gate_back() -> bool {
    BACK.with(|b| b.borrow().as_ref().map(|f| f()).is_some())
}

/// "Who's watching?": every profile; one with a PIN asks for it first. Shell shows it in place of
/// the page while [`Ctx::locked`].
#[derive(PartialEq)]
pub struct Gate;

impl Component for Gate {
    fn render(&self) -> impl IntoElement {
        let ctx = use_consume::<Ctx>();
        let phone = theme::phone();
        // The profile whose PIN is being asked for.
        let mut asking = use_state(|| None::<(String, Info)>);
        let mut typed = use_state(String::new);
        let mut wrong = use_state(|| 0u8);
        let mut resting = use_state(|| false);
        let mut forgot = use_state(|| false);
        let password = use_state(String::new);
        // Signed out (the session ended, or "Sign out everywhere"): the account's email too.
        let email = use_state(String::new);
        let mut note = use_state(|| None::<String>);
        let all = list(&ctx.store, &ctx.main);
        // Set while a PIN is asked for, cleared on the profiles (and when the gate goes).
        use_side_effect(move || {
            let back: Option<Box<dyn Fn()>> = asking.read().is_some().then(|| {
                Box::new(move || {
                    let (mut asking, mut forgot, mut note) = (asking, forgot, note);
                    asking.set(None);
                    forgot.set(false);
                    note.set(None);
                }) as Box<dyn Fn()>
            });
            BACK.with(|b| *b.borrow_mut() = back);
        });
        use_drop(|| BACK.with(|b| *b.borrow_mut() = None));

        let enter = {
            let ctx = ctx.clone();
            move |id: String, info: Info| {
                unlocked(&ctx.store, &ctx.main, &id, &info);
                asking.set(None);
                typed.set(String::new());
                forgot.set(false);
                note.set(None);
                ctx.enter_profile(&id);
            }
        };
        // A digit (pad or keyboard), or '<' to rub one out; the fourth digit checks the PIN.
        let press = {
            let (ctx, enter) = (ctx.clone(), enter.clone());
            move |c: char| {
                let Some((id, info)) = asking.peek().clone() else { return };
                if *resting.peek() || *forgot.peek() {
                    return;
                }
                let mut pin = typed.peek().clone();
                if c == '<' {
                    pin.pop();
                } else if c.is_ascii_digit() && pin.len() < 4 {
                    pin.push(c);
                }
                if pin.len() < 4 {
                    return typed.set(pin);
                }
                typed.set(String::new());
                if info.pin.as_deref() == Some(pin_hash(&ctx.main, &id, &pin).as_str()) {
                    wrong.set(0);
                    return enter.clone()(id, info);
                }
                let tries = *wrong.peek() + 1;
                wrong.set(tries);
                if tries >= TRIES {
                    resting.set(true);
                    note.set(Some("Too many wrong PINs. Try again in 30 seconds.".into()));
                    spawn(async move {
                        crate::net::sleep(REST).await;
                        resting.set(false);
                        wrong.set(0);
                        note.set(None);
                    });
                } else {
                    note.set(Some("Wrong PIN.".into()));
                }
            }
        };
        let reset = {
            let (ctx, enter) = (ctx.clone(), enter.clone());
            move |()| {
                let Some((id, mut info)) = asking.peek().clone() else { return };
                let (ctx, enter, pass, mail) = (ctx.clone(), enter.clone(), password.peek().clone(), email.peek().trim().to_owned());
                note.set(Some("Checking…".into()));
                spawn(async move {
                    // The account's password removes a PIN; signed out, signing back in proves it.
                    let ok = if sync::account(&ctx.store).is_some() {
                        sync::password_ok(&ctx, &pass).await
                    } else if mail.is_empty() || pass.is_empty() {
                        Err("enter the account's email and password".into())
                    } else {
                        sync::sign_in(&ctx, &mail, &pass).await
                    };
                    match ok {
                        Ok(()) => {
                            info.pin = None;
                            save(&ctx.store, &ctx.main, &id, Some(&info));
                            ctx.sync_soon();
                            enter.clone()(id, info);
                        }
                        Err(e) => note.set(Some(format!("That didn't work: {e}"))),
                    }
                });
            }
        };

        let content = match asking.read().clone() {
            None => {
                let size = if phone { 76. } else { 112. };
                let tile = |(id, info): &(String, Info)| {
                    let (ctx, id, info, enter) = (ctx.clone(), id.clone(), info.clone(), enter.clone());
                    let shown = info.clone();
                    Focusable {
                        radius: 12.,
                        ..Focusable::new(
                            rect()
                                .width(Size::px(size + 24.))
                                .padding(Gaps::new_all(8.))
                                .spacing(10.)
                                .cross_align(Alignment::Center)
                                .child(avatar(&shown, size))
                                .child(label().text(shown.name.clone()).font_size(if phone { 14. } else { 17. }).max_lines(1))
                                .child(label().text(if shown.pin.is_some() { "PIN" } else { " " }).font_size(11.).color(theme().muted)),
                            move |()| {
                                if needs_pin(&ctx.store, &ctx.main, &id, &info) {
                                    typed.set(String::new());
                                    note.set(None);
                                    asking.set(Some((id.clone(), info.clone())));
                                } else {
                                    enter.clone()(id.clone(), info.clone());
                                }
                            },
                        )
                    }
                    .into_element()
                };
                rect()
                    .cross_align(Alignment::Center)
                    .spacing(if phone { 20. } else { 36. })
                    .child(label().text("Who's watching?").font_size(if phone { 28. } else { 44. }).font_weight(FontWeight::BOLD))
                    .child(rect().cross_align(Alignment::Center).spacing(if phone { 4. } else { 12. }).children(all.chunks(if phone { 3 } else { 5 }).map(|row| rect().horizontal().spacing(if phone { 4. } else { 16. }).children(row.iter().map(tile)).into_element())))
            }
            Some((_, info)) => {
                let filled = typed.read().len();
                let dots = rect().horizontal().spacing(14.).children((0..4).map(|i| {
                    rect().width(Size::px(16.)).height(Size::px(16.)).corner_radius(8.).background(if i < filled { (255, 255, 255) } else { theme().raised }).into_element()
                }));
                let pad_key = |text: &'static str, c: char| {
                    let mut press = press.clone();
                    Focusable {
                        radius: 30.,
                        ..Focusable::new(
                            rect().width(Size::px(60.)).height(Size::px(60.)).corner_radius(30.).center().background(theme().surface).child(label().text(text).font_size(22.)),
                            move |()| press(c),
                        )
                    }
                    .into_element()
                };
                let pad = rect().spacing(10.).cross_align(Alignment::Center).children(
                    [["1", "2", "3"], ["4", "5", "6"], ["7", "8", "9"], ["", "0", "⌫"]].map(|row| {
                        rect()
                            .horizontal()
                            .spacing(10.)
                            .children(row.map(|t| match t {
                                "" => rect().width(Size::px(60.)).height(Size::px(60.)).into_element(),
                                "⌫" => pad_key("⌫", '<'),
                                t => pad_key(t, t.chars().next().unwrap()),
                            }))
                            .into_element()
                    }),
                );
                let back = Focusable::new(button("‹ Back", theme().secondary, (255, 255, 255)), move |()| {
                    asking.set(None);
                    forgot.set(false);
                    note.set(None);
                });
                let col = rect()
                    .cross_align(Alignment::Center)
                    .spacing(16.)
                    .child(avatar(&info, 72.))
                    .child(label().text(format!("{}'s PIN", info.name)).font_size(22.).font_weight(FontWeight::BOLD));
                // A phone on its side is too short for the pad under the dots: it goes beside them.
                let beside = crate::home::short() && !*forgot.read();
                let mut pad = Some(pad);
                let col = if *forgot.read() {
                    let signed_in = sync::account(&ctx.store).is_some();
                    col.child(label().text(if signed_in { "Type your Relix account's password to remove this PIN." } else { "Sign in to the Relix account to remove this PIN." }).font_size(14.).color(theme().muted))
                        .maybe(!signed_in, |el| el.child(rect().width(Size::px(280.)).child(Field(Input::new(email).width(Size::fill()).placeholder("Account email")))))
                        .child(rect().width(Size::px(280.)).child(Field(Input::new(password).width(Size::fill()).mode(InputMode::new_password()).placeholder("Account password"))))
                        .child(Focusable::new(button("Remove PIN", theme().primary.0, theme().primary.1), reset))
                } else {
                    let col = col.child(dots);
                    let col = if beside { col } else { col.child(pad.take().unwrap()) };
                    col.child(Focusable::new(label().text("Forgot PIN?").font_size(14.).color(theme().muted), move |()| {
                        note.set(None);
                        forgot.set(true);
                    }))
                };
                let col = col.maybe_child(note.read().clone().map(|n| label().text(n).font_size(14.).color(theme::ERROR))).child(back);
                match pad.filter(|_| beside) {
                    Some(pad) => rect().horizontal().cross_align(Alignment::Center).spacing(48.).child(col).child(pad),
                    None => col,
                }
            }
        };
        let mut keys = press.clone();
        rect()
            .expanded()
            .center()
            .background(theme().bg)
            // Typing the PIN on a keyboard.
            .on_global_key_down(move |e: Event<KeyboardEventData>| match &e.key {
                Key::Character(c) if c.len() == 1 => keys(c.chars().next().unwrap()),
                Key::Named(NamedKey::Backspace) => keys('<'),
                _ => {}
            })
            .child(content)
    }
}

/// Settings' Profiles tab (main profile only): the profiles as cards, the editor for one (name,
/// avatar, permission, PIN), and when to ask for a PIN again.
#[derive(PartialEq)]
pub struct Manage;

impl Component for Manage {
    fn render(&self) -> impl IntoElement {
        let ctx = use_consume::<Ctx>();
        let phone = theme::phone();
        // The profile being edited: its id, or "new".
        let mut editing = use_state(|| None::<String>);
        let mut name = use_state(String::new);
        let mut colour = use_state(|| 0u8);
        let mut picture_id = use_state(|| None::<String>);
        // The avatar theme on show: 0 is the letter, then AVATARS.
        let mut shelf = use_state(|| 0usize);
        let mut manage = use_state(|| true);
        let mut pin = use_state(String::new);
        let mut drop_pin = use_state(|| false);
        let mut sure = use_state(|| false);
        let mut note = use_state(|| None::<String>);
        let mut rev = use_state(|| 0u32);
        let mut again_now = use_state(|| again(&ctx.store));
        let _ = rev.read();
        let all = list(&ctx.store, &ctx.main);
        let signed_in = sync::account(&ctx.store).is_some();

        let mut open = move |id: String, info: Option<&Info>, free: u8| {
            name.set(info.map(|i| i.name.clone()).unwrap_or_default());
            colour.set(info.map_or(free, |i| i.colour));
            picture_id.set(info.and_then(|i| i.avatar.clone()));
            let set = info.and_then(|i| i.avatar.as_deref()).and_then(|a| AVATARS.iter().position(|(s, ..)| a.starts_with(s)));
            shelf.set(set.map_or(0, |i| i + 1));
            manage.set(info.is_none_or(|i| i.manage_addons));
            pin.set(String::new());
            drop_pin.set(false);
            sure.set(false);
            note.set(None);
            editing.set(Some(id));
        };
        let changed = {
            let ctx = ctx.clone();
            move || {
                ctx.profiles_changed();
                ctx.sync_soon();
                editing.set(None);
                rev.with_mut(|mut r| *r += 1);
            }
        };

        let heading = |text: &'static str| label().text(text).font_size(12.).font_weight(FontWeight::BOLD).color(theme().muted).margin(Gaps::new(10., 0., 0., 0.));
        let card = || rect().width(Size::fill()).max_width(Size::px(720.)).padding(Gaps::new_all(if phone { 16. } else { 24. })).spacing(14.).corner_radius(theme().radius.max(10.)).background(theme().surface);
        let badge = |text: &'static str| rect().padding(Gaps::new(3., 9., 3., 9.)).corner_radius(10.).background(theme().raised).child(label().text(text).font_size(11.).font_weight(FontWeight::BOLD).color((225, 225, 225))).into_element();
        let ring = |on: bool| Border::new().fill(if on { (255, 255, 255, 1.) } else { (255, 255, 255, 0.) }).width(2.);

        let editor = |id: String, old: Option<Info>| {
            let is_main = id == ctx.main;
            let has_pin = old.as_ref().is_some_and(|o| o.pin.is_some()) && !*drop_pin.read();
            let (save_ctx, del_ctx, save_id, del_id, old_save) = (ctx.clone(), ctx.clone(), id.clone(), id.clone(), old.clone());
            let (mut changed_save, mut changed_del) = (changed.clone(), changed.clone());
            let on_save = move |()| {
                let typed = name.peek().trim().chars().take(20).collect::<String>();
                let new_pin = pin.peek().trim().to_owned();
                if typed.is_empty() {
                    return note.set(Some("Give the profile a name.".into()));
                }
                if !new_pin.is_empty() && !valid_pin(&new_pin) {
                    return note.set(Some("A PIN is 4 digits.".into()));
                }
                let new = save_id == "new";
                let id = if new { new_id("p") } else { save_id.clone() };
                let kept = old_save.as_ref().and_then(|o| o.pin.clone()).filter(|_| !*drop_pin.peek());
                let info = Info {
                    name: typed,
                    colour: *colour.peek(),
                    avatar: picture_id.peek().clone(),
                    pin: if new_pin.is_empty() { kept } else { Some(pin_hash(&save_ctx.main, &id, &new_pin)) },
                    manage_addons: id == save_ctx.main || *manage.peek(),
                    created: old_save.as_ref().map_or_else(crate::library::now, |o| o.created),
                };
                save(&save_ctx.store, &save_ctx.main, &id, Some(&info));
                changed_save();
            };
            let on_delete = move |()| {
                if !*sure.peek() {
                    return sure.set(true);
                }
                save(&del_ctx.store, &del_ctx.main, &del_id, None);
                if let Err(e) = del_ctx.store.clear_profile(&del_id) {
                    crate::log!("deleting profile: {e}");
                }
                changed_del();
            };
            let draft = Info { name: name.read().clone(), colour: *colour.read(), avatar: picture_id.read().clone(), pin: None, manage_addons: true, created: 0 };
            let shown = *shelf.read();
            let shelf_pill = |i: usize, text: &'static str| {
                let on = shown == i;
                Focusable {
                    radius: 6.,
                    ..Focusable::new(
                        rect().padding(if phone { Gaps::new(7., 9., 7., 9.) } else { Gaps::new(7., 14., 7., 14.) }).corner_radius(6.).maybe(on, |el| el.background((255, 255, 255))).child(label().text(text).font_size(13.).font_weight(FontWeight::BOLD).color(if on { (0, 0, 0) } else { theme().muted })),
                        move |()| shelf.set(i),
                    )
                }
                .into_element()
            };
            let pick = if shown == 0 {
                // The letter: just a colour to wear.
                rect().horizontal().spacing(10.).children(COLOURS.iter().enumerate().map(|(i, c)| {
                    let on = picture_id.read().is_none() && *colour.read() as usize == i;
                    Focusable {
                        radius: 17.,
                        ..Focusable::new(rect().width(Size::px(34.)).height(Size::px(34.)).corner_radius(17.).background(*c).border(ring(on)), move |()| {
                            colour.set(i as u8);
                            picture_id.set(None);
                        })
                    }
                    .into_element()
                }))
            } else {
                let (set, _, pictures) = AVATARS[shown - 1];
                let size = if phone { 60. } else { 64. };
                let choices: Vec<Element> = (0..pictures.len())
                    .map(|i| {
                        let id = format!("{set}-{i}");
                        let on = picture_id.read().as_deref() == Some(id.as_str());
                        let shown = Info { avatar: Some(id.clone()), ..draft.clone() };
                        Focusable {
                            radius: size / 2. + 3.,
                            ..Focusable::new(rect().padding(Gaps::new_all(3.)).corner_radius(size / 2. + 3.).border(ring(on)).child(avatar(&shown, size)), move |()| picture_id.set(Some(id.clone())))
                        }
                        .into_element()
                    })
                    .collect();
                rect().spacing(8.).children(choices.chunks(if phone { 4 } else { 8 }).map(|row| rect().horizontal().spacing(8.).children(row.to_vec()).into_element()))
            };
            card()
                .child(label().text(if old.is_some() { "Edit profile" } else { "New profile" }).font_size(20.).font_weight(FontWeight::BOLD))
                .child(
                    rect()
                        .horizontal()
                        .cross_align(Alignment::Center)
                        .spacing(18.)
                        .child(avatar(&draft, if phone { 76. } else { 96. }))
                        .child(rect().width(Size::px(if phone { 190. } else { 280. })).spacing(6.).child(label().text("Name").font_size(13.).color(theme().muted)).child(Field(Input::new(name).width(Size::fill()).placeholder("Name")))),
                )
                .child(heading("AVATAR"))
                .child(
                    rect()
                        .horizontal()
                        .padding(Gaps::new_all(3.))
                        .spacing(3.)
                        .corner_radius(8.)
                        .background(theme().raised)
                        .child(shelf_pill(0, "Letter"))
                        .children(AVATARS.iter().enumerate().map(|(i, (_, title, _))| shelf_pill(i + 1, title))),
                )
                .child(pick)
                .maybe(!is_main, |el| {
                    el.child(heading("PERMISSIONS")).child(
                        rect()
                            .horizontal()
                            .cross_align(Alignment::Center)
                            .spacing(12.)
                            .child(Switch::new(manage))
                            .child(rect().spacing(2.).child(label().text("Can manage addons").font_size(15.)).child(label().text("Off: this profile sees the Addons page without its controls.").font_size(13.).color(theme().muted))),
                    )
                })
                .child(heading("PIN"))
                .child(if signed_in {
                    rect()
                        .horizontal()
                        .cross_align(Alignment::Center)
                        .spacing(10.)
                        .child(badge(if has_pin { "PIN set" } else { "No PIN" }))
                        .child(rect().width(Size::px(170.)).child(Field(Input::new(pin).width(Size::fill()).mode(InputMode::new_password()).placeholder(if has_pin { "New 4-digit PIN" } else { "4-digit PIN" }))))
                        .maybe(has_pin, |el| el.child(Focusable::new(button("Remove", theme().secondary, (255, 255, 255)), move |()| drop_pin.set(true))))
                } else {
                    rect().child(label().text("Sign in to a Relix account to use PINs: its password is how a forgotten PIN is reset.").font_size(13.).color(theme().muted))
                })
                .maybe_child(note.read().clone().map(|n| label().text(n).font_size(14.).color(theme::ERROR)))
                .child(
                    rect()
                        .horizontal()
                        .spacing(8.)
                        .margin(Gaps::new(8., 0., 0., 0.))
                        .child(Focusable::new(button("Save", theme().primary.0, theme().primary.1), on_save))
                        .child(Focusable::new(button("Cancel", theme().secondary, (255, 255, 255)), move |()| editing.set(None)))
                        .maybe(!is_main && old.is_some(), |el| el.child(Focusable::new(button(if *sure.read() { "Delete it and its history" } else { "Delete" }, theme().secondary, (255, 120, 120)), on_delete))),
                )
                .into_element()
        };

        let current = editing.read().clone();
        let free = (0..COLOURS.len() as u8).find(|c| all.iter().all(|(_, i)| i.colour != *c)).unwrap_or(0);
        let tile_w = if phone { Size::flex(1.) } else { Size::px(170.) };
        let tile = move |inner: Rect, on_press: EventHandler<()>| {
            Focusable { radius: 14., width: phone.then_some(Size::flex(1.)), ..Focusable::new(inner.width(if phone { Size::fill() } else { tile_w.clone() }).height(Size::px(206.)).padding(Gaps::new(20., 10., 14., 10.)).spacing(10.).cross_align(Alignment::Center).corner_radius(14.), on_press) }.into_element()
        };
        let mut tiles: Vec<Element> = all
            .iter()
            .map(|(id, info)| {
                let (id2, info2) = (id.clone(), info.clone());
                let mut badges = vec![];
                if *id == ctx.main {
                    badges.push(badge("Main"));
                }
                if info.pin.is_some() {
                    badges.push(badge("PIN"));
                }
                if !info.manage_addons && *id != ctx.main {
                    badges.push(badge("Addons locked"));
                }
                tile(
                    rect()
                        .background(theme().surface)
                        .child(avatar(info, 84.))
                        .child(label().text(info.name.clone()).font_size(17.).font_weight(FontWeight::BOLD).max_lines(1))
                        .child(rect().horizontal().spacing(4.).height(Size::px(22.)).children(badges))
                        .child(label().text("Edit").font_size(13.).color(theme().muted)),
                    EventHandler::new(move |()| open(id2.clone(), Some(&info2), 0)),
                )
            })
            .collect();
        if all.len() < MAX {
            tiles.push(tile(
                rect()
                    .border(Border::new().fill((255, 255, 255, 0.22)).width(1.))
                    .child(rect().width(Size::px(84.)).height(Size::px(84.)).corner_radius(42.).center().background(theme().raised).child(label().text("+").font_size(40.).color((235, 235, 235))))
                    .child(label().text("Add profile").font_size(17.).font_weight(FontWeight::BOLD))
                    .child(rect().height(Size::px(22.)))
                    .child(label().text(format!("{} of {MAX}", all.len())).font_size(13.).color(theme().muted)),
                EventHandler::new(move |()| open("new".into(), None, free)),
            ));
        }
        let ctx2 = ctx.clone();
        let body = match current.as_deref() {
            Some("new") => editor("new".into(), None),
            Some(id) => editor(id.to_owned(), all.iter().find(|(p, _)| p == id).map(|(_, i)| i.clone())),
            None => rect()
                .width(Size::fill())
                .spacing(12.)
                .children(tiles.chunks(if phone { 2 } else { 6 }).map(|row| rect().width(Size::fill()).horizontal().content(Content::Flex).spacing(12.).children(row.to_vec()).into_element()))
                .into_element(),
        };
        rect()
            .width(Size::fill())
            .spacing(12.)
            .child(heading("PROFILES"))
            .child(label().text("Each profile has its own My List, watch history, recommendations, settings and theme. Addons and the account are shared.").font_size(13.).color(theme().muted).max_width(Size::px(720.)))
            .child(body)
            .maybe(current.is_none(), |el| {
                el.child(heading("ASK FOR PIN AGAIN")).child(
                    card().spacing(4.).child(label().text("When a profile with a PIN asks for it again, on this device.").font_size(13.).color(theme().muted).margin(Gaps::new(0., 0., 6., 0.))).children(AGAIN.iter().map(|(id, text, value)| {
                        let (on, ctx, id, value) = (*again_now.read() == *value, ctx2.clone(), *id, *value);
                        Focusable {
                            radius: 8.,
                            ..Focusable::new(
                                rect().horizontal().cross_align(Alignment::Center).spacing(10.).padding(Gaps::new(7., 8., 7., 8.))
                                    .child(rect().width(Size::px(18.)).height(Size::px(18.)).corner_radius(9.).center().border(Border::new().fill(if on { theme().accent.into() } else { Color::from((255, 255, 255, 0.5)) }).width(2.)).maybe(on, |el| el.child(rect().width(Size::px(8.)).height(Size::px(8.)).corner_radius(4.).background(theme().accent))))
                                    .child(label().text(*text).font_size(15.)),
                                move |()| {
                                    let _ = ctx.store.set_meta("pin_again", Some(id));
                                    again_now.set(value);
                                },
                            )
                        }
                        .into_element()
                    })),
                )
            })
    }
}

/// A fresh id for a profile or a theme: `prefix` and eight random hex digits.
pub fn new_id(prefix: &str) -> String {
    format!("{prefix}{:08x}", u32::from_le_bytes(getrandom_4()))
}

fn getrandom_4() -> [u8; 4] {
    let mut b = [0u8; 4];
    // A clock is random enough for telling five profiles apart if the system has no randomness.
    if getrandom::fill(&mut b).is_err() {
        b = (crate::library::now() as u32).to_le_bytes();
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_starts_with_the_main_profile_and_drops_deleted_ones() {
        let store = Store::in_memory().unwrap();
        let main = store.create_profile("Me").unwrap().id;
        assert_eq!(list(&store, &main), [(main.clone(), Info { name: "Me".into(), colour: 0, avatar: None, pin: None, manage_addons: true, created: 0 })]);
        let kid = Info { name: "Kid".into(), colour: 3, avatar: None, pin: None, manage_addons: false, created: 20 };
        let guest = Info { name: "Guest".into(), created: 10, ..kid.clone() };
        save(&store, &main, "pkid", Some(&kid));
        save(&store, &main, "pguest", Some(&guest));
        save(&store, &main, &main, Some(&Info { name: "Asha".into(), ..kid.clone() }));
        let names: Vec<String> = list(&store, &main).into_iter().map(|(_, i)| i.name).collect();
        assert_eq!(names, ["Asha", "Guest", "Kid"]);
        save(&store, &main, "pguest", None);
        // The main profile can't be deleted.
        save(&store, &main, &main, None);
        assert_eq!(list(&store, &main).len(), 2);
        assert_eq!(get(&store, &main, "pkid"), Some(kid));
    }

    #[test]
    fn a_pin_is_asked_for_as_the_setting_says() {
        let store = Store::in_memory().unwrap();
        let main = store.create_profile("Me").unwrap().id;
        let open = Info { name: "Open".into(), colour: 0, avatar: None, pin: None, manage_addons: true, created: 1 };
        let shut = Info { pin: Some(pin_hash(&main, "pshut", "1234")), ..open.clone() };
        assert!(!needs_pin(&store, &main, "popen", &open));
        assert!(needs_pin(&store, &main, "pshut", &shut), "every time, by default");
        // The same PIN hashes differently per profile, and the main profile's the same on every device.
        assert_ne!(pin_hash(&main, "pshut", "1234"), pin_hash(&main, "pother", "1234"));
        assert_eq!(pin_hash(&main, &main, "1234"), pin_hash("another-device", "another-device", "1234"));
        assert!(valid_pin("0042") && !valid_pin("123") && !valid_pin("12a4") && !valid_pin("12345"));

        store.set_meta("pin_again", Some("60")).unwrap();
        assert!(needs_pin(&store, &main, "pshut", &shut), "not used yet in this run");
        unlocked(&store, &main, "pshut", &shut);
        assert!(!needs_pin(&store, &main, "pshut", &shut));
        assert!(!idle_out(&store, "pshut", &shut));

        store.set_meta("pin_again", Some("never")).unwrap();
        assert!(!needs_pin(&store, &main, "pshut", &shut));
        let changed = Info { pin: Some(pin_hash(&main, "pshut", "9999")), ..shut };
        assert!(needs_pin(&store, &main, "pshut", &changed), "a new PIN is asked for once");
    }

    #[test]
    fn startup_goes_to_whos_watching_when_there_is_a_choice_or_a_pin() {
        let store = Store::in_memory().unwrap();
        let main = store.create_profile("Me").unwrap().id;
        assert!(!start(&store, &main).2);
        let kid = Info { name: "Kid".into(), colour: 3, avatar: None, pin: None, manage_addons: false, created: 20 };
        save(&store, &main, "pkid", Some(&kid));
        store.set_meta("active_profile", Some("pkid")).unwrap();
        assert_eq!(start(&store, &main), ("pkid".to_owned(), kid, true));
        // The last profile was deleted elsewhere: back to the main one.
        save(&store, &main, "pkid", None);
        assert_eq!(start(&store, &main).0, main);
    }
}

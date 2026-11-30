use freya::prelude::*;

use crate::focus::{Focusable, use_page_scroller, use_scroller};
use crate::home::button;
use crate::motion::busy;
use crate::{Ctx, debug, update};
use crate::theme::theme;

thread_local! {
    /// The tab Settings was last on.
    static TAB: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// App settings: updates and the device (General), themes, features, and profiles.
#[derive(PartialEq)]
pub struct Settings;

impl Component for Settings {
    fn render(&self) -> impl IntoElement {
        let ctx = use_consume::<Ctx>();
        let page = use_scroller();
        use_page_scroller(page);
        let phone = crate::theme::phone();
        let mut checking = use_state(|| false);
        let mut found = use_state(|| None::<String>);
        let mut debug_on = use_state(debug::enabled);
        #[allow(unused_mut)]
        let mut speed = use_state(String::new);
        let ready = ctx.update.read().clone();
        let check = {
            let ctx = ctx.clone();
            move |()| {
                if *checking.peek() {
                    return;
                }
                checking.set(true);
                let ctx = ctx.clone();
                spawn(async move {
                    found.set(Some(update::check_now(ctx).await));
                    checking.set(false);
                });
            }
        };
        // Remembered across remounts: using a theme redraws every page, this one included.
        // The Profiles tab is the main profile's only.
        let mut tab = use_state(|| match TAB.with(std::cell::Cell::get) {
            3 if !ctx.is_main() => 0,
            t => t,
        });
        let shown = *tab.read();
        let features = shown == 1;
        let tab_pill = |which: u8, name: &'static str| {
            let on = *tab.read() == which;
            Focusable {
                radius: 6.,
                ..Focusable::new(
                    rect()
                        .padding(if phone { Gaps::new(8., 10., 8., 10.) } else { Gaps::new(8., 18., 8., 18.) })
                        .corner_radius(6.)
                        .maybe(on, |el| el.background((255, 255, 255)))
                        .child(label().text(name).font_size(14.).font_weight(FontWeight::BOLD).color(if on { (0, 0, 0) } else { theme().muted })),
                    move |()| {
                        TAB.with(|t| t.set(which));
                        tab.set(which);
                    },
                )
            }
            .into_element()
        };

        page.wrap(
            ScrollView::new_controlled(page.controller).scroll_with_arrows(false).drag_scrolling(false).child(
                rect()
                    .width(Size::fill())
                    .padding(Gaps::new(crate::theme::top(), crate::theme::side(), 48., crate::theme::side()))
                    .spacing(12.)
                    .child(label().text("Settings").font_size(32.).font_weight(FontWeight::BOLD))
                    .child(
                        rect()
                            .horizontal()
                            .padding(Gaps::new_all(3.))
                            .spacing(3.)
                            .corner_radius(8.)
                            .background(theme().raised)
                            .child(tab_pill(0, "General"))
                            .child(tab_pill(2, "Themes"))
                            .child(tab_pill(1, "Features"))
                            // Only the main profile manages profiles.
                            .maybe(ctx.is_main(), |el| el.child(tab_pill(3, "Profiles"))),
                    )
                    .maybe(shown == 2, |el| el.child(crate::themes::Gallery))
                    .maybe(shown == 3 && ctx.is_main(), |el| el.child(crate::profiles::Manage))
                    .maybe(features, |el| {
                        el.child(privacy("auto_skip_intro", false, "Skip intros and credits automatically", "Jumps past intros, and starts the next episode 10 seconds into the credits, when the video marks them. Off: Skip Intro and Next Episode buttons show instead."))
                            .child(privacy("hide_animation", false, "Hide animation", "Leaves animated films and series (other than anime) out of For You, Trending and the Movies and Series pages. Search still finds them."))
                            .child(privacy("hide_anime", false, "Hide anime", "Leaves Japanese animation out of the same places. Search still finds it."))
                            .child(privacy("offer_smaller", true, "Offer a smaller version on slow connections", "When a stream stalls 3 times, the player shows a button that continues in a smaller version sized to your connection's speed. Not in Watch Together."))
                    })
                    .maybe(shown == 0, |el| { el
                    .child(label().text("UPDATES").font_size(12.).font_weight(FontWeight::BOLD).color(theme().muted).margin(Gaps::new(16., 0., 0., 0.)))
                    .child(
                        rect()
                            .width(Size::fill())
                            .max_width(Size::px(720.))
                            .padding(Gaps::new_all(18.))
                            .maybe(!phone, |el| el.horizontal())
                            .content(Content::Flex)
                            .cross_align(if phone { Alignment::Start } else { Alignment::Center })
                            .spacing(12.)
                            .corner_radius(theme().radius)
                            .background(theme().surface)
                            .child(
                                rect()
                                    .width(if phone { Size::fill() } else { Size::flex(1.) })
                                    .spacing(4.)
                                    .child(label().text(format!("Relix {}", update::version())).font_size(16.).font_weight(FontWeight::BOLD))
                                    .child(if *checking.read() {
                                        busy("Checking…").into_element()
                                    } else {
                                        label()
                                            .text(found.read().clone().unwrap_or_else(|| {
                                                if update::enabled() { "Relix checks for updates when it starts." } else { "Updates are off in this build." }.into()
                                            }))
                                            .font_size(13.)
                                            .color(theme().muted)
                                            .into_element()
                                    }),
                            )
                            .child(match ready {
                                // Same as the banner's Restart: swap in the new files and reopen.
                                Some(ready) => Focusable::new(button(if cfg!(target_os = "android") { "Install update" } else { "Restart to update" }, theme().primary.0, theme().primary.1), move |()| {
                                    let ready = ready.clone();
                                    // Copying the files happens off the UI thread; on success Relix restarts.
                                    spawn(async move {
                                        let applied = crate::net::blocking(move || update::apply(&ready).map_err(|e| e.to_string())).await;
                                        if let Ok(Err(e)) = applied {
                                            found.set(Some(format!("Couldn't install the update: {e}")));
                                        }
                                    });
                                })
                                .into_element(),
                                None if update::enabled() => Focusable::new(button("Check for updates", theme().raised, (255, 255, 255)), check).into_element(),
                                None => rect().into_element(),
                            }),
                    )
                    .maybe(crate::downloads::supported(), |el| el.child(DownloadFolder))
                    .maybe(cfg!(windows), |el| el.child(RtxVideo))
                    .child(label().text("FRIENDS").font_size(12.).font_weight(FontWeight::BOLD).color(theme().muted).margin(Gaps::new(16., 0., 0., 0.)))
                    .child(privacy("share_watching", true, "Show friends what I'm watching", "Friends see the title next to your name while you watch."))
                    .child(privacy("appear_offline", false, "Appear offline", "Friends see you as offline. You can still join parties."))
                    .maybe(crate::drive::enabled(), |el| el.child(GoogleAccount))
                    .maybe(update::enabled(), |el| el.child(UpdateChannel))
                    .child(label().text("TROUBLESHOOTING").font_size(12.).font_weight(FontWeight::BOLD).color(theme().muted).margin(Gaps::new(16., 0., 0., 0.)))
                    .child(
                        rect()
                            .width(Size::fill())
                            .max_width(Size::px(720.))
                            .padding(Gaps::new_all(18.))
                            .maybe(!phone, |el| el.horizontal())
                            .content(Content::Flex)
                            .cross_align(if phone { Alignment::Start } else { Alignment::Center })
                            .spacing(12.)
                            .corner_radius(theme().radius)
                            .background(theme().surface)
                            .child(
                                rect()
                                    .width(if phone { Size::fill() } else { Size::flex(1.) })
                                    .spacing(4.)
                                    .child(label().text("Debug mode").font_size(16.).font_weight(FontWeight::BOLD))
                                    .child(
                                        label()
                                            .text(format!(
                                                "Logs what Relix and the player do to debug.log and mpv.log in {}.{}",
                                                crate::data_dir().display(),
                                                if cfg!(target_os = "android") { "" } else { " The performance overlay (Ctrl+Shift+P) appears after a restart." }
                                            ))
                                            .font_size(13.)
                                            .color(theme().muted),
                                    ),
                            )
                            // Android keeps app data private: no file manager can open it.
                            .maybe(*debug_on.read() && !cfg!(target_os = "android"), |el| {
                                el.child(Focusable::new(button("Open folder", theme().raised, (255, 255, 255)), |()| {
                                    crate::addons::open_in_browser(&crate::data_dir().to_string_lossy())
                                }))
                            })
                            // There the logs go out through the share sheet: a chat, an email, notes.
                            .maybe(*debug_on.read() && cfg!(target_os = "android"), |el| {
                                el.child(Focusable::new(button("Share logs", theme().raised, (255, 255, 255)), |()| {
                                    #[cfg(target_os = "android")]
                                    if let Err(e) = crate::android_share(&debug::logs_text()) {
                                        crate::log!("sharing logs: {e}");
                                    }
                                }))
                            })
                            .child(Switch::new(WritableSetter::new(debug_on.into_readable(), move |on| {
                                debug::set(on);
                                debug_on.set(on);
                            }))),
                    )
                    .maybe(*debug_on.read() && cfg!(not(any(target_os = "emscripten", target_os = "android"))), |el| {
                        el.child(
                            rect()
                                .horizontal()
                                .cross_align(Alignment::Center)
                                .spacing(12.)
                                .margin(Gaps::new(12., 0., 0., 0.))
                                .child(Focusable::new(button("Test stream speed", theme().raised, (255, 255, 255)), move |()| {
                                    #[cfg(not(any(target_os = "emscripten", target_os = "android")))]
                                    spawn(async move {
                                        speed.set("Testing the stream you last played (about 15 seconds)...".to_owned());
                                        speed.set(debug::speed_test().await);
                                    });
                                }))
                                .child(label().text(speed.read().clone()).font_size(13.).color(theme().muted)),
                        )
                    })
                    // TMDB's terms ask for this credit wherever its data shows.
                    .maybe(crate::tmdb::enabled(), |el| {
                        el.child(
                            label()
                                .text("Movie and series data from TMDB. This product uses the TMDB API but is not endorsed or certified by TMDB.")
                                .font_size(12.)
                                .color(theme().muted)
                                .margin(Gaps::new(24., 0., 0., 0.)),
                        )
                    })
                    }),
            ),
        )
    }
}

/// A friends privacy switch (a synced setting); friends see the change right away.
#[derive(PartialEq)]
struct Privacy {
    key: &'static str,
    default: bool,
    title: &'static str,
    about: &'static str,
}

fn privacy(key: &'static str, default: bool, title: &'static str, about: &'static str) -> Privacy {
    Privacy { key, default, title, about }
}

impl Component for Privacy {
    fn render(&self) -> impl IntoElement {
        let ctx = use_consume::<Ctx>();
        let (key, default) = (self.key, self.default);
        let mut on = use_state(|| ctx.store.get::<bool>(&ctx.profile(), "settings", key).ok().flatten().unwrap_or(default));
        rect()
            .width(Size::fill())
            .max_width(Size::px(720.))
            .padding(Gaps::new_all(18.))
            .horizontal()
            .content(Content::Flex)
            .cross_align(Alignment::Center)
            .spacing(12.)
            .corner_radius(theme().radius)
            .background(theme().surface)
            .child(
                rect()
                    .width(Size::flex(1.))
                    .spacing(4.)
                    .child(label().text(self.title).font_size(16.).font_weight(FontWeight::BOLD))
                    .child(label().text(self.about).font_size(13.).color(theme().muted)),
            )
            .child(Switch::new(WritableSetter::new(on.into_readable(), move |value| {
                if let Err(e) = ctx.store.put(&ctx.profile(), "settings", key, &value) {
                    crate::log!("saving setting: {e}");
                }
                on.set(value);
                crate::social::send_presence(&ctx);
                // Home's suggestions follow these two at once.
                if key.starts_with("hide_") {
                    spawn(crate::load_rows(ctx.clone()));
                }
                ctx.sync_soon();
            })))
    }
}

/// The Google account Watch Together uses for Drive videos: connect once, it stays connected.
#[derive(PartialEq)]
struct GoogleAccount;

impl Component for GoogleAccount {
    fn render(&self) -> impl IntoElement {
        let ctx = use_consume::<Ctx>();
        // The section's task, not the button's: the button gives way to a spinner.
        let scope = use_hook(current_scope_id);
        let mut email = use_state(|| crate::drive::connected_email(&ctx));
        let mut busy = use_state(|| false);
        let mut error = use_state(|| None::<String>);
        let act = move |connect: bool| {
            let ctx = ctx.clone();
            move |()| {
                if *busy.peek() {
                    return;
                }
                busy.set(true);
                error.set(None);
                let ctx = ctx.clone();
                spawn_in_scope(
                    async move {
                        if connect {
                            match crate::drive::email(&ctx).await {
                                Ok(address) => email.set(Some(address)),
                                Err(e) => error.set(Some(e)),
                            }
                        } else {
                            crate::drive::disconnect(&ctx).await;
                            email.set(None);
                        }
                        busy.set(false);
                    },
                    scope,
                );
            }
        };
        let about = match email.read().clone() {
            Some(address) => format!("Connected as {address}. Watch Together uses it for videos in Google Drive."),
            None => "Watch Together shares Drive videos only with the Google accounts of the people in the party. Connect yours once; it stays connected.".into(),
        };
        let connected = email.read().is_some();
        rect()
            .width(Size::fill())
            .max_width(Size::px(720.))
            .padding(Gaps::new_all(18.))
            .spacing(10.)
            .corner_radius(theme().radius)
            .background(theme().surface)
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::Flex)
                    .cross_align(Alignment::Center)
                    .spacing(12.)
                    .child(
                        rect()
                            .width(Size::flex(1.))
                            .spacing(4.)
                            .child(label().text("Google account").font_size(16.).font_weight(FontWeight::BOLD))
                            .child(paragraph().width(Size::fill()).font_size(13.).color(theme().muted).span(about)),
                    )
                    .child(if *busy.read() {
                        crate::motion::busy(if connected { "Disconnecting…" } else { "Finish signing in in your browser…" }).into_element()
                    } else if connected {
                        Focusable::new(button("Disconnect", theme().raised, (255, 255, 255)), act(false)).into_element()
                    } else {
                        Focusable::new(button("Connect", theme().primary.0, theme().primary.1), act(true)).into_element()
                    }),
            )
            .maybe_child(error.read().clone().map(|e| paragraph().width(Size::fill()).font_size(13.).color(crate::theme::ERROR).span(e)))
    }
}

/// Stable or Nightly updates for this device.
#[derive(PartialEq)]
struct UpdateChannel;

impl Component for UpdateChannel {
    fn render(&self) -> impl IntoElement {
        let ctx = use_consume::<Ctx>();
        let mut current = use_state(|| update::channel(&ctx));
        // The section's task, not the button's (see together.rs `act`).
        let scope = use_hook(current_scope_id);
        let mut note = use_state(|| None::<String>);
        let option = |name: &'static str, value: &'static str| {
            let (ctx, on) = (ctx.clone(), *current.read() == value);
            Focusable {
                radius: 6.,
                ..Focusable::new(
                    rect()
                        .padding(Gaps::new(8., 18., 8., 18.))
                        .corner_radius(6.)
                        .maybe(on, |el| el.background((255, 255, 255)))
                        .child(label().text(name).font_size(14.).font_weight(FontWeight::BOLD).color(if on { (0, 0, 0) } else { theme().muted })),
                    move |()| {
                        update::set_channel(&ctx, value);
                        current.set(value.to_owned());
                        // Look right away, so switching to Nightly offers its latest build.
                        let ctx = ctx.clone();
                        spawn_in_scope(async move { note.set(Some(update::check_now(ctx).await)) }, scope);
                    },
                )
            }
            .into_element()
        };
        let about = if *current.read() == "nightly" {
            "Nightly: the newest builds, several a week, for trying features early. Expect rough edges."
        } else {
            "Stable: tested releases. Switching back from Nightly keeps the nightly until a newer stable is out."
        };
        let phone = crate::theme::phone();
        rect()
            .width(Size::fill())
            .max_width(Size::px(720.))
            .padding(Gaps::new_all(18.))
            .maybe(!phone, |el| el.horizontal())
            .content(Content::Flex)
            .cross_align(if phone { Alignment::Start } else { Alignment::Center })
            .spacing(12.)
            .corner_radius(theme().radius)
            .background(theme().surface)
            .child(
                rect()
                    .width(if phone { Size::fill() } else { Size::flex(1.) })
                    .spacing(4.)
                    .child(label().text("Update channel").font_size(16.).font_weight(FontWeight::BOLD))
                    .child(paragraph().width(Size::fill()).font_size(13.).color(theme().muted).span(about))
                    .maybe_child(note.read().clone().map(|n| label().text(n).font_size(13.).color(theme().muted))),
            )
            .child(
                rect()
                    .horizontal()
                    .padding(Gaps::new_all(3.))
                    .spacing(3.)
                    .corner_radius(8.)
                    .background(theme().raised)
                    .child(option("Stable", "stable"))
                    .child(option("Nightly", "nightly")),
            )
    }
}

/// Where new downloads are saved (this device only).
#[derive(PartialEq)]
struct DownloadFolder;

/// NVIDIA RTX video (player::Rtx): its two switches, kept on this device. Windows only.
#[derive(PartialEq)]
struct RtxVideo;

impl Component for RtxVideo {
    fn render(&self) -> impl IntoElement {
        let ctx = use_consume::<Ctx>();
        let rtx = ctx.rtx();
        let vsr = use_state(|| rtx.vsr);
        let hdr = use_state(|| rtx.hdr);
        let row = |key: &'static str, mut on: State<bool>, title: &'static str, about: &'static str| {
            let store = ctx.store.clone();
            rect()
                .width(Size::fill())
                .horizontal()
                .content(Content::Flex)
                .cross_align(Alignment::Center)
                .spacing(12.)
                .child(rect().width(Size::flex(1.)).spacing(2.).child(label().text(title).font_size(15.)).child(label().text(about).font_size(13.).color(theme().muted)))
                .child(Switch::new(WritableSetter::new(on.into_readable(), move |v: bool| {
                    if let Err(e) = store.set_meta(key, v.then_some("1")) {
                        crate::log!("saving setting: {e}");
                    }
                    on.set(v);
                })))
        };
        rect()
            .width(Size::fill())
            .max_width(Size::px(720.))
            .padding(Gaps::new_all(18.))
            .spacing(12.)
            .corner_radius(theme().radius)
            .background(theme().surface)
            .child(label().text("NVIDIA RTX video (experimental)").font_size(16.).font_weight(FontWeight::BOLD))
            .child(
                label()
                    .text("For NVIDIA RTX graphics cards with RTX Video turned on in the NVIDIA app. With either switch on, video plays in the player's own full-screen window with basic controls (Q closes it, Esc leaves full screen): Skip Intro, the next-episode card and Watch Together stay in Relix's own player.")
                    .font_size(13.)
                    .color(theme().muted),
            )
            .child(row("rtx_vsr", vsr, "Super Resolution", "Sharpens video of 1080p and below as it's enlarged."))
            .child(row("rtx_hdr", hdr, "RTX Video HDR", "Turns normal video into HDR. Needs an HDR display with Windows HDR on."))
    }
}

impl Component for DownloadFolder {
    fn render(&self) -> impl IntoElement {
        let ctx = use_consume::<Ctx>();
        let text = use_state(|| crate::downloads::folder(&ctx.store).to_string_lossy().into_owned());
        let saved = use_state(|| false);
        let save = {
            let ctx = ctx.clone();
            move |value: String| {
                let (mut text, mut saved) = (text, saved);
                crate::downloads::set_folder(&ctx.store, &value);
                text.set(crate::downloads::folder(&ctx.store).to_string_lossy().into_owned());
                saved.set(true);
            }
        };
        rect()
            .width(Size::fill())
            .max_width(Size::px(720.))
            .padding(Gaps::new_all(18.))
            .spacing(10.)
            .corner_radius(theme().radius)
            .background(theme().surface)
            .child(label().text("Download folder").font_size(16.).font_weight(FontWeight::BOLD))
            .child(
                label()
                    .text(if *saved.read() { "Saved. New downloads go here; earlier ones stay where they are." } else { "Where new downloads are saved on this computer. Empty: Videos/Relix in your home folder." })
                    .font_size(13.)
                    .color(theme().muted),
            )
            .child(
                rect()
                    .width(Size::fill())
                    .horizontal()
                    .content(Content::Flex)
                    .cross_align(Alignment::Center)
                    .spacing(10.)
                    .child(rect().width(Size::flex(1.)).child(crate::focus::Field(Input::new(text).width(Size::fill()).on_submit({
                        let save = save.clone();
                        move |value: String| save(value)
                    }))))
                    .child(Focusable::new(button("Save", theme().raised, (255, 255, 255)), move |()| save(text.read().clone())))
                    .child(Focusable::new(button("Open", theme().raised, (255, 255, 255)), move |()| {
                        let folder = crate::downloads::folder(&ctx.store);
                        let _ = std::fs::create_dir_all(&folder);
                        crate::addons::open_in_browser(&folder.to_string_lossy());
                    })),
            )
    }
}

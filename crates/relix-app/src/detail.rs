use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use freya::prelude::*;
use freya::router::*;
use relix_proto::addon::{
    Meta, MetaPreview, MetaResponse, ResourceRequest, Stream, StreamsResponse, SubtitlesResponse, Video, route, seasons, stream_groups,
    pick_binge_stream, pick_preferred, subtitle_requests, without_torrents,
};
use serde::{Deserialize, Serialize};
use crate::net::Tasks as JoinSet;

const NO_SMALLER: &str = "No smaller version of this stream was found. Try a lower-quality one below.";
const DEAD: &str = "This stream didn't play: the link is dead or the format isn't supported. Try another one.";

use crate::focus::{Focusable, use_page_scroller, use_scroller};
use crate::motion::{FadeIn, Placeholder, busy};
use crate::home::{backdrop, button, button_owned, layer, play_button, title_art};
use crate::library::{Progress, WatchState, is_finished, next_video, now, preview, record_playback};
use crate::player::Ended;
use crate::{Ctx, get, player};
use crate::theme::{phone, side, theme, top};


/// A title's page: header, episodes (series only) and the stream list for the chosen video.
#[derive(PartialEq)]
pub struct Detail {
    pub kind: String,
    pub id: String,
}

impl Component for Detail {
    fn render(&self) -> impl IntoElement {
        let ctx = use_consume::<Ctx>();
        let page = use_scroller();
        use_page_scroller(page);
        let mut meta = use_state(|| None::<Meta>);
        let mut season = use_state(|| None::<u32>);
        // TMDB's pictures for the season on screen, by episode (tmdb::episode_stills).
        let mut stills = use_state(|| (None::<u32>, std::collections::HashMap::<u32, String>::new()));
        // The page's width: narrow windows stack the info above the panel instead of beside it.
        let page_w = use_state(|| 1440f32);
        // The movie itself, or the episode the user picked.
        let mut video = use_state(|| None::<String>);
        let mut streams = use_state(Vec::<(usize, Vec<Stream>)>::new);
        // Until every addon has answered for the chosen video.
        let mut searching = use_state(|| false);
        // Why the last stream didn't play, shown above the streams.
        let mut play_error = use_state(|| None::<String>);
        // One-click Play: the video to play as soon as its streams are in, and which video the
        // loaded streams belong to (so it never plays the previous episode's).
        let mut autoplay = use_state(|| None::<String>);
        let mut streams_for = use_state(|| None::<String>);
        // Set from the moment Play is pressed until playback ends, so a second press can't start a second player.
        let mut starting = use_state(|| false);
        // The "Watch together" dialog.
        let mut together = use_state(|| false);
        // Home's Play opened this page.
        let from_hero = use_hook({
            let (title, id) = (ctx.autoplay_title, self.id.clone());
            move || title.peek().as_deref() == Some(id.as_str())
        });
        // The title's details couldn't be loaded from any addon.
        let mut load_failed = use_state(|| false);
        let (store, profile) = (ctx.store.clone(), ctx.profile());
        let watch = use_state(|| store.get::<WatchState>(&profile, "progress", &self.id).ok().flatten());
        let mut watched = use_state(|| {
            let prefix = format!("{}:", self.id);
            store.list::<bool>(&profile, "watched").unwrap_or_default().into_iter()
                .filter(|(k, v)| *v && (*k == self.id || k.starts_with(&prefix)))
                .map(|(k, _)| k)
                .collect::<HashSet<String>>()
        });
        let mut in_list = use_state(|| {
            store.get::<Option<MetaPreview>>(&profile, "library", &self.id).ok().flatten().flatten().is_some()
        });
        let mut refused = use_state(|| {
            store.get::<Option<MetaPreview>>(&profile, "not_interested", &self.id).ok().flatten().flatten().is_some()
        });

        // Plays a stream of the chosen video, resuming where it stopped, and records where it stops.
        // When an episode ends (or "Next episode" is pressed) it moves on, auto-playing the next
        // episode's stream from the same release when an addon has one.
        let play = EventHandler::new({
            let ctx = ctx.clone();
            move |first: Play| {
                let (Some(m), Some(first_vid)) = (meta.peek().clone(), video.peek().clone()) else { return };
                if *starting.peek() {
                    return;
                }
                if player::library_missing() {
                    return play_error.set(Some("The video player (libmpv-2.dll) is missing next to Relix. Reinstall Relix to get it back.".into()));
                }
                starting.set(true);
                let ctx = ctx.clone();
                play_error.set(None);
                // Window-level tasks: a page remount (a synced theme change) mustn't cancel playback
                // midway and leave the player screen up.
                spawn_in_window(async move {
                    // What's watched is saved to the profile that pressed Play.
                    let me = ctx.profile();
                    let mut playing = ctx.player;
                    let mut session = ctx.play_session;
                    session.set(1);
                    // The video playing and its stream, for the task below that saves progress. The
                    // page may be gone while this runs, so nothing here counts on the page's state.
                    let current = Rc::new(RefCell::new((first_vid.clone(), first.url.clone())));
                    // Requests from the player's controls that Relix handles (fullscreen, Esc).
                    let (to_app, mut from_player) = tokio::sync::mpsc::unbounded_channel();
                    spawn_in_window({
                        let (ctx, title, me, current) = (ctx.clone(), preview(&m), me.clone(), current.clone());
                        async move {
                            let mut status = ctx.player_status;
                            // Saved every 5s while playing (sent to the server every 30s), so closing
                            // the window or a crash doesn't lose what was watched.
                            let (mut saved_at, mut synced_at) = (std::time::Instant::now(), std::time::Instant::now());
                            while let Some::<player::Status>(s) = from_player.recv().await {
                                let p = Progress { position: s.position, duration: s.duration };
                                if s.loaded && p.position > 0. && !is_finished(p) && saved_at.elapsed().as_secs() >= 5 {
                                    saved_at = std::time::Instant::now();
                                    let (vid, url) = current.borrow().clone();
                                    let mut state = record_playback(title.clone(), &vid, p, None, now());
                                    state.stream_url = Some(url);
                                    if let Err(e) = ctx.store.put(&me, "progress", &title.id, &state) {
                                        crate::log!("saving progress: {e}");
                                    } else if synced_at.elapsed().as_secs() >= 30 {
                                        synced_at = std::time::Instant::now();
                                        ctx.sync_soon();
                                    }
                                }
                                status.set(s);
                            }
                        }
                    });
                    let (mut req, mut vid) = (first, first_vid);
                    async {
                    loop {
                        // Downloaded: from the file, whichever stream was picked (and offline too).
                        if let Some(d) = crate::downloads::done(&ctx, &vid) {
                            req.url = d.file.to_string_lossy().into_owned();
                            req.headers.clear();
                        }
                        if let Some(addon) = ctx.all_addons().get(req.addon) {
                            let pref = PreferredStream { addon: addon.manifest.id.clone(), name: req.name.clone().unwrap_or_default() };
                            if let Err(e) = ctx.store.put(&me, "settings", "preferred_stream", &pref) {
                                crate::log!("saving preferred stream: {e}");
                            }
                        }
                        *current.borrow_mut() = (vid.clone(), req.url.clone());
                        // Where it stopped last time, from what's saved (the page shows the same).
                        let last = ctx.store.get::<WatchState>(&me, "progress", &m.id).ok().flatten();
                        let start = last.as_ref().map(|w| w.resume_at(&vid)).unwrap_or(0.);
                        // Marked as watching the moment Play is pressed, before the stream even opens.
                        let duration = last.as_ref().filter(|w| w.video_id == vid).map_or(0., |w| w.duration);
                        let mut state = record_playback(preview(&m), &vid, Progress { position: start, duration }, None, now());
                        state.stream_url = Some(req.url.clone());
                        match ctx.store.put(&me, "progress", &m.id, &state) {
                            Ok(()) => {
                                put(watch, Some(state));
                                ctx.refresh_local_rows();
                                ctx.sync_soon();
                            }
                            Err(e) => crate::log!("saving progress: {e}"),
                        }
                        let next = next_video(&m.videos, &vid);
                        let (to_player, inbox) = std::sync::mpsc::channel();
                        playing.set(Some(to_player.clone()));
                        #[cfg(not(target_os = "emscripten"))]
                        let (tx, rx) = tokio::sync::oneshot::channel();
                        let overlay = player::Overlay {
                            title: m.name.clone(),
                            episode: m.videos.iter().find(|v| v.id == vid).map(episode_label).unwrap_or_default(),
                            has_next: next.is_some(),
                            logo: m.logo.clone(),
                            background: m.background.clone(),
                            stream: req.url.clone(),
                            video_id: if m.r#type == "series" { vid.clone() } else { String::new() },
                        };
                        // The web build: the page's own player, over the app, until it's closed.
                        #[cfg(target_os = "emscripten")]
                        let (mut p, ended) = {
                            let _ = (&to_app, to_player);
                            let played = crate::web::play(&req.url, &overlay, start).await;
                            playing.set(None);
                            let ended = played.next.then_some(Ended::NextRequested);
                            (Progress { position: played.position, duration: played.duration }, ended)
                        };
                        #[cfg(not(target_os = "emscripten"))]
                        let (mut p, ended) = {
                        let (url, headers, to_app) = (req.url.clone(), req.headers.clone(), to_app.clone());
                        #[cfg(not(target_os = "android"))]
                        {
                            *crate::debug::LAST_STREAM.lock().unwrap() = Some((url.clone(), headers.clone()));
                        }
                        // The player hands its mpv over from its thread; the video is drawn here.
                        let (to_ui, mut mpv_rx) = tokio::sync::mpsc::unbounded_channel();
                        spawn_in_window({
                            let (ctx, overlay) = (ctx.clone(), overlay.clone());
                            async move {
                                if let Some((mpv, ready)) = mpv_rx.recv().await {
                                    ctx.show_video(mpv, ready, overlay);
                                }
                            }
                        });
                        // mpv blocks until playback stops, so it gets its own thread.
                        let (prefs, rtx) = (ctx.player_prefs(), ctx.rtx());
                        std::thread::spawn(move || {
                            let video = Box::new(move |mpv, ready| drop(to_ui.send((mpv, ready))));
                            let played = player::play(&url, &headers, start, &overlay.title, &prefs, rtx, Some(video), inbox, |msg| {
                                let _ = to_app.send(msg);
                            });
                            let _ = tx.send(played);
                        });
                        fetch_subtitles(&ctx, &m.r#type, &vid, req.filename.as_deref(), to_player);

                        match rx.await {
                            // Loading failed (-13), nothing playable (-16) or an unknown format (-17).
                            Ok(Err(libmpv2::Error::Raw(-13 | -16 | -17))) => return put(play_error, Some(DEAD.into())),
                            Ok(Ok(played)) => played,
                            Ok(Err(e)) => return put(play_error, Some(format!("The player failed to start: {e}"))),
                            Err(_) => return,
                        }
                        };
                        // Closed before the stream loaded: keep where it was, not 0 of 0.
                        if p.duration <= 0. {
                            p = Progress { position: start, duration };
                        }
                        // Skipping to the next episode counts as having finished this one.
                        let finished = ended == Some(Ended::NextRequested) || is_finished(p);
                        if finished {
                            p.position = p.duration;
                        }
                        let mut state = record_playback(preview(&m), &vid, p, next.clone(), now());
                        state.stream_url = Some(req.url.clone());
                        let saved = ctx.store.put(&me, "progress", &m.id, &state).and_then(|()| {
                            if finished {
                                if let Some(mut watched) = watched.try_write() {
                                    watched.insert(vid.clone());
                                }
                                ctx.store.put(&me, "watched", &vid, &true)?;
                            }
                            Ok(())
                        });
                        if let Err(e) = saved {
                            crate::log!("saving progress: {e}");
                        }
                        put(watch, Some(state));
                        ctx.refresh_local_rows();
                        ctx.sync_soon();

                        if ended == Some(Ended::Failed) {
                            return put(play_error, Some(DEAD.into()));
                        }
                        if let Some(Ended::TooSlow(speed)) = ended {
                            let loaded = streams_for.try_peek().is_some_and(|f| f.as_deref() == Some(vid.as_str()));
                            let found = streams.try_peek().filter(|_| loaded).and_then(|s| smaller_stream(&s, &req.url, p.duration, speed));
                            let Some(smaller) = found else { return put(play_error, Some(NO_SMALLER.into())) };
                            req = smaller;
                            continue;
                        }
                        // Closing the player during the credits still counts as watched, but stays closed.
                        let Some(next_id) = next.filter(|_| finished && ended != Some(Ended::Stopped)) else { return };
                        if let Some(v) = m.videos.iter().find(|v| v.id == next_id) {
                            put(season, v.season);
                        }
                        put(video, Some(next_id.clone()));
                        if crate::downloads::done(&ctx, &next_id).is_some() {
                            vid = next_id;
                            continue;
                        }
                        let Some(group) = req.binge_group.clone() else { return };
                        // The finished player's screen goes while the next episode's stream is looked up.
                        playing.set(None);
                        let mut now = ctx.now_playing;
                        now.set(None);
                        let lookup = binge_stream(&ctx, &m.r#type, &next_id, req.addon, &group);
                        let Ok(Some(next_req)) = crate::net::timeout(std::time::Duration::from_secs(30), lookup).await else { return };
                        (req, vid) = (next_req, next_id);
                    }
                    }
                    .await;
                    playing.set(None);
                    let mut now = ctx.now_playing;
                    now.set(None);
                    put(starting, false);
                    // A phone turns back to portrait now; the page keeps its layout key until it has.
                    session.set(2);
                    crate::net::sleep(std::time::Duration::from_millis(1500)).await;
                    if *session.peek() == 2 {
                        session.set(0);
                    }
                });
            }
        });

        // Saves the picked stream of the shown video for watching offline.
        let download = EventHandler::new({
            let ctx = ctx.clone();
            move |req: Play| {
                let (Some(m), Some(vid)) = (meta.peek().clone(), video.peek().clone()) else { return };
                let episode = m.videos.iter().find(|v| v.id == vid).map(episode_label).unwrap_or_default();
                let addon = ctx.all_addons().get(req.addon).map(|a| a.manifest.id.clone()).unwrap_or_default();
                crate::downloads::add(
                    &ctx,
                    crate::downloads::Request { meta: m, video: vid, episode, url: req.url, headers: req.headers, addon, name: req.name, filename: req.filename, binge_group: req.binge_group },
                );
            }
        });

        let toggle_list = {
            let ctx = ctx.clone();
            move |()| {
                let Some(m) = meta.peek().clone() else { return };
                let add = !*in_list.peek();
                // Removal writes `null` rather than deleting, so it can sync.
                let value = add.then(|| preview(&m));
                match ctx.store.put(&ctx.profile(), "library", &m.id, &value) {
                    Ok(()) => {
                        in_list.set(add);
                        ctx.refresh_local_rows();
                        ctx.sync_soon();
                    }
                    Err(e) => crate::log!("saving My List: {e}"),
                }
            }
        };

        // "Not interested": out of every TMDB suggestion, and titles like it rank lower in For You.
        // Pressed again, it undoes that.
        let toggle_refused = {
            let ctx = ctx.clone();
            move |()| {
                let Some(m) = meta.peek().clone() else { return };
                let refuse = !*refused.peek();
                match ctx.store.put(&ctx.profile(), "not_interested", &m.id, &refuse.then(|| preview(&m))) {
                    Ok(()) => {
                        refused.set(refuse);
                        if refuse {
                            // Gone from Home's suggestions now; For You reweighs on its next load.
                            let mut rows = ctx.rows;
                            for row in rows.write().iter_mut().filter(|r| r.id.starts_with("tmdb/")) {
                                row.metas.retain(|x| x.id != m.id);
                            }
                        }
                        ctx.sync_soon();
                    }
                    Err(e) => crate::log!("saving Not interested: {e}"),
                }
            }
        };

        // Reruns when the addon list changes, so it waits out startup instead of finding no addons.
        use_side_effect({
            let (kind, id, ctx) = (self.kind.clone(), self.id.clone(), ctx.clone());
            move || {
                let addons = ctx.all_addons();
                let req = ResourceRequest::new("meta", &kind, &id);
                if meta.peek().is_some() || route(&addons, &req).next().is_none() {
                    return;
                }
                let (kind, id, ctx) = (kind.clone(), id.clone(), ctx.clone());
                spawn(async move {
                    let req = ResourceRequest::new("meta", &kind, &id);
                    // The first addon in list order that answers wins, like Stremio. Offline, a
                    // downloaded title still opens, from the details saved with it.
                    let mut answer = None;
                    for (_, url) in route(&addons, &req) {
                        if let Ok(r) = get::<MetaResponse>(ctx.http.clone(), url).await {
                            answer = Some(r);
                            break;
                        }
                    }
                    if answer.is_none()
                        && let Some(meta) = crate::downloads::meta_of(&ctx, &id)
                    {
                        answer = Some(MetaResponse { meta, cache: Default::default() });
                    }
                    if let Some(r) = answer {
                        {
                            // Open on the season the user left off in (Resume opens the episode itself).
                            let resume = watch.peek().as_ref().and_then(|w| r.meta.videos.iter().find(|v| v.id == w.video_id).cloned());
                            // The Downloads page's Play names the episode.
                            let wanted = ctx.autoplay_video.peek().clone();
                            season.set(resume.clone().and_then(|v| v.season).or_else(|| seasons(&r.meta.videos).first().map(|(s, _)| *s)));
                            let first_episode = || seasons(&r.meta.videos).into_iter().find(|(n, _)| *n > 0).and_then(|(_, eps)| eps.first().map(|v| (*v).clone()));
                            if seasons(&r.meta.videos).is_empty() {
                                video.set(Some(id.clone()));
                                if from_hero {
                                    autoplay.set(Some(id.clone()));
                                }
                            } else if from_hero && let Some(v) = wanted.as_ref().and_then(|w| r.meta.videos.iter().find(|v| v.id == *w).cloned()).or(resume).or_else(first_episode) {
                                season.set(v.season);
                                video.set(Some(v.id.clone()));
                                autoplay.set(Some(v.id));
                            }
                            if from_hero {
                                let (mut title, mut wanted) = (ctx.autoplay_title, ctx.autoplay_video);
                                title.set(None);
                                wanted.set(None);
                            }
                            meta.set(Some(r.meta));
                            return;
                        }
                    }
                    crate::log!("no addon answered meta for {kind}/{id}");
                    load_failed.set(true);
                });
            }
        });

        use_side_effect({
            let (kind, ctx) = (self.kind.clone(), ctx.clone());
            move || {
                let Some(id) = video.read().clone() else { return };
                streams.set(vec![]);
                streams_for.set(Some(id.clone()));
                searching.set(true);
                let (kind, ctx) = (kind.clone(), ctx.clone());
                spawn(async move {
                    let addons = ctx.all_addons();
                    let req = ResourceRequest::new("stream", &kind, &id);
                    let mut set = JoinSet::new();
                    for (i, addon) in addons.iter().enumerate().filter(|(_, a)| a.serves(&req)) {
                        let (http, url) = (ctx.http.clone(), req.url(addon));
                        set.spawn(async move { (i, get::<StreamsResponse>(http, url).await) });
                    }
                    while let Some(Ok((i, res))) = set.join_next().await {
                        // Drop answers for an episode the user already moved away from.
                        if video.peek().as_deref() != Some(id.as_str()) {
                            return;
                        }
                        match res.map(|r| without_torrents(r.streams)) {
                            Ok(found) if !found.is_empty() => streams.write().push((i, found)),
                            Ok(_) => {}
                            Err(e) => crate::log!("streams from addon {i}: {e}"),
                        }
                    }
                    searching.set(false);
                });
            }
        });

        // Plays the queued video once its streams are in: the remembered addon's same-quality stream when
        // it has one. Waits for that addon's answer, or for every addon when nothing is remembered.
        use_side_effect({
            let (ctx, play) = (ctx.clone(), play.clone());
            move || {
                let Some(target) = autoplay.read().clone() else { return };
                if let Some(d) = crate::downloads::done(&ctx, &target) {
                    autoplay.set(None);
                    let addon = ctx.all_addons().iter().position(|a| a.manifest.id == d.addon).unwrap_or(usize::MAX);
                    play.call(Play { url: d.url, headers: d.headers, filename: d.filename, binge_group: d.binge_group, name: d.name, addon });
                    return;
                }
                let (groups, done) = (streams.read().clone(), !*searching.read());
                if streams_for.read().as_deref() != Some(target.as_str()) {
                    return;
                }
                let addons = ctx.all_addons();
                let pref = ctx.store.get::<PreferredStream>(&ctx.profile(), "settings", "preferred_stream").ok().flatten();
                let pref_addon = pref.as_ref().and_then(|p| addons.iter().position(|a| a.manifest.id == p.addon));
                if !done && !pref_addon.is_some_and(|i| groups.iter().any(|(a, _)| *a == i)) {
                    return;
                }
                autoplay.set(None);
                let groups = stream_groups(groups);
                let name = pref.as_ref().map_or("", |p| p.name.as_str());
                if let Some(req) = pick_preferred(&groups, pref_addon, name).and_then(|(i, s)| Play::of(s, i)) {
                    play.call(req);
                }
            }
        });

        let Some(meta) = meta.read().clone() else {
            let no_meta_addon = route(&ctx.all_addons(), &ResourceRequest::new("meta", &self.kind, &self.id)).next().is_none();
            if *load_failed.read() || no_meta_addon && !ctx.addons.read().is_empty() {
                return rect()
                    .expanded()
                    .center()
                    .spacing(14.)
                    .child(label().text("Couldn't load this title").font_size(26.).font_weight(FontWeight::BOLD))
                    .padding(Gaps::new(0., side(), 0., side()))
                    .child(paragraph().width(Size::fill()).max_width(Size::px(460.)).text_align(TextAlign::Center).font_size(16.).color(theme().muted).span(
                        if no_meta_addon {
                            "None of your addons can show details for it."
                        } else {
                            "Your addons didn't return its details. Check your internet connection and try again."
                        },
                    ))
                    .child(Focusable::new(button("‹ Back", theme().raised, (255, 255, 255)), |()| RouterContext::get().go_back()))
                    .into_element();
            }
            return loading_page().into_element();
        };
        let addons = ctx.all_addons();
        let has_stream_addons = addons.iter().any(|a| a.serves(&ResourceRequest::new("stream", &self.kind, &self.id)));
        let groups: Vec<(usize, String, Vec<Stream>)> = stream_groups(streams.read().clone())
            .into_iter()
            // A sync can shrink the addon list while streams are on screen: drop groups whose addon went.
            .filter_map(|(i, s)| Some((i, addons.get(i)?.manifest.name.clone(), s)))
            .collect();
        let all_seasons: Vec<(u32, Vec<Video>)> =
            seasons(&meta.videos).into_iter().map(|(n, eps)| (n, eps.into_iter().cloned().collect())).collect();
        let current_season = *season.read();
        let episodes = all_seasons.iter().find(|(n, _)| Some(*n) == current_season).map(|(_, e)| e.clone()).unwrap_or_default();
        // Episodes whose picture comes from metahub (or has none) get TMDB's instead: the same
        // pictures, and newer seasons too. Fetched once per season shown.
        let wants_stills = crate::tmdb::enabled()
            && meta.id.starts_with("tt")
            && episodes.iter().any(|e| e.thumbnail.as_deref().is_none_or(|t| t.contains("metahub.space")));
        if let Some(n) = current_season.filter(|n| wants_stills && stills.peek().0 != Some(*n)) {
            stills.set((Some(n), Default::default()));
            let (http, imdb) = (ctx.http.clone(), meta.id.clone());
            spawn(async move {
                let found = crate::tmdb::episode_stills(&http, &imdb, n).await;
                // Only if that season is still the one shown.
                if stills.peek().0 == Some(n) {
                    stills.set((Some(n), found));
                }
            });
        }
        let stills_now = stills.read().1.clone();
        let picked = video.read().clone();
        let watched_now = watched.read().clone();
        let current = watch.read().clone();

        let is_series = !all_seasons.is_empty();
        // Series: the panel shows episodes until one is picked, then its streams.
        let showing_streams = picked.is_some();
        let picked_video = picked.as_ref().and_then(|id| meta.videos.iter().find(|v| &v.id == id)).cloned();

        // The big button: resume where you were, else start from the beginning.
        let (play_label, on_play): (String, Box<dyn FnMut(())>) = if is_series {
            let target = current
                .as_ref()
                .and_then(|w| meta.videos.iter().find(|v| v.id == w.video_id))
                .or_else(|| all_seasons.iter().find(|(n, _)| *n > 0).and_then(|(_, eps)| eps.first()))
                .cloned();
            let started = current.as_ref().is_some_and(|w| w.position > 0. || w.up_next);
            let label = match &target {
                // The episode's number only: with its title the button ran under the episodes panel.
                Some(v) => format!(
                    "{} {}",
                    if started { "Resume" } else { "Play" },
                    v.season.zip(v.episode).map_or_else(|| short_label(v), |(s, e)| format!("S{s}:E{e}"))
                ),
                None => "Play".into(),
            };
            (label, Box::new(move |()| {
                if let Some(v) = &target {
                    season.set(v.season);
                    video.set(Some(v.id.clone()));
                    autoplay.set(Some(v.id.clone()));
                }
            }))
        } else {
            let resumes = current.as_ref().is_some_and(|w| w.position > 0. && !w.finished());
            let id = meta.id.clone();
            (if resumes { "Resume".into() } else { "Play".into() }, Box::new(move |()| autoplay.set(Some(id.clone()))))
        };

        // Watch Together (preview hosts only): the picked episode, else the one Play would start.
        let party_title = ctx.social.me.read().as_ref().filter(|m| m.can_host).map(|_| {
            let episode = if is_series {
                picked_video
                    .clone()
                    .or_else(|| current.as_ref().and_then(|w| meta.videos.iter().find(|v| v.id == w.video_id)).cloned())
                    .or_else(|| all_seasons.iter().find(|(n, _)| *n > 0).and_then(|(_, eps)| eps.first()).cloned())
            } else {
                None
            };
            relix_proto::social::PartyTitle {
                id: episode.as_ref().map_or_else(|| meta.id.clone(), |v| v.id.clone()),
                kind: meta.r#type.clone(),
                name: meta.name.clone(),
                poster: meta.background.clone().or_else(|| meta.poster.clone()),
                episode: episode.as_ref().map(episode_label).unwrap_or_default(),
            }
        });
        let mut extra = vec![];
        if party_title.is_some() {
            extra.push(("Watch together".to_owned(), EventHandler::new(move |()| together.set(true))));
        }
        // TMDB knows titles by their IMDb ids.
        if crate::tmdb::enabled() && meta.id.starts_with("tt") {
            let route = crate::Route::Similar { kind: meta.r#type.clone(), id: meta.id.clone() };
            extra.push(("More like this".to_owned(), EventHandler::new(move |()| drop(RouterContext::get().push(route.clone())))));
            let label = if *refused.read() { "✓ Not interested" } else { "Not interested" };
            extra.push((label.to_owned(), EventHandler::new(toggle_refused)));
        }

        // A list in the panel scrolls by itself beside the info; on phones the whole page scrolls instead.
        let phone = phone();
        let list = move |content: Rect| -> Element {
            if phone { content.into() } else { page.wrap(ScrollView::new_controlled(page.controller).scroll_with_arrows(false).drag_scrolling(false).child(content)).into() }
        };
        let panel: Element = if showing_streams {
            rect()
                .width(Size::fill())
                .height(if phone { Size::auto() } else { Size::fill() })
                .spacing(12.)
                .maybe(is_series, |el| {
                    el.child(
                        rect()
                            .horizontal()
                            .spacing(12.)
                            .cross_align(Alignment::Center)
                            .child(Focusable::new(label().text("‹ Episodes").font_size(15.).color(theme().muted), move |()| video.set(None)))
                            .maybe_child(picked_video.as_ref().map(|v| {
                                label().text(short_label(v)).font_size(16.).font_weight(FontWeight::BOLD).max_lines(1).text_overflow(TextOverflow::Ellipsis)
                            })),
                    )
                })
                .child(list(
                    rect()
                        .width(Size::fill())
                        .maybe_child(play_error.read().clone().map(|e| {
                            paragraph().width(Size::fill()).font_size(15.).color(crate::theme::ERROR).span(e)
                        }))
                        .maybe_child(downloaded_note(&ctx, video.read().as_deref()))
                        .child(stream_panel(
                            has_stream_addons,
                            *searching.read(),
                            groups,
                            play,
                            // One download per video: the buttons go once it has one.
                            (crate::downloads::supported() && !ctx.downloads.read().iter().any(|d| Some(&d.video) == video.read().as_ref())).then_some(download),
                            {
                                let shown = video.read().clone();
                                watch.read().as_ref().filter(|w| Some(&w.video_id) == shown.as_ref()).and_then(|w| w.stream_url.clone())
                            },
                        )),
                ))
                .into()
        } else {
            rect()
                .width(Size::fill())
                .height(if phone { Size::auto() } else { Size::fill() })
                .spacing(12.)
                .child(season_switcher(&all_seasons, current_season, season))
                .child({
                    // Marks every episode of the shown season watched, or clears them all if they already are.
                    let ids: Vec<String> = episodes.iter().map(|e| e.id.clone()).collect();
                    let all_done = !ids.is_empty() && ids.iter().all(|id| watched_now.contains(id));
                    let ctx = ctx.clone();
                    rect().width(Size::fill()).main_align(Alignment::End).child(Focusable::new(
                        label()
                            .text(if all_done { "Mark season unwatched" } else { "Mark season watched" })
                            .font_size(14.)
                            .color(theme().muted),
                        move |()| {
                            let items: Vec<(String, bool)> = ids.iter().map(|id| (id.clone(), !all_done)).collect();
                            if let Err(e) = ctx.store.put_many(&ctx.profile(), "watched", &items) {
                                crate::log!("saving watched: {e}");
                                return;
                            }
                            let mut set = watched.write();
                            for id in &ids {
                                if all_done { set.remove(id) } else { set.insert(id.clone()) };
                            }
                            ctx.sync_soon();
                        },
                    ))
                })
                .child(list(rect().width(Size::fill()).spacing(6.).children(episodes.iter().map(|ep| {
                    let id = ep.id.clone();
                    let progress = current.as_ref().filter(|w| w.video_id == ep.id && !w.up_next).map(WatchState::fraction);
                    let still = ep.episode.and_then(|e| stills_now.get(&e)).filter(|_| ep.thumbnail.as_deref().is_none_or(|t| t.contains("metahub.space")));
                    let row = episode_row(ep, still.map(String::as_str), watched_now.contains(&ep.id), progress);
                    Focusable::new(row, move |()| video.set(Some(id.clone()))).into_element()
                }))))
                .into()
        };

        let narrow = phone || *page_w.read() < 1050.;
        let panel_box = rect()
            .width(if narrow { Size::fill() } else { Size::px(460.) })
            .height(if phone { Size::auto() } else if narrow { Size::flex(1.) } else { Size::fill() })
            .padding(Gaps::new_all(if phone { 12. } else { 16. }))
            // Switching episodes / streams (or seasons) slides the new content in.
            // On phones the panel is as tall as its content, so the fade mustn't fill the screen.
            .child({
                let mut fade = FadeIn::page(panel);
                fade.fill = !phone;
                fade.key(format!("{showing_streams}-{current_season:?}-{picked:?}"))
            });
        let panel_box = panel_face(panel_box);
        let info = info_column(&meta, narrow, *in_list.read(), toggle_list, play_label, on_play, extra);
        // Phones: one column that scrolls as a whole. Wider: info beside (or above) a panel that scrolls itself.
        let content: Element = if phone {
            page.wrap(
                ScrollView::new_controlled(page.controller)
                    .scroll_with_arrows(false)
                    .drag_scrolling(false)
                    .child(rect().width(Size::fill()).padding(Gaps::new(top(), side(), 24., side())).spacing(20.).child(info).child(panel_box)),
            )
            .into()
        } else {
            rect()
                .expanded()
                .maybe(!narrow, |el| el.horizontal())
                .content(Content::Flex)
                .padding(Gaps::new(top() - 8., 40., 32., 48.))
                .spacing(if narrow { 20. } else { 40. })
                .child(info)
                .child(panel_box)
                .into()
        };
        rect()
            .expanded()
            .on_sized(move |e: Event<SizedEventData>| {
                let mut w = page_w;
                if (*w.peek() - e.area.width()).abs() > 1. {
                    w.set(e.area.width());
                }
            })
            // Freya adds a layer per level of nesting, and the backdrop's image sits several levels deep:
            // the shading needs a clear jump above it, and the content another above that.
            .child(backdrop(meta.background.as_deref()).layer(1))
            // Darken the whole picture so text and the panel read on any backdrop.
            .child(layer().layer(20).background((0, 0, 0, 0.45)))
            // Deeper on the text side, so labels read on bright backdrops too (as on Home's hero).
            .child(layer().layer(21).background(LinearGradient::new().angle(270.).stop(((0, 0, 0, 0.7), 0.)).stop(((0, 0, 0, 0.), 65.))))
            .child(layer().layer(40).child(content))
            .maybe_child(party_title.filter(|_| *together.read()).map(|title| layer().layer(Layer::OverlayLevel(2)).child(crate::together::StartParty { title, open: together })))
            .into_element()
    }
}

/// "‹ Season 2 ›": steps through the seasons (specials last), like Stremio's picker.
fn season_switcher(all: &[(u32, Vec<Video>)], current: Option<u32>, mut season: State<Option<u32>>) -> Rect {
    let i = all.iter().position(|(n, _)| Some(*n) == current).unwrap_or(0);
    let name = |n: u32| if n == 0 { "Specials".to_owned() } else { format!("Season {n}") };
    let step = |to: Option<u32>, left: bool| {
        let enabled = to.is_some();
        Focusable {
            radius: 18.,
            ..Focusable::new(
                rect()
                    .width(Size::px(36.))
                    .height(Size::px(36.))
                    .corner_radius(18.)
                    .center()
                    .background(theme().raised)
                    .opacity(if enabled { 1. } else { 0.35 })
                    .child(crate::home::chevron(left, 18., Color::WHITE)),
                move |()| {
                    if to.is_some() {
                        season.set(to);
                    }
                },
            )
        }
    };
    rect()
        .horizontal()
        .content(Content::Flex)
        .width(Size::fill())
        .cross_align(Alignment::Center)
        .spacing(10.)
        .child(step(i.checked_sub(1).map(|p| all[p].0), true))
        .child(
            label()
                .width(Size::flex(1.))
                .text_align(TextAlign::Center)
                .text(all.get(i).map(|(n, _)| name(*n)).unwrap_or_default())
                .font_size(18.)
                .font_weight(FontWeight::BOLD),
        )
        .child(step(all.get(i + 1).map(|(n, _)| *n), false))
}

/// "S1:E2 Cat's in the Bag..." for an episode, its title otherwise.
fn short_label(v: &Video) -> String {
    episode_label(v)
}

/// The title's details on the left of the page.
fn info_column(
    meta: &Meta,
    narrow: bool,
    in_list: bool,
    toggle_list: impl FnMut(()) + 'static,
    play_label: String,
    on_play: Box<dyn FnMut(())>,
    // Buttons after My List and Trailer: Watch together, More like this, Not interested.
    extra: Vec<(String, EventHandler<()>)>,
) -> Rect {
    let facts: Vec<String> = [meta.release_info.clone(), meta.runtime.clone()].into_iter().flatten().collect();
    let people = |title: &str, names: Vec<String>| {
        (!names.is_empty()).then(|| {
            paragraph()
                .max_lines(2)
                .text_overflow(TextOverflow::Ellipsis)
                .font_size(15.)
                .span(Span::new(format!("{title}  ")).color((205, 205, 205)))
                .span(names.into_iter().take(5).collect::<Vec<_>>().join(", "))
        })
    };
    let directors = meta.people("director", "Directors");
    let (makers_title, makers) = if directors.is_empty() { ("Created by", meta.people("writer", "Writers")) } else { ("Directed by", directors) };
    let mut on_play = on_play;
    let text_w = if phone() { Size::fill() } else { Size::px(640.) };

    rect()
        // Beside the panel it fills the height with its content at the bottom; stacked it's as tall as it needs.
        .width(if narrow { Size::fill() } else { Size::flex(1.) })
        .height(if narrow { Size::auto() } else { Size::fill() })
        .spacing(16.)
        .main_align(Alignment::End)
        // Beside the panel: pinned top-left, the rest of the column at the bottom. Stacked: its own first line.
        .child(rect().maybe(!narrow, |el| el.position(Position::new_absolute().top(0.).left(0.))).child(Focusable::new(
            label().text("‹ Back").font_size(16.).color((225, 225, 225)),
            |()| RouterContext::get().go_back(),
        )))
        .child(title_art(meta.logo.as_deref(), &meta.name))
        .child(
            rect()
                .horizontal()
                .spacing(14.)
                .cross_align(Alignment::Center)
                .child(label().text(facts.join("  ·  ")).font_size(16.).color((220, 220, 220)))
                .maybe_child(meta.rating().map(|r| label().text(format!("★ {r}")).font_size(16.).font_weight(FontWeight::BOLD).color((245, 197, 24)))),
        )
        .maybe(!meta.genres.is_empty(), |el| {
            el.child(rect().width(Size::fill()).horizontal().spacing(8.).content(Content::wrap_spacing(8.)).children(meta.genres.iter().take(4).map(|g| {
                rect()
                    .padding(Gaps::new(4., 12., 4., 12.))
                    .corner_radius(14.)
                    .border(Border::new().fill((255, 255, 255, 0.35)).width(1.))
                    .child(label().text(g.clone()).font_size(13.))
                    .into_element()
            })))
        })
        .maybe_child(meta.description.clone().map(|d| {
            paragraph().width(text_w.clone()).max_lines(5).text_overflow(TextOverflow::Ellipsis).font_size(17.).span(d)
        }))
        .maybe_child(people("Cast", meta.people("cast", "Cast")).map(|p| p.width(text_w.clone())))
        .maybe_child(people(makers_title, makers).map(|p| p.width(text_w.clone())))
        .child({
            // Phones: Play across the width, the other buttons sharing a row under it.
            let phone = phone();
            let wide = |b: Rect, on_press: EventHandler<()>| {
                if phone {
                    Focusable { width: Some(Size::flex(1.)), ..Focusable::new(b.width(Size::fill()).main_align(Alignment::Center), on_press) }
                } else {
                    Focusable::new(b, on_press)
                }
            };
            let play = wide(play_button(play_label.clone()), EventHandler::new(move |()| on_play(())));
            let list = wide(button(if in_list { "✓ My List" } else { "+ My List" }, theme().secondary, (255, 255, 255)), EventHandler::new(toggle_list));
            // YouTube needs a downloader to play in mpv, so trailers open in the browser.
            let trailer = meta.trailer_streams.first().map(|t| {
                let url = format!("https://www.youtube.com/watch?v={}", t.yt_id);
                wide(button("Trailer", theme().secondary, (255, 255, 255)), EventHandler::new(move |()| crate::addons::open_in_browser(&url)))
            });
            let extra: Vec<Element> = extra.into_iter().map(|(text, h)| wide(button_owned(text, theme().secondary, (255, 255, 255)), h).into_element()).collect();
            let row = || rect().width(Size::fill()).horizontal().content(Content::Flex).spacing(12.);
            if phone {
                rect()
                    .width(Size::fill())
                    .spacing(12.)
                    .padding(Gaps::new(8., 0., 0., 0.))
                    .child(row().child(play))
                    .child(row().child(list).maybe_child(trailer))
                    .children(extra.chunks(2).map(|pair| row().children(pair.to_vec()).into_element()).collect::<Vec<_>>())
            } else {
                // Two rows: together they're wider than the column, and wrapping squeezed the last
                // button into whatever width was left.
                rect()
                    .width(Size::fill())
                    .spacing(12.)
                    .padding(Gaps::new(8., 0., 0., 0.))
                    .child(rect().horizontal().spacing(12.).child(play).child(list).maybe_child(trailer))
                    .maybe(!extra.is_empty(), |el| el.child(rect().horizontal().spacing(12.).children(extra)))
            }
        })
}

/// One episode: its picture (`still` in place of the addon's when given) with how much was watched
/// under it, then its number, title, date and summary.
fn episode_row(ep: &Video, still: Option<&str>, watched: bool, progress: Option<f32>) -> Rect {
    let (w, h) = (128., 72.);
    // No picture, or one that won't load: a blank of the same size, so the rows stay lined up.
    let blank = move || rect().width(Size::px(w)).height(Size::px(h)).background(theme().placeholder);
    let thumb: Element = match still.or(ep.thumbnail.as_deref()).and_then(crate::image_url) {
        Some(url) => ImageViewer::new(url)
            .width(Size::px(w))
            .height(Size::px(h))
            .loading_placeholder(Placeholder::new(Size::px(w), h))
            .error_renderer(move |_| blank().into())
            .into(),
        None => blank().into(),
    };
    rect()
        .horizontal()
        .content(Content::Flex)
        .width(Size::fill())
        .padding(Gaps::new_all(8.))
        .spacing(12.)
        .corner_radius(8.)
        .child(
            rect()
                .spacing(3.)
                .child(rect().corner_radius(4.).overflow(Overflow::Clip).child(thumb))
                .map(progress, |el, p| {
                    el.child(
                        rect()
                            .width(Size::px(w))
                            .height(Size::px(3.))
                            .corner_radius(2.)
                            .background(theme().track)
                            .child(rect().width(Size::px(w * p.clamp(0., 1.))).height(Size::fill()).corner_radius(2.).background(theme().accent)),
                    )
                }),
        )
        .child(
            rect()
                .width(Size::flex(1.))
                .spacing(4.)
                .child(
                    rect()
                        .horizontal()
                        .content(Content::Flex)
                        .width(Size::fill())
                        .child(
                            label()
                                .width(Size::flex(1.))
                                .text(format!("{}. {}", ep.episode.unwrap_or_default(), ep.title()))
                                .font_size(15.)
                                .font_weight(FontWeight::BOLD)
                                .max_lines(1)
                                .text_overflow(TextOverflow::Ellipsis),
                        )
                        .maybe(watched, |el| el.child(label().text("✓").font_size(15.).color((70, 211, 105)))),
                )
                .maybe_child(ep.released.as_deref().and_then(|d| d.get(..10)).map(|d| label().text(d.to_owned()).font_size(12.).color(theme().muted)))
                .maybe_child(ep.overview.clone().map(|o| {
                    paragraph().max_lines(2).text_overflow(TextOverflow::Ellipsis).font_size(13.).color(theme().muted).span(o)
                })),
        )
}

/// The title page's layout in pulsing blocks, while its details load.
fn loading_page() -> Rect {
    if phone() {
        let line = |pct: f32, h: f32| Placeholder::new(Size::percent(pct), h);
        return rect()
            .expanded()
            .padding(Gaps::new(top(), side(), 24., side()))
            .spacing(16.)
            .child(line(70., 90.))
            .child(line(45., 16.))
            .child(line(100., 14.))
            .child(line(90., 14.))
            .child(rect().horizontal().spacing(12.).child(Placeholder::new(Size::px(120.), 40.)).child(Placeholder::new(Size::px(130.), 40.)));
    }
    let episode = || {
        rect()
            .horizontal()
            .spacing(12.)
            .padding(Gaps::new_all(8.))
            .child(Placeholder::new(Size::px(128.), 72.))
            .child(rect().spacing(8.).child(Placeholder::new(Size::px(180.), 16.)).child(Placeholder::new(Size::px(220.), 12.)))
            .into_element()
    };
    rect()
        .expanded()
        .horizontal()
        .content(Content::Flex)
        .padding(Gaps::new(top() - 8., 40., 32., 48.))
        .spacing(40.)
        .child(
            rect()
                .width(Size::flex(1.))
                .height(Size::fill())
                .main_align(Alignment::End)
                .spacing(16.)
                .child(Placeholder::new(Size::px(380.), 110.))
                .child(Placeholder::new(Size::px(240.), 18.))
                .child(Placeholder::new(Size::px(560.), 16.))
                .child(Placeholder::new(Size::px(520.), 16.))
                .child(Placeholder::new(Size::px(300.), 16.))
                .child(rect().horizontal().spacing(12.).child(Placeholder::new(Size::px(130.), 44.)).child(Placeholder::new(Size::px(140.), 44.))),
        )
        .child(panel_face(
            rect()
                .width(Size::px(460.))
                .height(Size::fill())
                .padding(Gaps::new_all(16.))
                .spacing(8.)
                .children((0..6).map(|_| episode())),
        ))
}

/// What playing a stream needs, and what auto-playing the next episode matches on.
#[derive(Clone, PartialEq)]
struct Play {
    url: String,
    headers: HashMap<String, String>,
    filename: Option<String>,
    binge_group: Option<String>,
    /// The stream's name, usually its quality label ("Torrentio\n4k").
    name: Option<String>,
    /// Index of the addon the stream came from.
    addon: usize,
}

/// The addon and quality label of the last stream played, for one-click Play (a synced setting).
#[derive(Serialize, Deserialize)]
struct PreferredStream {
    addon: String,
    name: String,
}

impl Play {
    fn of(stream: &Stream, addon: usize) -> Option<Self> {
        Some(Self {
            url: stream.playable_url()?.to_owned(),
            headers: stream.behavior_hints.proxy_headers.clone().map(|h| h.request).unwrap_or_default(),
            filename: stream.behavior_hints.filename.clone(),
            binge_group: stream.behavior_hints.binge_group.clone(),
            name: stream.name.clone(),
            addon,
        })
    }
}

/// "S1:E2 Cat's in the Bag...", as the player shows it.
fn episode_label(v: &Video) -> String {
    match (v.season, v.episode) {
        (Some(s), Some(e)) => format!("S{s}:E{e} {}", v.title()),
        _ => v.title().to_owned(),
    }
}

/// Asks every subtitle addon for `video_id`; each addon's tracks reach mpv as they arrive.
fn fetch_subtitles(ctx: &Ctx, kind: &str, video_id: &str, filename: Option<&str>, to_mpv: std::sync::mpsc::Sender<player::ToPlayer>) {
    let addons = ctx.all_addons();
    for (i, req) in subtitle_requests(&addons, kind, video_id, filename) {
        let (http, url, addon, to_mpv) = (ctx.http.clone(), req.url(&addons[i]), addons[i].manifest.name.clone(), to_mpv.clone());
        spawn(async move {
            match get::<SubtitlesResponse>(http, url).await {
                Ok(r) => {
                    let _ = to_mpv.send(player::ToPlayer::Subtitles(player::sub_add_args(&r.subtitles, &addon)));
                }
                Err(e) => crate::log!("subtitles from {addon}: {e}"),
            }
        });
    }
}

/// The next episode's stream from the same release as the one just watched, if any addon has it.
async fn binge_stream(ctx: &Ctx, kind: &str, video_id: &str, prev_addon: usize, group: &str) -> Option<Play> {
    let addons = ctx.all_addons();
    let req = ResourceRequest::new("stream", kind, video_id);
    let mut set = JoinSet::new();
    for (i, addon) in addons.iter().enumerate().filter(|(_, a)| a.serves(&req)) {
        let (http, url) = (ctx.http.clone(), req.url(addon));
        set.spawn(async move { (i, get::<StreamsResponse>(http, url).await) });
    }
    let mut groups = vec![];
    while let Some(Ok((i, res))) = set.join_next().await {
        if let Ok(r) = res {
            groups.push((i, without_torrents(r.streams)));
        }
    }
    let groups = stream_groups(groups);
    let (addon, stream) = pick_binge_stream(&groups, prev_addon, group)?;
    Play::of(stream, addon)
}

/// Above the streams, once the shown video has a download: how it's going.
fn downloaded_note(ctx: &Ctx, video: Option<&str>) -> Option<Rect> {
    let d = ctx.downloads.read().iter().find(|d| Some(d.video.as_str()) == video).cloned()?;
    use crate::downloads::Status;
    let text = match &d.status {
        Status::Done => "Downloaded. Play uses your download, online or off.".to_owned(),
        Status::Failed(why) => format!("The download failed: {why}"),
        Status::Paused => "Download paused. Resume it in Downloads.".to_owned(),
        _ => match d.size {
            Some(size) if size > 0 => format!("Downloading: {} of {}. Progress is in Downloads.", crate::downloads::size_text(d.done), crate::downloads::size_text(size)),
            _ => "Waiting to download. Progress is in Downloads.".to_owned(),
        },
    };
    Some(
        rect()
            .width(Size::fill())
            .margin(Gaps::new(0., 0., 10., 0.))
            .padding(Gaps::new(10., 14., 10., 14.))
            .corner_radius(6.)
            .background(theme().surface)
            .child(paragraph().width(Size::fill()).font_size(14.).span(text)),
    )
}

fn stream_panel(
    has_stream_addons: bool,
    searching: bool,
    groups: Vec<(usize, String, Vec<Stream>)>,
    play: EventHandler<Play>,
    download: Option<EventHandler<Play>>,
    last_played: Option<String>,
) -> Rect {
    let panel = rect().width(Size::fill()).spacing(10.);
    let note = |text: &'static str| paragraph().width(Size::fill()).font_size(15.).color(theme().muted).span(text);
    if !has_stream_addons {
        return panel.child(note("No stream addons installed. Add one in Addons."));
    }
    if groups.is_empty() && searching {
        return panel
            .spacing(12.)
            .child(busy("Looking for streams…"))
            .children((0..4).map(|_| Placeholder::new(Size::fill(), 64.).into_element()));
    }
    if groups.is_empty() {
        return panel.child(note("No playable streams found. Torrent addons need a debrid service (e.g. Torrentio with Real-Debrid)."));
    }
    panel
        .children(groups.into_iter().map(|(i, addon, streams)| {
            rect()
                .spacing(6.)
                .child(label().text(addon).font_size(14.).color(theme().muted))
                .children(streams.into_iter().map(|s| stream_card(s, i, play.clone(), download.clone(), last_played.as_deref())))
                .into_element()
        }))
        // Slower addons may still answer below what's shown.
        .maybe(searching, |el| el.child(busy("Asking more addons…")))
}

fn stream_card(stream: Stream, addon: usize, play: EventHandler<Play>, download: Option<EventHandler<Play>>, last_played: Option<&str>) -> Element {
    let request = Play::of(&stream, addon);
    let last = request.as_ref().is_some_and(|r| Some(r.url.as_str()) == last_played);
    let name = stream.name.clone().unwrap_or_default().replace('\n', " ");
    let title = stream.title.clone().or(stream.description.clone()).unwrap_or_default();
    let card = rect()
        .width(Size::fill())
        .padding(Gaps::new_all(12.))
        .spacing(4.)
        .corner_radius(6.)
        .background(theme().surface)
        .maybe(last, |el| el.border(Border::new().fill(theme().accent).width(2.)))
        .maybe(request.is_none(), |el| el.opacity(0.45))
        .maybe(last, |el| {
            el.child(
                rect()
                    .padding(Gaps::new(2., 8., 2., 8.))
                    .corner_radius(4.)
                    .background(theme().accent)
                    .child(label().text("Last played").font_size(12.).font_weight(FontWeight::BOLD)),
            )
        })
        .child(label().text(name).font_size(15.).font_weight(FontWeight::BOLD))
        .child(paragraph().font_size(13.).color(theme().muted).span(title));
    let Some(request) = request else { return card.into() };
    let save = download.map(|download| {
        let request = request.clone();
        Focusable {
            radius: 6.,
            ..Focusable::new(
                rect()
                    .width(Size::px(48.))
                    // A set height: filling took the whole list's height, not the card's.
                    .height(Size::px(48.))
                    .center()
                    .corner_radius(6.)
                    .background(theme().surface)
                    .child(SvgViewer::new(ICON_DOWNLOAD.as_bytes()).width(Size::px(22.)).height(Size::px(22.)).stroke((220, 220, 220))),
                move |()| download.call(request.clone()),
            )
        }
    });
    let card = Focusable { width: save.is_some().then(|| Size::flex(1.)), ..Focusable::new(card, move |()| play.call(request.clone())) };
    match save {
        Some(save) => rect().width(Size::fill()).horizontal().content(Content::Flex).cross_align(Alignment::Center).spacing(6.).child(card).child(save).into(),
        None => card.into(),
    }
}

/// A down arrow into a tray: "Download".
pub const ICON_DOWNLOAD: &str = r#"<svg viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4v11m-5-5 5 5 5-5M5 20h14"/></svg>"#;

/// The finished streams and episodes panel with its face: the theme's dark sheet, or frosted
/// glass over the artwork in the Liquid Glass theme.
fn panel_face(el: Rect) -> Element {
    if crate::glass::on() {
        return crate::glass::wrap(el, crate::glass::Kind::Panel, 20.);
    }
    el.corner_radius(12.).background(theme().panel).into()
}

/// Sets a page's state from its playback task, which runs on after the page is gone (Back was
/// pressed under the player, a profile switch): then there is no page left to tell. A plain `set`
/// on a dropped state panics, and that closed Relix in the middle of a film.
fn put<T: 'static>(mut state: State<T>, value: T) {
    if let Some(mut state) = state.try_write() {
        *state = value;
    }
}

/// For "Switch to a smaller version": the largest stream, from any addon, smaller than the one
/// playing and whose bitrate fits 3/4 of the measured download speed (bytes/s). Streams whose
/// addon gives no file size are skipped.
fn smaller_stream(groups: &[(usize, Vec<Stream>)], playing: &str, duration: f64, speed: f64) -> Option<Play> {
    let size = |s: &Stream| s.behavior_hints.video_size.filter(|&b| b > 0.);
    let all = || groups.iter().flat_map(|(i, ss)| ss.iter().map(move |s| (*i, s)));
    let current = all().find(|(_, s)| s.playable_url() == Some(playing)).and_then(|(_, s)| size(s)).unwrap_or(f64::MAX);
    // Speed unknown: half the size, or any smaller one when the playing one's size is unknown too.
    let budget = if duration > 0. && speed > 0. { speed * 0.75 * duration } else { current * 0.5 };
    let (_, i, s) = all().filter_map(|(i, s)| Some((size(s)?, i, s))).filter(|(b, _, _)| *b < current && *b <= budget).max_by(|a, b| a.0.total_cmp(&b.0))?;
    Play::of(s, i)
}

#[cfg(test)]
mod smaller_tests {
    use super::*;

    fn stream(url: &str, gb: f64) -> Stream {
        serde_json::from_value(serde_json::json!({ "url": url, "behaviorHints": { "videoSize": gb * 1e9 } })).unwrap()
    }

    #[test]
    fn picks_the_largest_that_fits_the_speed() {
        // A 2 h film; 2 MB/s (16 Mbit/s) fits 10.8 GB at 3/4.
        let groups = vec![(0, vec![stream("4k", 20.), stream("1080", 9.), stream("720", 3.)]), (1, vec![stream("remux", 12.)])];
        let pick = |speed| smaller_stream(&groups, "4k", 7200., speed).map(|p| p.url);
        assert_eq!(pick(2e6).as_deref(), Some("1080"));
        assert_eq!(pick(0.5e6).as_deref(), None);
        // Speed unknown: at most half of what's playing.
        assert_eq!(pick(0.).as_deref(), Some("1080"));
    }
}

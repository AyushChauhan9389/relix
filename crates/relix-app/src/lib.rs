// The web build compiles desktop-only code it doesn't call (the mpv player, live sync).
#![cfg_attr(target_os = "emscripten", allow(dead_code, unused_imports, unused_variables))]

mod account;
mod addons;
mod browse;
#[cfg(windows)]
mod bundled;
mod detail;
#[cfg_attr(target_os = "emscripten", path = "web_off/discord.rs")]
mod discord;
#[cfg_attr(target_os = "emscripten", path = "web_off/drive.rs")]
mod drive;
mod drive_links;
mod filter;
#[macro_use]
mod debug;
mod downloads;
mod downloads_page;
#[cfg_attr(target_os = "emscripten", path = "web_off/gamepad.rs")]
mod gamepad;
mod focus;
mod glass;
mod home;
#[cfg_attr(target_os = "emscripten", path = "web_off/instance.rs")]
mod instance;
mod library;
mod motion;
mod mpv;
mod my_list;
mod profiles;
mod themes;
mod net;
mod player;
mod player_ui;
mod search;
mod settings;
mod social;
mod together;
mod tmdb;
mod store;
mod stremio;
mod sync;
#[cfg_attr(target_os = "emscripten", path = "web_off/update.rs")]
mod update;
#[cfg_attr(target_os = "emscripten", path = "web_off/video.rs")]
mod video;
mod theme;
#[cfg(target_os = "emscripten")]
mod web;

use std::rc::Rc;
use std::sync::Arc;

use freya::prelude::*;
use freya::router::*;
use relix_proto::addon::{Addon, CatalogResponse, Manifest, MetaPreview, ResourceRequest, manifest_url, with_admin_addons};
use crate::net::Tasks as JoinSet;

use account::Account;
use addons::Addons;
use browse::{Browse, BrowseCatalog, Similar};
use detail::Detail;
use together::Friends;
use focus::{Dir, Registry};
use home::{Home, Row};
use my_list::MyList;
use themes::ThemeEditor;
use downloads_page::Downloads;
use search::Search;
use settings::Settings;
use store::Store;
use theme::Look;

/// Preinstalled addons (PLAN.md: defaults).
const DEFAULT_ADDONS: [&str; 2] =
    ["https://v3-cinemeta.strem.io/manifest.json", "https://opensubtitles-v3.strem.io/manifest.json"];

#[cfg(not(target_os = "emscripten"))]
/// Picks rustls's crypto before any secure connection. Dependencies switch on both of its
/// providers (ring and aws-lc-rs, since Freya 0.5.2), and with two it won't choose: the first
/// HTTPS request panicked (0.2.5 crashed at start on Windows).
fn tls_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// The web build (main.rs, wasm32-unknown-emscripten): Freya draws into the page's canvas.
#[cfg(target_os = "emscripten")]
pub fn main() {
    debug::init();
    log_panics();
    // The browser has no system fonts for the canvas: Relix brings its own.
    freya::web::launch(freya::web::WebConfig::new(app).with_font("Relix Sans", &include_bytes!("../assets/fonts/RelixSans.ttf")[..]));
}

/// The desktop app (main.rs).
#[cfg(not(target_os = "emscripten"))]
pub fn main() {
    debug::init();
    log_panics();
    tls_provider();
    #[cfg(windows)]
    if let Ok(exe) = std::env::current_exe() {
        // Release workflow: `relix-app --bundle <out.exe>` writes the single-file portable build.
        if let Some(out) = std::env::args().skip_while(|a| a != "--bundle").nth(1) {
            let dll = exe.with_file_name("libmpv-2.dll");
            std::process::exit(match bundled::write(std::path::Path::new(&out), &exe, &dll) {
                Ok(()) => 0,
                Err(e) => {
                    crate::log!("bundle: {e}");
                    1
                }
            });
        }
    }

    // ponytail: playback check without the UI:
    // `--play <url> [--subs movie/<imdb id>] [--title T] [--start secs]`, in mpv's own window.
    if let Some(url) = std::env::args().skip_while(|a| a != "--play").nth(1) {
        return play_check(&url);
    }

    // One Relix at a time; a second launch brings this one forward. Off-screen tests run alongside.
    let _lock = match test_offscreen() {
        true => None,
        false => match instance::claim(&data_dir(), std::env::args().any(|a| a == "--after-update")) {
            instance::Claim::Shown => return,
            instance::Claim::Primary(lock, listener) => {
                instance::serve(listener);
                Some(lock)
            }
            instance::Claim::Unsure => None,
        },
    };
    // After the claim, so a relaunch after an update has waited for the old copy to let go of it.
    #[cfg(windows)]
    if let Ok(exe) = std::env::current_exe()
        && let Some(len) = bundled::appended_len(&exe)
    {
        bundled::unpack_in_background(exe, len, data_dir().join("mpv"));
    }
    update::cleanup();
    run(LaunchConfig::new());
}

/// The app handle Android starts Relix with: its data folder, JVM and activity.
#[cfg(target_os = "android")]
static ANDROID: std::sync::OnceLock<freya::winit::platform::android::activity::AndroidApp> = std::sync::OnceLock::new();

/// Android's entry point: the activity loads Relix as a library and calls this.
/// Android keeps one copy running itself, and the app store updates it.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: freya::winit::platform::android::activity::AndroidApp) {
    use freya::winit::event_loop::EventLoop;
    use freya::winit::platform::android::EventLoopBuilderExtAndroid;
    let _ = ANDROID.set(app.clone());
    debug::init();
    log_panics();
    tls_provider();
    player::android_init(app.vm_as_ptr());
    let event_loop = EventLoop::<NativeEvent>::with_user_event().with_android_app(app.clone()).build().expect("event loop");
    run(LaunchConfig::new().with_plugin(freya::android::AndroidPlugin::new(app)).with_event_loop(event_loop));
}

/// Back presses from the activity (MainActivity.kt), for the UI to take.
#[cfg(target_os = "android")]
static BACK: std::sync::OnceLock<tokio::sync::mpsc::UnboundedSender<()>> = std::sync::OnceLock::new();

/// MainActivity's `nativeBack`: Android 13+ gives Back (button or gesture) to the activity, not as a key.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
extern "system" fn Java_tech_carbonkit_relix_MainActivity_nativeBack(_env: *mut std::ffi::c_void, _this: *mut std::ffi::c_void) {
    if let Some(back) = BACK.get() {
        let _ = back.send(());
    }
}

/// Back on Home: Relix goes to the background, as Android apps do, rather than closing.
#[cfg(target_os = "android")]
fn android_to_background() {
    use jni::objects::JObject;
    use jni::{JValue, jni_sig, jni_str};
    let Some(app) = ANDROID.get() else { return };
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as *mut _) };
    let moved = vm.attach_current_thread(|env| {
        let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr() as *mut _) };
        env.call_method(&activity, jni_str!("moveTaskToBack"), jni_sig!("(Z)Z"), &[JValue::Bool(true)]).map(drop)
    });
    if let Err(e) = moved {
        crate::log!("back: {e}");
    }
}

/// Hands a downloaded update to Android's installer (MainActivity.installApk): the first time,
/// Android's "Install unknown apps" switch for Relix opens instead.
#[cfg(target_os = "android")]
pub fn android_install(apk: &std::path::Path) -> Result<(), jni::errors::Error> {
    use jni::objects::JObject;
    use jni::{JValue, jni_sig, jni_str};
    let Some(app) = ANDROID.get() else { return Ok(()) };
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as *mut _) };
    vm.attach_current_thread(|env| {
        let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr() as *mut _) };
        let path = env.new_string(apk.to_string_lossy())?;
        let result = env.call_method(&activity, jni_str!("installApk"), jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&path)]).map(drop);
        if result.is_err() {
            env.exception_clear();
        }
        result
    })
}

#[cfg(not(target_os = "android"))]
pub fn android_install(_: &std::path::Path) -> Result<(), String> {
    Err("APKs install on Android only".into())
}

/// While a video plays: landscape, full screen with the system bars hidden (MainActivity.setPlaying);
/// after, the screen follows the device again and the bars come back.
#[cfg(target_os = "android")]
fn android_playing(on: bool) {
    use jni::objects::JObject;
    use jni::{JValue, jni_sig, jni_str};
    let Some(app) = ANDROID.get() else { return };
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as *mut _) };
    let set = vm.attach_current_thread(|env| {
        let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr() as *mut _) };
        let result = env.call_method(&activity, jni_str!("setPlaying"), jni_sig!("(Z)V"), &[JValue::Bool(on)]).map(drop);
        if result.is_err() {
            env.exception_clear();
        }
        result
    });
    if let Err(e) = set {
        crate::log!("full screen: {e}");
    }
}

/// Android's share sheet with `text` (Settings > Debug mode > Share logs: the data folder is private there).
#[cfg(target_os = "android")]
pub fn android_share(text: &str) -> Result<(), jni::errors::Error> {
    use jni::objects::JObject;
    use jni::{JValue, jni_sig, jni_str};
    let Some(app) = ANDROID.get() else { return Ok(()) };
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as *mut _) };
    vm.attach_current_thread(|env| {
        let share = |env: &mut jni::Env| -> Result<(), jni::errors::Error> {
            let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr() as *mut _) };
            let (action, kind, extra, text) = (env.new_string("android.intent.action.SEND")?, env.new_string("text/plain")?, env.new_string("android.intent.extra.TEXT")?, env.new_string(text)?);
            let intent = env.new_object(jni_str!("android/content/Intent"), jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&action)])?;
            env.call_method(&intent, jni_str!("setType"), jni_sig!("(Ljava/lang/String;)Landroid/content/Intent;"), &[JValue::Object(&kind)])?;
            env.call_method(&intent, jni_str!("putExtra"), jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;"), &[JValue::Object(&extra), JValue::Object(&text)])?;
            let chooser = env
                .call_static_method(
                    jni_str!("android/content/Intent"),
                    jni_str!("createChooser"),
                    jni_sig!("(Landroid/content/Intent;Ljava/lang/CharSequence;)Landroid/content/Intent;"),
                    &[JValue::Object(&intent), JValue::Object(&JObject::null())],
                )?
                .l()?;
            env.call_method(&activity, jni_str!("startActivity"), jni_sig!("(Landroid/content/Intent;)V"), &[JValue::Object(&chooser)])?;
            Ok(())
        };
        let result = share(env);
        if result.is_err() {
            env.exception_clear();
        }
        result
    })
}

/// Opens `url` in whatever app views it (the browser, YouTube for trailers).
#[cfg(target_os = "android")]
fn android_view(url: &str) -> Result<(), jni::errors::Error> {
    use jni::objects::JObject;
    use jni::{JValue, jni_sig, jni_str};
    let Some(app) = ANDROID.get() else { return Ok(()) };
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as *mut _) };
    vm.attach_current_thread(|env| {
        let view = |env: &mut jni::Env| -> Result<(), jni::errors::Error> {
            let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr() as *mut _) };
            let url = env.new_string(url)?;
            let uri = env
                .call_static_method(jni_str!("android/net/Uri"), jni_str!("parse"), jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"), &[JValue::Object(&url)])?
                .l()?;
            let action = env.new_string("android.intent.action.VIEW")?;
            let intent = env.new_object(
                jni_str!("android/content/Intent"),
                jni_sig!("(Ljava/lang/String;Landroid/net/Uri;)V"),
                &[JValue::Object(&action), JValue::Object(&uri)],
            )?;
            env.call_method(&activity, jni_str!("startActivity"), jni_sig!("(Landroid/content/Intent;)V"), &[JValue::Object(&intent)])?;
            Ok(())
        };
        let result = view(env);
        // No app for the link throws in Java; clear it so later JNI calls still work.
        if result.is_err() {
            env.exception_clear();
        }
        result
    })
}

/// The physical pixels Android's status and navigation bars and the camera cutout cover:
/// (top, right, bottom, left). `None` until the window is attached (and on errors).
#[cfg(target_os = "android")]
fn android_insets() -> Option<(i32, i32, i32, i32)> {
    use jni::objects::JObject;
    use jni::{JValue, jni_sig, jni_str};
    let app = ANDROID.get()?;
    let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as *mut _) };
    vm.attach_current_thread(|env| {
        let read = |env: &mut jni::Env| -> Result<(i32, i32, i32, i32), jni::errors::Error> {
            let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr() as *mut _) };
            let window = env.call_method(&activity, jni_str!("getWindow"), jni_sig!("()Landroid/view/Window;"), &[])?.l()?;
            let decor = env.call_method(&window, jni_str!("getDecorView"), jni_sig!("()Landroid/view/View;"), &[])?.l()?;
            // Null before the view is attached: the call below then fails and is retried later.
            let insets = env.call_method(&decor, jni_str!("getRootWindowInsets"), jni_sig!("()Landroid/view/WindowInsets;"), &[])?.l()?;
            let ty = |env: &mut jni::Env, name| -> Result<i32, jni::errors::Error> {
                env.call_static_method(jni_str!("android/view/WindowInsets$Type"), name, jni_sig!("()I"), &[])?.i()
            };
            let types = ty(env, jni_str!("systemBars"))? | ty(env, jni_str!("displayCutout"))?;
            let i = env.call_method(&insets, jni_str!("getInsets"), jni_sig!("(I)Landroid/graphics/Insets;"), &[JValue::Int(types)])?.l()?;
            let mut side = |name| env.get_field(&i, name, jni_sig!("I")).and_then(|v| v.i());
            Ok((side(jni_str!("top"))?, side(jni_str!("right"))?, side(jni_str!("bottom"))?, side(jni_str!("left"))?))
        };
        let result = read(env);
        if result.is_err() {
            env.exception_clear();
        }
        Ok::<_, jni::errors::Error>(result.ok())
    })
    .ok()
    .flatten()
}

#[cfg(not(target_os = "emscripten"))]
/// Opens the window and runs until it closes.
fn run(config: LaunchConfig) {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let _rt = rt.enter();
    // Posters and backdrops stay on the GPU: at Skia's default 256 MiB, scrolling back evicted
    // and re-uploaded them, which showed as stutter.
    let config = config
        .with_gpu_resource_cache_limit(GpuResourceCacheLimit::from_mb(gpu_cache_mb()))
        .with_window(
            WindowConfig::new(app)
                .with_title("Relix")
                .with_icon(LaunchConfig::window_icon(include_bytes!(
                    "../assets/icon.png"
                )))
                .with_size(test_size().0, test_size().1)
                // Video is drawn through OpenGL (video.rs), so Freya renders with it everywhere.
                .with_renderer(RendererPreference::OpenGl)
                .with_window_attributes(|attrs, _| {
                    if test_offscreen() {
                        offscreen(attrs)
                    } else {
                        attrs
                    }
                }),
        );
    // Debug mode: the FPS / frame-time overlay (Ctrl+Shift+P hides it). Debug builds get it from Freya.
    #[cfg(not(debug_assertions))]
    // Not on Android: with no keyboard to hide it, it covers a phone's screen, and people turned
    // Debug mode off to be rid of it just when the logs were needed.
    let config = if debug::enabled() && !cfg!(target_os = "android") { config.with_plugin(freya::metrics::MetricsPlugin::default().with_visible_performance(true)) } else { config };
    launch(config)
}

#[cfg(not(target_os = "emscripten"))]
/// Skia's GPU cache: 512 MiB, or an eighth of the memory on smaller devices (a 1 GB TV shares it
/// with the video decoder; a full cache there gets Relix killed).
fn gpu_cache_mb() -> usize {
    let total_kb = std::fs::read_to_string("/proc/meminfo").ok().and_then(|m| {
        m.lines().find_map(|l| {
            l.strip_prefix("MemTotal:")?
                .trim()
                .strip_suffix("kB")?
                .trim()
                .parse::<usize>()
                .ok()
        })
    });
    total_kb.map_or(512, |kb| (kb / 1024 / 8).clamp(96, 512))
}

/// Release builds have no console (and Android none at all), so a panic would vanish: keep it in crash.log too.
fn log_panics() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let entry = format!("{info}\n{}\n\n", std::backtrace::Backtrace::force_capture());
        // The data folder may be the problem (read-only portable copy): fall back to the temp folder.
        for dir in [data_dir(), std::env::temp_dir().join("relix")] {
            let _ = std::fs::create_dir_all(&dir);
            let written = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("crash.log")).and_then(|mut f| {
                use std::io::Write;
                f.write_all(entry.as_bytes())
            });
            if written.is_ok() {
                break;
            }
        }
        default_hook(info);
    }));
}

#[cfg(not(target_os = "emscripten"))]
/// `--play`: plays `url` in mpv's own window, without the UI.
fn play_check(url: &str) {
    let (tx, rx) = std::sync::mpsc::channel();
    if let Some(target) = std::env::args().skip_while(|a| a != "--subs").nth(1) {
        std::thread::spawn(move || {
            let url = format!("https://opensubtitles-v3.strem.io/subtitles/{target}.json");
            let rt = tokio::runtime::Runtime::new().unwrap();
            match rt.block_on(get::<relix_proto::addon::SubtitlesResponse>(http_client(), url)) {
                Ok(r) => {
                    println!("{} subtitles", r.subtitles.len());
                    let _ = tx.send(player::sub_add_args(&r.subtitles, "OpenSubtitles"));
                }
                Err(e) => crate::log!("subtitles: {e}"),
            }
        });
    }
    let title = std::env::args().skip_while(|a| a != "--title").nth(1).unwrap_or_default();
    let start = std::env::args().skip_while(|a| a != "--start").nth(1).and_then(|s| s.parse().ok()).unwrap_or(0.);
    let inbox = {
        let (to_player, inbox) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for subs in rx {
                let _ = to_player.send(player::ToPlayer::Subtitles(subs));
            }
        });
        inbox
    };
    match player::play(url, &Default::default(), start, &title, &Default::default(), Default::default(), None, inbox, |_| {}) {
        Ok((p, ended)) => println!("stopped at {:.1}s of {:.1}s ({ended:?})", p.position, p.duration),
        Err(e) => crate::log!("mpv: {e}"),
    }
}

/// `RELIX_TEST_OFFSCREEN=1`: for automated checks on a developer's machine. The window opens
/// off-screen, unfocused and off the taskbar, and playback is muted, so nothing interrupts them.
pub fn test_offscreen() -> bool {
    std::env::var_os("RELIX_TEST_OFFSCREEN").is_some()
}

/// The window's starting size; `RELIX_TEST_SIZE=412x915` tries a phone-sized one on the desktop.
fn test_size() -> (f64, f64) {
    let size = std::env::var("RELIX_TEST_SIZE").ok();
    size.as_deref().and_then(|s| s.split_once('x')).and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).unwrap_or((1440., 900.))
}

#[cfg(not(target_os = "emscripten"))]
fn offscreen(attrs: freya::winit::window::WindowAttributes) -> freya::winit::window::WindowAttributes {
    let attrs = attrs.with_position(freya::winit::dpi::PhysicalPosition::new(-20000, -20000)).with_active(false);
    #[cfg(windows)]
    let attrs = {
        use freya::winit::platform::windows::WindowAttributesExtWindows;
        attrs.with_skip_taskbar(true)
    };
    attrs
}

/// Whether `exe` is the single-file portable build (libmpv appended), which keeps its data next to itself.
fn bundled_exe(exe: &std::path::Path) -> bool {
    #[cfg(windows)]
    return bundled::appended_len(exe).is_some();
    #[cfg(not(windows))]
    return {
        let _ = exe;
        false
    };
}

/// Where Relix keeps its database: `data` next to the executable for a portable copy (a file
/// named `portable` sits beside it), otherwise the usual per-user app data folder of each OS.
fn data_dir() -> std::path::PathBuf {
    // The web build: a folder the page keeps in the browser's storage (web/index.html).
    #[cfg(target_os = "emscripten")]
    return "/data".into();
    #[cfg(target_os = "android")]
    if let Some(dir) = ANDROID.get().and_then(|app| app.internal_data_path()) {
        return dir;
    }
    let exe = std::env::current_exe().ok();
    let exe_dir = exe.as_deref().and_then(|e| e.parent().map(std::path::Path::to_path_buf));
    if let Some(dir) = exe_dir.filter(|d| d.join("portable").exists() || exe.as_deref().is_some_and(bundled_exe)) {
        return dir.join("data");
    }
    let env = |k| std::env::var_os(k).map(std::path::PathBuf::from);
    let base = if cfg!(windows) {
        env("APPDATA")
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        env("XDG_DATA_HOME").or_else(|| env("HOME").map(|h| h.join(".local/share")))
    };
    base.unwrap_or_default().join("relix")
}

/// App-wide data every screen reads.
#[derive(Clone)]
pub struct Ctx {
    pub http: net::Client,
    pub store: Rc<Store>,
    /// The profile in use: its records are the viewer's own (My List, progress, settings). Read it
    /// with [`Ctx::profile`]; [`Ctx::enter_profile`] changes it.
    pub profile: State<String>,
    /// The main profile: the account's records live under it (addons, the profile list).
    pub main: String,
    /// The profile in use: its name, colour, PIN and what it may do.
    pub me: State<profiles::Info>,
    /// "Who's watching?" is up: at startup with several profiles, from Switch profile, or after
    /// a PIN profile sat idle.
    pub locked: State<bool>,
    /// The user's own installed addons, in order.
    pub addons: State<Vec<Addon>>,
    /// Addons the sync server's admin publishes to signed-in accounts (cached locally).
    pub admin_addons: State<Vec<Addon>>,
    /// The user's switch for admin addons; on unless they turned it off (synced setting).
    pub admin_enabled: State<bool>,
    pub rows: State<Vec<Row>>,
    /// Series with an episode out since the viewer last watched (library::find_new_episodes).
    pub new_episodes: State<std::collections::HashSet<String>>,
    /// While Home's catalogs are being fetched.
    pub rows_loading: State<bool>,
    /// A title Home's Play asked to start; its page plays it once loaded.
    pub autoplay_title: State<Option<String>>,
    /// Wakes the sync loop (sign-in, local changes).
    pub sync: Arc<tokio::sync::Notify>,
    /// Last sync outcome, for the Account screen.
    pub sync_status: State<String>,
    /// The running player, while something plays.
    pub player: State<Option<std::sync::mpsc::Sender<player::ToPlayer>>>,
    /// What's playing (its video and titles), the player's state, and a counter that changes with
    /// each new video frame.
    pub now_playing: State<Option<NowPlaying>>,
    pub player_status: State<player::Status>,
    /// A title page's playback task: 0 none, 1 running (from Play until the player closes, next
    /// episodes included), 2 just ended. The page isn't remounted meanwhile ([`layout_key`]).
    pub play_session: State<u8>,
    /// Gain on top of mpv's 100% volume (player_ui::set_volume), 1 when not boosted.
    pub volume_boost: State<f64>,
    pub video_frame: State<u64>,
    /// When the viewer last moved the mouse or pressed a key in the player; its controls show a
    /// while after (player_ui).
    pub player_active: State<std::time::Instant>,
    /// The player's open menu (subtitles, speed), if any.
    pub player_menu: State<Option<player_ui::Menu>>,
    pub fullscreen: State<bool>,
    /// The theme's layout: Netflix (top bar) or Stremio (sidebar).
    pub look: State<Look>,
    /// The theme in use: its id (a built-in's, or one of the viewer's own) and what it looks like.
    pub theme: State<(String, theme::Custom)>,
    /// The nav style the theme editor is trying out: the real top bar or sidebar shows it until
    /// the editor closes.
    pub nav_draft: State<Option<String>>,
    /// Freya's built-in widget colours, following the theme.
    pub widgets: State<Theme>,
    /// A downloaded update waiting for a restart.
    pub update: State<Option<update::Ready>>,
    /// Space the system's bars and the camera cutout cover (top, right, bottom, left), Android only.
    pub safe: State<Gaps>,
    /// Friends and Watch Together.
    pub social: social::Social,
    /// This device's downloads (downloads.rs), and what wakes their queue.
    pub downloads: State<Vec<downloads::Download>>,
    pub downloads_wake: Arc<tokio::sync::Notify>,
    /// A video a title page should play once it opens (the Downloads page's Play).
    pub autoplay_video: State<Option<String>>,
}

impl Ctx {
    /// The id of the profile in use.
    pub fn profile(&self) -> String {
        self.profile.peek().clone()
    }

    pub fn is_main(&self) -> bool {
        *self.profile.peek() == self.main
    }

    /// Whether the profile in use may install, remove and reorder addons (the main one always may).
    pub fn can_addons(&self) -> bool {
        self.is_main() || self.me.peek().manage_addons
    }

    /// Shows "Who's watching?" (Switch profile).
    pub fn lock(&self) {
        // Playback stops first: the player sits on top of everything and takes the keys.
        if let Some(p) = self.player.peek().clone() {
            let _ = p.send(player::ToPlayer::Stop);
        }
        let mut locked = self.locked;
        locked.set(true);
    }

    /// Makes `id` the profile in use and leaves "Who's watching?": its theme, Home rows and
    /// everything pages read are its own from here on.
    pub fn enter_profile(&self, id: &str) {
        let Some(info) = profiles::get(&self.store, &self.main, id) else { return };
        let (mut profile, mut me, mut locked) = (self.profile, self.me, self.locked);
        let changed = self.profile() != id;
        me.set(info);
        if changed {
            profile.set(id.to_owned());
            if let Err(e) = self.store.set_meta("active_profile", Some(id)) {
                crate::log!("saving the profile in use: {e}");
            }
            self.show_theme();
            let (mut rows, mut loading, mut new) = (self.rows, self.rows_loading, self.new_episodes);
            rows.set(vec![]);
            loading.set(true);
            new.set(Default::default());
            // The window's tasks: the gate that asked goes away at once, and its own would go with it.
            spawn_in_window(load_rows(self.clone()));
            spawn_in_window(library::find_new_episodes(self.clone()));
            // From "Who's watching?" (in the router); the sync loop runs above it and stays put.
            if let Some(router) = try_consume_context::<RouterContext>() {
                let _ = router.push(Route::Home);
            }
        }
        locked.set(false);
    }

    /// The profile list changed (edited here, or on another device): follow what it says about
    /// the profile in use, and leave a profile that was deleted.
    pub fn profiles_changed(&self) {
        let mut me = self.me;
        match profiles::get(&self.store, &self.main, &self.profile()) {
            Some(info) => {
                // A PIN it didn't have (set here just now, or on another device) is asked for at once.
                let new_pin = info.pin.is_some() && info.pin != me.peek().pin;
                me.set_if_modified(info.clone());
                if new_pin && profiles::needs_pin(&self.store, &self.main, &self.profile(), &info) {
                    self.lock();
                }
            }
            None => {
                self.enter_profile(&self.main.clone());
                self.lock();
            }
        }
    }

    /// Re-reads Continue Watching and Downloads into Home, leaving catalog rows as they are.
    pub fn refresh_local_rows(&self) {
        // A series watched today has no new episode any more (library::has_new_episode counts
        // only episodes out after the last watch): starting the new one, here or on another
        // device, takes its mark off.
        let mut new = self.new_episodes;
        let today = library::now() / 86_400;
        let seen: Vec<String> = new
            .peek()
            .iter()
            .filter(|id| self.store.get::<Option<library::WatchState>>(&self.profile(), "progress", id).ok().flatten().flatten().is_some_and(|s| s.updated / 86_400 >= today))
            .cloned()
            .collect();
        if !seen.is_empty() {
            new.with_mut(|mut n| n.retain(|id| !seen.contains(id)));
        }
        let mut rows = self.rows;
        let mut next = library::local_rows(&self.store, &self.profile());
        next.extend(rows.peek().iter().filter(|r| !r.id.starts_with("local/")).cloned());
        rows.set(next);
    }

    /// Every addon content comes from: the user's own, then the admin's when switched on.
    pub fn all_addons(&self) -> Vec<Addon> {
        with_admin_addons(&self.addons.read(), &self.admin_addons.read(), *self.admin_enabled.read())
    }

    /// Turns the server's admin addons on or off for this user, and syncs the choice.
    pub fn set_admin_enabled(&self, on: bool) {
        if !self.can_addons() {
            return;
        }
        if let Err(e) = self.store.put(&self.main, "settings", "admin_addons_enabled", &on) {
            crate::log!("saving setting: {e}");
        }
        let mut enabled = self.admin_enabled;
        enabled.set(on);
        spawn(load_rows(self.clone()));
        self.sync_soon();
    }

    /// The viewer's own themes by id, oldest first (deleting one writes `null`, so it can sync).
    pub fn custom_themes(&self) -> Vec<(String, theme::Custom)> {
        self.store.list::<Option<theme::Custom>>(&self.profile(), "themes").unwrap_or_default().into_iter().filter_map(|(id, t)| Some((id, t?))).collect()
    }

    /// Switches to a theme (a built-in's id, or one of the viewer's own) and syncs the choice.
    pub fn set_theme(&self, id: &str) {
        let (id, t) = theme::resolve(id, *self.look.peek(), |id| self.store.get::<Option<theme::Custom>>(&self.profile(), "themes", id).ok().flatten().flatten());
        // "look" too: versions before themes read only it, and get the theme's layout.
        if let Err(e) = self.store.put(&self.profile(), "settings", "theme", &id).and_then(|()| self.store.put(&self.profile(), "settings", "look", &t.layout)) {
            crate::log!("saving setting: {e}");
        }
        self.show_theme();
        self.sync_soon();
    }

    /// Saves one of the viewer's own themes (`None` deletes it) and syncs it; the app follows if it's the one in use.
    pub fn save_theme(&self, id: &str, t: Option<&theme::Custom>) {
        if let Err(e) = self.store.put(&self.profile(), "themes", id, &t) {
            crate::log!("saving theme: {e}");
        }
        if self.theme.peek().0 == id {
            match t {
                // Its layout may have changed.
                Some(_) => self.set_theme(id),
                None => self.set_theme(""),
            }
        }
        self.sync_soon();
    }

    /// Applies the saved theme (after a change here, or one synced from another device).
    pub fn show_theme(&self) {
        let (id, t) = saved_theme(&self.store, &self.profile());
        let (mut look, mut current, mut widgets) = (self.look, self.theme, self.widgets);
        if *current.peek() != (id.clone(), t.clone()) {
            let p = theme::palette_for(&id, &t);
            theme::set_palette(p);
            widgets.set(theme::widgets(&p));
            look.set_if_modified(t.layout);
            current.set((id, t));
        }
    }

    /// Makes Relix's window fullscreen, or back.
    pub fn toggle_fullscreen(&self) {
        // The web build: the browser's Fullscreen API for the whole page.
        #[cfg(target_os = "emscripten")]
        crate::web::toggle_fullscreen();
        #[cfg(not(target_os = "emscripten"))]
        {
            use freya::winit::window::Fullscreen;
            let mut fullscreen = self.fullscreen;
            // The window decides: it may have left fullscreen through the system (a shortcut, the compositor).
            Platform::get().with_window(Platform::window_id(), move |w| {
                let on = w.fullscreen().is_none();
                w.set_fullscreen(on.then_some(Fullscreen::Borderless(None)));
                fullscreen.set(on);
            });
        }
    }

    /// Shows a player full-window; called with the mpv the player hands over.
    pub fn show_video(&self, mpv: std::sync::Arc<crate::mpv::Mpv>, ready: std::sync::mpsc::Sender<()>, overlay: player::Overlay) {
        // A player that already stopped (a dead link fails fast) hands over its mpv too late to show.
        // Its destroy waits on mpv's threads, so it goes off the UI thread.
        if self.player.peek().is_none() {
            #[cfg(not(target_os = "emscripten"))]
            std::thread::spawn(move || drop(mpv));
            return;
        }
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut frame = self.video_frame;
        spawn_in_window(async move {
            while rx.recv().await.is_some() {
                *frame.write() += 1;
            }
        });
        let video = Rc::new(video::VideoRenderer::new(mpv, ready, move || {
            let _ = tx.send(());
        }));
        let (mut now, mut status) = (self.now_playing, self.player_status);
        status.set(player::Status::default());
        let mut boost = self.volume_boost;
        boost.set(1.);
        let (mut active, mut menu) = (self.player_active, self.player_menu);
        active.set(std::time::Instant::now());
        menu.set(None);
        // The subtitle delay last set for this stream: a file's subtitles are off by the same amount.
        if let Some(delay) = self.store.meta(&player_ui::sub_delay_key(&overlay.stream)).ok().flatten().and_then(|d| d.parse::<f64>().ok()) {
            let _ = video.mpv().set_property("sub-delay", delay);
        }
        let shared_intro = Rc::new(std::cell::Cell::new(None));
        if !overlay.video_id.is_empty() {
            let (http, url, cell) = (self.http.clone(), sync::server_url(&format!("/intros/{}", overlay.video_id)), shared_intro.clone());
            spawn_in_window(async move {
                if let Ok(i) = sync::call::<(), relix_proto::intro::Intro>(&http, url, None, None).await {
                    cell.set(Some((i.start, i.end)));
                }
            });
        }
        now.set(Some(NowPlaying {
            video,
            stream: overlay.stream,
            video_id: overlay.video_id,
            shared_intro,
            title: overlay.title,
            episode: overlay.episode,
            has_next: overlay.has_next,
            logo: overlay.logo,
            background: overlay.background,
        }));
    }

    /// Esc while playing: leave fullscreen first, then stop.
    pub fn player_escape(&self) {
        crate::log!("player: Esc");
        let (mut fullscreen, player) = (self.fullscreen, self.player.peek().clone());
        #[cfg(target_os = "emscripten")]
        {
            let _ = &mut fullscreen;
            if let Some(p) = player {
                let _ = p.send(player::ToPlayer::Stop);
            }
            return;
        }
        #[cfg(not(target_os = "emscripten"))]
        Platform::get().with_window(Platform::window_id(), move |w| {
            if w.fullscreen().is_some() {
                w.set_fullscreen(None);
                fullscreen.set(false);
            } else if let Some(p) = player {
                let _ = p.send(player::ToPlayer::Stop);
            }
        });
    }

    /// Asks the sync loop to run soon (no-op when signed out).
    /// The animated titles this profile turned off (Settings > Features).
    pub fn tmdb_hide(&self) -> tmdb::Hide {
        let on = |key| self.store.get::<bool>(&self.profile(), "settings", key).ok().flatten().unwrap_or(false);
        tmdb::Hide { animation: on("hide_animation"), anime: on("hide_anime") }
    }

    /// The viewer's playback preferences (a synced setting).
    /// This device's NVIDIA RTX video choices (Settings, Windows only).
    pub fn rtx(&self) -> player::Rtx {
        let on = |key| self.store.meta(key).ok().flatten().is_some();
        player::Rtx { vsr: on("rtx_vsr"), hdr: on("rtx_hdr") }
    }

    pub fn player_prefs(&self) -> player::Prefs {
        self.store.get(&self.profile(), "settings", "player").ok().flatten().unwrap_or_default()
    }

    pub fn save_player_prefs(&self, prefs: &player::Prefs) {
        match self.store.put(&self.profile(), "settings", "player", prefs) {
            Ok(()) => self.sync_soon(),
            Err(e) => crate::log!("saving player settings: {e}"),
        }
    }

    pub fn sync_soon(&self) {
        self.sync.notify_one();
        social::wake();
    }

    /// Persists the account's addon list and rebuilds Home's rows from it. Nothing happens for a
    /// profile that may not manage addons (the Addons page shows it no controls either).
    pub fn save_addons(&self, addons: Vec<Addon>) {
        if self.can_addons() {
            self.write_addons(addons);
        }
    }

    fn write_addons(&self, addons: Vec<Addon>) {
        let mut this = self.clone();
        if let Err(e) = self.store.put(&self.main, "addons", "list", &addons) {
            crate::log!("saving addons: {e}");
        }
        self.sync_soon();
        this.addons.set(addons);
        spawn(load_rows(this));
    }
}

#[cfg(target_os = "emscripten")]
fn http_client() -> net::Client {
    net::Client::new()
}

/// The one HTTP client for addons, sync and updates.
#[cfg(not(target_os = "emscripten"))]
fn http_client() -> net::Client {
    net::Client::new(http_client_native())
}

#[cfg(not(target_os = "emscripten"))]
fn http_client_native() -> reqwest::Client {
    // No overall timeout: the sync event stream and update downloads run long. The read timeout
    // still ends a stalled one (the server sends keep-alives every 15s).
    let builder = reqwest::Client::builder().connect_timeout(std::time::Duration::from_secs(10)).read_timeout(std::time::Duration::from_secs(30));
    // The system certificate check needs a Java helper on Android; Mozilla's roots ship inside instead.
    #[cfg(target_os = "android")]
    let builder = builder.tls_certs_only(webpki_root_certs::TLS_SERVER_ROOT_CERTS.iter().filter_map(|c| reqwest::Certificate::from_der(c).ok()));
    builder.build().expect("HTTP client")
}

/// Where to load an image from. The web build can only read images from hosts that allow it, so
/// art from others (metahub) comes through the Relix server's relay (`/img`); TMDB allows it.
pub fn image_url(u: &str) -> Option<url::Url> {
    let url = url::Url::parse(u).ok()?;
    #[cfg(target_os = "emscripten")]
    if url.host_str() != Some("image.tmdb.org") {
        return url::Url::parse_with_params(&sync::server_url("/img"), [("u", u)]).ok();
    }
    Some(url)
}

/// A JSON request that gives up after 20s, so a stalled addon can't hold a screen forever.
/// Errors never carry the URL: addon URLs can hold debrid keys, and errors end up in logs.
pub async fn get<T: serde::de::DeserializeOwned>(http: net::Client, url: String) -> Result<T, String> {
    http.get_json(&url, &[]).await
}

fn app() -> impl IntoElement {
    let store = use_hook(|| Rc::new(Store::open(&data_dir().join("relix.db")).expect("open database")));
    let main = use_hook(|| {
        let first = store.profiles().ok().and_then(|p| p.into_iter().next());
        first.unwrap_or_else(|| store.create_profile("Me").expect("create profile")).id
    });
    // The profile this device last used, and whether "Who's watching?" comes first.
    let (profile, me, locked) = use_hook(|| profiles::start(&store, &main));
    let saved = use_hook(|| {
        let saved = saved_theme(&store, &profile);
        theme::set_palette(theme::palette_for(&saved.0, &saved.1));
        saved
    });
    let widgets = use_init_theme(|| theme::widgets(&theme::theme()));
    let look = use_state(|| saved.1.layout);
    let current_theme = use_state(|| saved.clone());
    let nav_draft = use_state(|| None);
    let saved = store.get::<Vec<Addon>>(&main, "addons", "list").ok().flatten();
    let addons = use_state(|| saved.clone().unwrap_or_default());
    let rows = use_state(Vec::<Row>::new);
    let new_episodes = use_state(std::collections::HashSet::new);
    let rows_loading = use_state(|| true);
    let autoplay_title = use_state(|| None);
    let sync_status = use_state(String::new);
    let player = use_state(|| None);
    let now_playing = use_state(|| None);
    let player_status = use_state(player::Status::default);
    let play_session = use_state(|| 0u8);
    let volume_boost = use_state(|| 1.);
    let video_frame = use_state(|| 0);
    let player_active = use_state(std::time::Instant::now);
    let player_menu = use_state(|| None);
    let fullscreen = use_state(|| false);
    let admin_addons = use_state(|| {
        let cached = store.meta("admin_addons").ok().flatten();
        cached.and_then(|a| serde_json::from_str(&a).ok()).unwrap_or_default()
    });
    let admin_enabled =
        use_state(|| store.get::<bool>(&main, "settings", "admin_addons_enabled").ok().flatten().unwrap_or(true));
    let (profile, me, locked) = (use_state(|| profile.clone()), use_state(|| me.clone()), use_state(|| locked));
    let social = social::Social::new();
    let ctx = use_provide_context(|| Ctx {
        // No overall timeout: the sync event stream and update downloads run long. The read timeout
        // still ends a stalled one (the server sends keep-alives every 15s).
        http: http_client(),
        store: store.clone(),
        profile,
        main,
        me,
        locked,
        addons,
        admin_addons,
        admin_enabled,
        rows,
        new_episodes,
        rows_loading,
        autoplay_title,
        sync: Arc::default(),
        sync_status,
        player,
        now_playing,
        player_status,
        play_session,
        volume_boost,
        video_frame,
        player_active,
        player_menu,
        fullscreen,
        look,
        theme: current_theme,
        nav_draft,
        widgets,
        update: use_state(|| None),
        safe: use_state(Gaps::default),
        social,
        downloads: use_state(|| downloads::load(&store)),
        downloads_wake: Arc::default(),
        autoplay_video: use_state(|| None),
    });

    use_hook({
        let ctx = ctx.clone();
        move || {
            spawn(update::check(ctx.clone()));
            spawn(library::find_new_episodes(ctx.clone()));
            spawn(social::run(ctx.clone()));
            #[cfg(not(target_os = "emscripten"))]
            if downloads::supported() {
                spawn(downloads::run(ctx.clone()));
            }
            spawn(sync::run(ctx));
        }
    });
    use_hook(move || {
        spawn(async move {
            match saved {
                Some(_) => load_rows(ctx).await,
                None => install_defaults(&ctx).await,
            }
        });
    });

    // `--route /title/movie/tt1375666` opens a screen directly, for development.
    let initial = std::env::args()
        .skip_while(|a| a != "--route")
        .nth(1)
        .and_then(|r| r.parse::<Route>().inspect_err(|e| crate::log!("--route {r}: {e}")).ok())
        .unwrap_or(Route::Home);
    Router::<Route>::new(move || RouterConfig::default().with_initial_path(initial.clone()))
}

async fn install_defaults(ctx: &Ctx) {
    let mut addons = vec![];
    for url in DEFAULT_ADDONS {
        let url = manifest_url(url).unwrap();
        match get::<Manifest>(ctx.http.clone(), url.to_string()).await {
            Ok(manifest) => addons.push(Addon { manifest_url: url, manifest }),
            Err(e) => crate::log!("manifest {url}: {e}"),
        }
    }
    // Whoever's profile is up: a new install needs its addons.
    ctx.write_addons(addons);
}

/// `a` and `b` as one list, an item of each in turn; what's left of the longer one follows.
fn take_turns<T>(a: Vec<T>, b: Vec<T>) -> Vec<T> {
    let (mut a, mut b) = (a.into_iter(), b.into_iter());
    let mut out = vec![];
    loop {
        match (a.next(), b.next()) {
            (None, None) => return out,
            (x, y) => out.extend(x.into_iter().chain(y)),
        }
    }
}

/// The theme the profile saved: "theme" names it; before themes there was only "look", the layout.
fn saved_theme(store: &Store, profile: &str) -> (String, theme::Custom) {
    let look = store.get::<Look>(profile, "settings", "look").ok().flatten().unwrap_or(Look::Netflix);
    let id = store.get::<String>(profile, "settings", "theme").ok().flatten().unwrap_or_default();
    theme::resolve(&id, look, |id| store.get::<Option<theme::Custom>>(profile, "themes", id).ok().flatten().flatten())
}

/// Rebuilds Home's rows: one per home catalog, in addon order, each filled as its catalog answers.
pub async fn load_rows(mut ctx: Ctx) {
    // Runs overlap (addons change, sync, Try again); only the newest one touches the rows.
    static LATEST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let run = LATEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let current = || LATEST.load(std::sync::atomic::Ordering::Relaxed) == run;
    ctx.rows_loading.set(true);
    let addons = ctx.all_addons();
    let mut rows = library::local_rows(&ctx.store, &ctx.profile());
    let mut set = JoinSet::new();
    // Recommendations from what this profile watched, then TMDB's trending titles, then every
    // addon's home catalogs. Titles already watched or saved are left out of recommendations.
    if tmdb::enabled() {
        let taste = library::taste(&ctx.store, &ctx.profile());
        let (seen, hidden) = (std::sync::Arc::new(taste.seen), std::sync::Arc::new(taste.hidden));
        let keep = |out: &std::collections::HashSet<String>, metas: Vec<MetaPreview>| metas.into_iter().filter(|m| !out.contains(&m.id)).collect::<Vec<_>>();
        let hide = ctx.tmdb_hide();
        // One For You row, movies and series taking turns; a type joins once two of its titles were liked.
        let picked = ["movie", "series"].map(|kind| {
            // shortcut: the 8 most recent titles of a type make the taste; weigh older ones in if it feels narrow.
            let liked: Vec<tmdb::Seed> = taste.seeds.iter().filter(|(s, _)| s.kind == kind).take(8).map(|(s, _)| s.clone()).collect();
            let seeds: Vec<tmdb::Seed> = if liked.len() < 2 { vec![] } else { liked.into_iter().chain(taste.avoid.iter().filter(|s| s.kind == kind).cloned()).collect() };
            (kind, seeds)
        });
        if picked.iter().any(|(_, seeds)| !seeds.is_empty()) {
            let id = "tmdb/for-you".to_owned();
            rows.push(Row { id: id.clone(), title: "For You".into(), metas: vec![], progress: vec![], loading: true, next: None });
            let (http, seen) = (ctx.http.clone(), seen.clone());
            set.spawn(async move {
                let [(_, movies), (_, series)] = &picked;
                let (movies, series) = tokio::join!(tmdb::for_you(&http, "movie", movies, hide), tmdb::for_you(&http, "series", series, hide));
                let found = match (movies, series) {
                    (Err(e), Err(_)) => Err(e),
                    (movies, series) => Ok(keep(&seen, take_turns(movies.unwrap_or_default(), series.unwrap_or_default()))),
                };
                (id, found)
            });
        }
        for (kind, title) in [("movie", "Trending Movies"), ("series", "Trending Series")] {
            let id = format!("tmdb/trending/{kind}");
            rows.push(Row { id: id.clone(), title: title.into(), metas: vec![], progress: vec![], loading: true, next: None });
            let (http, hidden) = (ctx.http.clone(), hidden.clone());
            set.spawn(async move { (id, tmdb::trending(&http, kind, hide).await.map(|m| keep(&hidden, m))) });
        }
    }
    for addon in &addons {
        for c in addon.manifest.home_catalogs() {
            let name = c.name.clone().unwrap_or_else(|| c.id.clone());
            let kind = match c.r#type.as_str() {
                "movie" => "Movies".to_owned(),
                "series" => "Series".to_owned(),
                other => other.to_owned(),
            };
            let id = format!("{}/{}/{}", addon.manifest.id, c.r#type, c.id);
            let req = ResourceRequest::new("catalog", &c.r#type, &c.id);
            let next = c.supports("skip").then(|| (addon.clone(), req.clone()));
            rows.push(Row { id: id.clone(), title: format!("{name} {kind}"), metas: vec![], progress: vec![], loading: true, next });
            let url = req.url(addon);
            let http = ctx.http.clone();
            set.spawn(async move { (id, get::<CatalogResponse>(http, url).await.map(|r| r.metas).map_err(|e| e.to_string())) });
        }
    }
    // Home shows what each row had last time at once; fresh answers replace it as they arrive.
    let cached: std::collections::HashMap<String, Vec<MetaPreview>> =
        ctx.store.meta(HOME_CACHE).ok().flatten().and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default();
    for row in rows.iter_mut().filter(|r| r.loading) {
        if let Some(metas) = cached.get(&row.id).filter(|m| !m.is_empty()) {
            row.metas = metas.clone();
            row.loading = false;
        }
    }
    ctx.rows.set(rows);
    while let Some(joined) = set.join_next().await {
        if !current() {
            return;
        }
        let Ok((id, res)) = joined else { continue };
        // Rows may have been rebuilt meanwhile, so find ours by id.
        let Some(i) = ctx.rows.peek().iter().position(|r| r.id == id) else { continue };
        match res {
            Ok(metas) if !metas.is_empty() => {
                let mut rows = ctx.rows.write();
                rows[i].metas = metas;
                rows[i].loading = false;
            }
            // Failed or empty: last time's titles stay; a row with none goes rather than sit blank.
            res => {
                if let Err(e) = res {
                    crate::log!("catalog {id}: {e}");
                }
                let mut rows = ctx.rows.write();
                if rows[i].metas.is_empty() {
                    rows.remove(i);
                } else {
                    rows[i].loading = false;
                }
            }
        }
    }
    ctx.rows_loading.set(false);
    let rows = ctx.rows.peek();
    let keep: std::collections::HashMap<&str, &Vec<MetaPreview>> =
        rows.iter().filter(|r| !r.id.starts_with("local/") && !r.metas.is_empty()).map(|r| (r.id.as_str(), &r.metas)).collect();
    if let Err(e) = serde_json::to_string(&keep).map_err(|e| e.to_string()).and_then(|j| ctx.store.set_meta(HOME_CACHE, Some(&j)).map_err(|e| e.to_string())) {
        crate::log!("saving Home: {e}");
    }
}

/// Where Home's last rows are kept (the store's meta table), for showing them at once next start.
const HOME_CACHE: &str = "home_rows";

// Rust 1.100 flags unreachable code inside Freya's `Routable` derive, not code of ours; the allow
// has to sit on a module, since the derive's impls are siblings of the enum.
pub use routes::Route;
#[allow(unreachable_code)]
mod routes {
    use super::*;

    #[derive(Routable, Clone, PartialEq, Debug)]
    #[rustfmt::skip]
    pub enum Route {
        #[layout(Shell)]
            #[route("/")]
            Home,
            #[route("/title/:kind/:id")]
            Detail { kind: String, id: String },
            #[route("/addons")]
            Addons,
            #[route("/search")]
            Search,
            #[route("/browse/:kind")]
            Browse { kind: String },
            #[route("/browse/:kind/:catalog")]
            BrowseCatalog { kind: String, catalog: usize },
            #[route("/account")]
            Account,
            #[route("/my-list")]
            MyList,
            #[route("/downloads")]
            Downloads,
            #[route("/settings")]
            Settings,
            #[route("/theme/:id")]
            ThemeEditor { id: String },
            #[route("/friends")]
            Friends,
            #[route("/similar/:kind/:id")]
            Similar { kind: String, id: String },
    }
}

/// "Relix x.y.z is ready · Restart", bottom-right, once an update has downloaded.
fn update_banner(ready: &update::Ready) -> Rect {
    let restart = {
        let ready = ready.clone();
        move |()| update::apply_in_background(ready.clone())
    };
    rect()
        .position(Position::new_absolute().right(24.).bottom(24.))
        .horizontal()
        .cross_align(Alignment::Center)
        .spacing(16.)
        .padding(Gaps::new(12., 12., 12., 20.))
        .corner_radius(8.)
        .background(theme::theme().surface)
        .child(label().text(format!("Relix {} is ready", ready.version)).font_size(15.))
        .child(focus::Focusable::new(home::button(if cfg!(target_os = "android") { "Install" } else { "Restart" }, theme::theme().primary.0, theme::theme().primary.1), restart))
}

#[derive(PartialEq)]
struct Shell;

/// The part of a page's key that remounts it when the look or layout changes. While a title plays
/// (`session` not 0) it stays as it was: the page's playback task (detail.rs) writes to the page's
/// state, which a remount drops, and Android turns the screen for the video and back after it.
fn layout_key(held: &mut String, now: String, session: u8) -> String {
    if session == 0 || held.is_empty() {
        *held = now;
    }
    held.clone()
}

/// What a key does: F11 fullscreen, arrows move focus, Esc backs out; while video plays they go
/// to the player. Gamepads (gamepad.rs) send the same keys.
fn handle_key(ctx: &Ctx, registry: &Registry, mut nav_sheet: State<bool>, key: &Key) {
    // Android's Back button (phones and TV remotes) does what Esc does.
    let key = if *key == Key::Named(NamedKey::BrowserBack) { &Key::Named(NamedKey::Escape) } else { key };
    // F11 toggles fullscreen anywhere, like Stremio.
    if *key == Key::Named(NamedKey::F11) {
        ctx.toggle_fullscreen();
        return;
    }
    // "Who's watching?": arrows move between its buttons; there is no page to go back to. Keys
    // here aren't the profile being used (that would let it skip its PIN).
    if *ctx.locked.peek() {
        match *key {
            // From a PIN back to the profiles; on the profiles, Android leaves the app.
            Key::Named(NamedKey::Escape) => {
                if !profiles::gate_back() {
                    #[cfg(target_os = "android")]
                    android_to_background();
                }
            }
            Key::Named(NamedKey::ArrowUp) => drop(registry.navigate(Dir::Up, false)),
            Key::Named(NamedKey::ArrowDown) => drop(registry.navigate(Dir::Down, false)),
            Key::Named(NamedKey::ArrowLeft) => drop(registry.navigate(Dir::Left, false)),
            Key::Named(NamedKey::ArrowRight) => drop(registry.navigate(Dir::Right, false)),
            _ => {}
        }
        return;
    }
    profiles::touch(&ctx.profile());
    // Back (or Esc) closes the phone's side menu before anything else.
    if *key == Key::Named(NamedKey::Escape) && *nav_sheet.peek() {
        nav_sheet.set(false);
        return;
    }
    // Typing in the party's chat: keys are the text field's; Esc closes the panel.
    if ctx.player.peek().is_some() && *ctx.social.chat_open.peek() && registry.typing() {
        if *key == Key::Named(NamedKey::Escape) {
            let mut open = ctx.social.chat_open;
            open.set(false);
        }
        return;
    }
    // While video plays, keys go to the player; Esc it doesn't use (to close its controls) stops it.
    if ctx.player.peek().is_some() {
        if !player_ui::key(ctx, registry, key) && *key == Key::Named(NamedKey::Escape) {
            ctx.player_escape();
        }
        return;
    }
    let dir = match *key {
        Key::Named(NamedKey::ArrowUp) => Dir::Up,
        Key::Named(NamedKey::ArrowDown) => Dir::Down,
        Key::Named(NamedKey::ArrowLeft) => Dir::Left,
        Key::Named(NamedKey::ArrowRight) => Dir::Right,
        // Esc leaves fullscreen first, then goes back.
        Key::Named(NamedKey::Escape) if *ctx.fullscreen.peek() => {
            ctx.toggle_fullscreen();
            return;
        }
        Key::Named(NamedKey::Escape) => {
            let router = RouterContext::get();
            if router.can_go_back() {
                router.go_back();
            } else {
                #[cfg(target_os = "android")]
                android_to_background();
            }
            return;
        }
        _ => return,
    };
    registry.navigate(dir, false);
}

impl Component for Shell {
    fn render(&self) -> impl IntoElement {
        let registry = use_provide_context(Registry::default);
        let ctx = use_consume::<Ctx>();
        // The window's size: narrow windows tighten the nav, phones get their own layout.
        let size = *Platform::get().current_window().root_size.read();
        let phone = theme::is_phone_size(size.width, size.height);
        theme::set_phone(phone);
        let safe = *ctx.safe.read();
        let playing = ctx.player.read().is_some();
        // The phone's side menu (home::NavSheet), opened from its top bar.
        let nav_sheet = use_state(|| false);
        let update = ctx.update.read().clone();
        // The Liquid Glass theme turns to glass once the first frame has shown a GPU draws the
        // window (glass.rs); pages remount then, as for a change of theme.
        let gpu = use_state(|| false);
        #[cfg(not(target_os = "emscripten"))]
        let gpu_probe = use_hook(|| {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let mut gpu = gpu;
            spawn(async move {
                while let Some(found) = rx.recv().await {
                    gpu.set(found);
                }
            });
            tx
        });
        let look = format!("{}-{:?}-{}", ctx.profile.read(), ctx.theme.read(), gpu.read());
        let locked = *ctx.locked.read();
        // A PIN profile left alone past "Ask for PIN again" goes back to "Who's watching?".
        use_hook({
            let ctx = ctx.clone();
            move || {
                spawn(async move {
                    loop {
                        crate::net::sleep(std::time::Duration::from_secs(20)).await;
                        if ctx.player.peek().is_some() {
                            // Watching counts as using it.
                            profiles::touch(&ctx.profile());
                        } else if !*ctx.locked.peek() && profiles::idle_out(&ctx.store, &ctx.profile(), &ctx.me.peek()) {
                            ctx.lock();
                        }
                    }
                });
            }
        });
        // Phones have bottom tabs in both looks.
        let sidebar = theme::theme().sidebar && !phone;
        let route = RouterContext::get().current::<Route>().to_string();
        let keys = ctx.clone();
        // Discord "Now watching" follows what plays (only when the build has a Discord app id).
        let presence = use_hook(discord::start);
        // Another launch asked for this window: bring it forward (Wayland only flashes it).
        use_hook(|| {
            let Some(mut rx) = instance::SHOW.lock().unwrap().take() else { return };
            spawn(async move {
                while rx.recv().await.is_some() {
                    #[cfg(not(target_os = "emscripten"))]
                    Platform::get().with_window(Platform::window_id(), |w| {
                        w.set_minimized(false);
                        w.focus_window();
                        w.request_user_attention(Some(freya::winit::window::UserAttentionType::Informational));
                    });
                }
            });
        });
        use_side_effect({
            let ctx = ctx.clone();
            move || {
                let watching = ctx.now_playing.read().clone().map(|np| discord::Watching {
                    title: np.title,
                    episode: np.episode,
                    image: np.logo.or(np.background),
                });
                if let Some(tx) = &presence {
                    let _ = tx.send(watching);
                }
                // Friends see it too (social::send_presence follows the privacy settings).
                social::send_presence(&ctx);
            }
        });
        // Android's Back arrives from the activity (MainActivity.kt); it does what Esc does.
        #[cfg(target_os = "android")]
        use_hook({
            let (ctx, registry) = (ctx.clone(), registry.clone());
            move || {
                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
                let _ = BACK.set(tx);
                spawn(async move {
                    while rx.recv().await.is_some() {
                        handle_key(&ctx, &registry, nav_sheet, &Key::Named(NamedKey::BrowserBack));
                    }
                });
            }
        });
        #[cfg(target_os = "android")]
        use_side_effect({
            let (player, session) = (ctx.player, ctx.play_session);
            // Through a next-episode lookup too, when no player is up for a moment.
            move || android_playing(player.read().is_some() || *session.read() == 1)
        });
        // Android tells a NativeActivity nothing when its bars move (rotation, a cutout), so this checks.
        #[cfg(target_os = "android")]
        use_hook({
            let mut safe = ctx.safe;
            move || {
                let window = Platform::get().current_window();
                spawn(async move {
                    loop {
                        if let Some((t, r, b, l)) = android_insets() {
                            let scale = *window.scale_factor.peek() as f32;
                            let gaps = Gaps::new(t as f32 / scale, r as f32 / scale, b as f32 / scale, l as f32 / scale);
                            if *safe.peek() != gaps {
                                safe.set(gaps);
                            }
                        }
                        crate::net::sleep(std::time::Duration::from_millis(500)).await;
                    }
                });
            }
        });
        use_hook({
            let (ctx, registry) = (ctx.clone(), registry.clone());
            move || {
                let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
                // The web build has one thread (and no gamepads yet).
                #[cfg(not(target_os = "emscripten"))]
                std::thread::spawn(move || gamepad::run(tx));
                spawn(async move {
                    while let Some(pad) = rx.recv().await {
                        match pad {
                            gamepad::Pad::Key(key) => handle_key(&ctx, &registry, nav_sheet, &key),
                            gamepad::Pad::Press
                                if ctx.player.peek().is_some() && !registry.player_focused() =>
                            {
                                handle_key(&ctx, &registry, nav_sheet, &Key::Character(" ".into()))
                            }
                            gamepad::Pad::Press => drop(registry.press()),
                        }
                    }
                });
            }
        });
        let active = home::active_link(&RouterContext::get().current::<Route>());
        // Every screen fades and rises in; the key replays it on each navigation and remounts
        // pages when the look or layout changes, so they redraw in the new colours and sizes.
        // Turning a phone remounts too: pages size some things (the hero) by the window's height.
        let sideways = phone && size.width > size.height;
        let held = use_hook(|| Rc::new(std::cell::RefCell::new(String::new())));
        let layout = layout_key(&mut held.borrow_mut(), format!("{look}-{phone}-{sideways}"), *ctx.play_session.read());
        let page = motion::FadeIn::page(Outlet::<Route>::new()).key(format!("{route}-{layout}"));
        let body = if phone {
            // Inside the system bars: the page with its top bar over it, then the tabs.
            rect()
                .expanded()
                .padding(safe)
                .content(Content::Flex)
                .maybe(playing, |el| el.height(Size::px(0.)).overflow(Overflow::Clip))
                .child(
                    rect()
                        .width(Size::fill())
                        .height(Size::flex(1.))
                        .child(page)
                        .maybe(!playing, |el| el.child(home::phone_top_bar(active, nav_sheet, &ctx.me.read()).layer(Layer::OverlayLevel(2)))),
                )
                .maybe(!playing, |el| el.child(home::tab_bar(active)))
        } else {
            rect()
                .expanded()
                .padding(Gaps::new(0., 0., 0., if sidebar { home::sidebar_w(&ctx) } else { 0. }))
                // Under the player the page stays alive (it runs playback) but is clipped away, so
                // Freya skips painting it on every video frame.
                .maybe(playing, |el| el.height(Size::px(0.)).overflow(Overflow::Clip))
                .child(page)
                // Stremio's search bar tops every page but Search, which has its own field.
                .maybe(sidebar && !playing && route != Route::Search.to_string(), |el| {
                    el.child(home::top_bar(&ctx).layer(Layer::OverlayLevel(2)))
                })
        };
        rect()
            .expanded()
            .on_global_key_down({
                let registry = registry.clone();
                move |e: Event<KeyboardEventData>| handle_key(&keys, &registry, nav_sheet, &e.key)
            })
            .on_global_pointer_up({
                let ctx = ctx.clone();
                move |_| {
                    if !*ctx.locked.peek() {
                        profiles::touch(&ctx.profile());
                    }
                }
            })
            .background(theme::theme().bg)
            .color(Color::WHITE)
            .map(Some(()), |el, ()| {
                #[cfg(not(target_os = "emscripten"))]
                let el = el.child(glass::probe(gpu_probe.clone()));
                el
            })
            .child(if locked { rect().expanded().padding(safe).child(profiles::Gate) } else { body })
            .maybe(!locked && !playing && !phone, |el| {
                el.child(if sidebar { home::sidebar(active, &ctx) } else { home::nav(active, &ctx, size.width < 1000.) }.layer(Layer::OverlayLevel(2)))
            })
            // The Netflix look has it in its top bar (home::nav).
            .maybe(!locked && phone && !playing && *nav_sheet.read(), |el| {
                el.child(home::NavSheet { open: nav_sheet, active, top: safe.top(), left: safe.left() })
            })
            .maybe(!locked && !playing && !phone && sidebar, |el| {
                el.child(home::ProfileButton { active: matches!(active, Some(home::NavLink::Account | home::NavLink::Settings)), rail: true })
            })
            .maybe_child(
                update
                    .filter(|_| !playing)
                    .map(|ready| update_banner(&ready).layer(Layer::OverlayLevel(2))),
            )
            .maybe_child(
                together::invite_toast(&ctx)
                    .filter(|_| !playing && !locked)
                    .map(|t| t.layer(Layer::OverlayLevel(2))),
            )
            .maybe_child(
                (!playing && !locked && ctx.social.party.read().is_none() && drive::enabled())
                    .then(|| ctx.social.hosted_drive_file.read().clone())
                    .flatten()
                    .map(|(id, title)| {
                        rect()
                            .position(Position::new_absolute().right(24.).bottom(100.))
                            .layer(Layer::OverlayLevel(2))
                            .child(together::DeleteFromDrive { file_id: id, title })
                    }),
            )
            // mpv draws over this; black keeps the page from flashing through while it starts and stops.
            .maybe(playing, |el| el.child(rect().position(Position::new_absolute().top(0.).left(0.)).width(Size::percent(100.)).height(Size::percent(100.)).layer(Layer::OverlayLevel(3)).child(player_ui::Player)))
    }
}

/// The player on screen: its video and what the controls show.
#[derive(Clone)]
pub struct NowPlaying {
    pub video: Rc<video::VideoRenderer>,
    pub stream: String,
    pub video_id: String,
    /// Intro times other viewers shared for this episode, used when its file has no intro chapter.
    pub shared_intro: Rc<std::cell::Cell<Option<(f64, f64)>>>,
    pub title: String,
    pub episode: String,
    pub has_next: bool,
    pub logo: Option<String>,
    pub background: Option<String>,
}

impl PartialEq for NowPlaying {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.video, &other.video)
    }
}

#[cfg(test)]
mod layout_tests {
    #[test]
    fn for_you_takes_movies_and_series_in_turn() {
        assert_eq!(super::take_turns(vec![1, 3, 5, 6], vec![2, 4]), [1, 2, 3, 4, 5, 6]);
        assert_eq!(super::take_turns(vec![], vec![7]), [7]);
    }

    #[test]
    fn a_playing_title_keeps_its_pages_layout_key() {
        let mut held = String::new();
        let mut key = |now: &str, session| super::layout_key(&mut held, now.to_owned(), session);
        assert_eq!(key("portrait", 0), "portrait");
        // Play turns the phone, the player closes, the phone turns back: no remount throughout.
        assert_eq!(key("landscape", 1), "portrait");
        assert_eq!(key("landscape", 2), "portrait");
        assert_eq!(key("portrait", 0), "portrait");
        // Turned by hand with nothing playing: the page follows.
        assert_eq!(key("landscape", 0), "landscape");
    }
}

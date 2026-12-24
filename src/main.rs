//! REVOLVE - a 2.5D cylindrical action-platformer.
//!
//! This file is the platform layer: command line, window, event loop and frame
//! pacing. The game itself lives in [`app::App`].

// A windowed release build should not open a console on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod config;
mod diary;
mod engine;
mod game;
mod math;
mod state;
mod ui;

use app::{App, HostCmd, Options, Shot};
use config::Display;
use engine::renderer::{Renderer, save_png};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::PhysicalKey;
use winit::window::{Fullscreen, Window, WindowAttributes, WindowId};

const HELP: &str = "\
REVOLVE

  --autoplay             let the built-in climber play
  --dev                  F1-F7 toggle movement tech, F8 repairs, F9 clears
  --seed N               fix the seed for new climbs
  --stage N              practise stratum N (1-6) without touching your save
  --at Y                 start on the first ledge at height Y (metres)
  --day N                use the daily tower of day N, counted from 1970
  --foe NAME             practise on one enemy, or several if repeated:
                         Halberdier, Gargoyle, Turret, Sootcloak, Votary,
                         Binder, Imp, HollowWalker, Archer, Carillonneur or
                         FalseEmber

Playtesting:
  --playtest DIR         keep a log, and a picture every few seconds, in DIR

Verification:
  --headless             render offscreen, without a window, audio or saves
  --smoke-frames N       exit after N frames
  --scene NAME           title, strata, settings[1-3], loading, play, pause,
                         death, clear, shrine, mooring, ride, arrive, tower,
                         daily, ending
  --size WxH             render size
  --screenshot FILE      save the last headless frame as a PNG
";

/// Frames ignored when a smoke run reports its average frame time.
const SMOKE_WARMUP: u32 = 60;

#[derive(Default)]
struct Cli {
    options: Options,
    smoke_frames: Option<u32>,
    screenshot: Option<PathBuf>,
    playtest: Option<PathBuf>,
    size: Option<(u32, u32)>,
    at: Option<f32>,
    foes: Vec<game::stage::EnemyKind>,
    stage: Option<usize>,
    scene: Option<Shot>,
}

fn num<T: std::str::FromStr>(name: &str, v: &str) -> Result<T, String> {
    v.parse().map_err(|_| format!("{name}: bad number '{v}'"))
}

impl Cli {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self, String> {
        let mut cli = Cli::default();
        while let Some(a) = args.next() {
            let mut value = || args.next().ok_or(format!("{a} needs a value"));
            match a.as_str() {
                "--headless" => cli.options.headless = true,
                "--autoplay" => cli.options.autoplay = true,
                "--dev" => cli.options.dev = true,
                "--seed" => cli.options.seed = Some(num(&a, &value()?)?),
                "--smoke-frames" => cli.smoke_frames = Some(num(&a, &value()?)?),
                "--at" => cli.at = Some(num(&a, &value()?)?),
                "--day" => cli.options.day = Some(num(&a, &value()?)?),
                "--foe" => {
                    let name = value()?;
                    let foe = ron::from_str(&name).map_err(|_| format!("no enemy '{name}'"))?;
                    cli.foes.push(foe);
                }
                "--screenshot" => cli.screenshot = Some(value()?.into()),
                "--playtest" => cli.playtest = Some(value()?.into()),
                "--stage" => {
                    let n: usize = num(&a, &value()?)?;
                    if !(1..=game::stage::STAGE_COUNT).contains(&n) {
                        return Err("--stage must be between 1 and 6".into());
                    }
                    cli.stage = Some(n - 1);
                }
                "--scene" => {
                    cli.scene = Some(match value()?.as_str() {
                        "title" => Shot::Title,
                        "strata" => Shot::Strata,
                        "settings" | "settings1" => Shot::Settings(0),
                        "settings2" => Shot::Settings(1),
                        "settings3" => Shot::Settings(2),
                        "loading" => Shot::Loading,
                        "play" => Shot::Play,
                        "pause" => Shot::Pause,
                        "death" => Shot::Death,
                        "clear" => Shot::Clear,
                        "shrine" => Shot::Shrine,
                        "mooring" => Shot::Mooring,
                        "ride" => Shot::Ride,
                        "arrive" => Shot::Arrive,
                        "tower" => Shot::Tower,
                        "ending" => Shot::Ending,
                        "daily" => Shot::Daily,
                        other => return Err(format!("unknown scene '{other}'")),
                    })
                }
                "--size" => {
                    let v = value()?;
                    let (w, h) = v.split_once('x').ok_or("--size must look like 1280x720")?;
                    let (w, h) = (num(&a, w)?, num(&a, h)?);
                    if w == 0 || h == 0 || w > 8192 || h > 8192 {
                        return Err("--size must be between 1 and 8192".into());
                    }
                    cli.size = Some((w, h));
                }
                _ => return Err(format!("unknown option {a}\n\n{HELP}")),
            }
        }
        // Starting on a stratum implies playing it.
        let play = cli.stage.is_some() || cli.at.is_some() || !cli.foes.is_empty();
        if cli.scene.is_none() && play {
            cli.scene = Some(Shot::Play);
        }
        cli.options.practice = cli.scene.is_some();
        Ok(cli)
    }

    fn apply(&self, app: &mut App) {
        if let Some(scene) = self.scene {
            app.goto(scene, self.stage.unwrap_or(0));
        }
        if let Some(y) = self.at {
            app.teleport(y);
        }
        if !self.foes.is_empty() {
            app.send_for(&self.foes);
        }
    }
}

struct Host {
    cli: Cli,
    app: App,
    renderer: Option<Renderer>,
    window: Option<Arc<Window>>,
    last: Instant,
    /// When the next frame is due under a frame cap.
    due: Instant,
    frames: u32,
    /// Start of the smoke run's timing window.
    timing: Instant,
    cursor: bool,
    error: Option<String>,
}

fn fullscreen(d: &Display) -> Option<Fullscreen> {
    d.fullscreen.then_some(Fullscreen::Borderless(None))
}

/// Show the exe's own icon on the title bar and the taskbar. A window has none
/// until it is given one.
#[cfg(windows)]
fn with_icon(attrs: WindowAttributes, scale: f64) -> WindowAttributes {
    use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
    let icon = |side: f64| {
        let side = (side * scale).round() as u32;
        // 1 is the number `build.rs` gives it.
        winit::window::Icon::from_resource(1, Some((side, side).into())).ok()
    };
    attrs
        .with_window_icon(icon(16.0))
        .with_taskbar_icon(icon(32.0))
}

#[cfg(not(windows))]
fn with_icon(attrs: WindowAttributes, _: f64) -> WindowAttributes {
    attrs
}

impl Host {
    fn run_commands(&mut self, el: &ActiveEventLoop) {
        for c in std::mem::take(&mut self.app.commands) {
            let (Some(r), Some(w)) = (&mut self.renderer, &self.window) else {
                return;
            };
            match c {
                HostCmd::Upload(geo) => r.upload_stage(&geo),
                HostCmd::ApplyDisplay(d) => {
                    w.set_fullscreen(fullscreen(&d));
                    if !d.fullscreen {
                        let (x, y) = d.resolution;
                        let _ = w.request_inner_size(winit::dpi::PhysicalSize::new(x, y));
                    }
                    r.set_vsync(d.vsync);
                }
                HostCmd::Quit => el.exit(),
            }
        }
    }

    fn draw(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(0.1);
        self.last = now;
        let Some(r) = &self.renderer else { return };
        let (w, h) = r.size();
        let mut frame = self.app.frame(dt, w, h);
        self.run_commands(el);
        let want = self.app.wants_cursor();
        if let Some(win) = &self.window
            && want != self.cursor
        {
            win.set_cursor_visible(want);
            self.cursor = want;
        }
        if let Some(r) = &mut self.renderer
            && let Some(path) = self.app.diary.as_mut().and_then(|d| d.due())
        {
            r.snapshot(path);
        }
        if let Some(r) = &mut self.renderer
            && !r.render(&mut frame, &mut self.app.ui)
        {
            // Occluded or resizing: don't spin at full speed.
            std::thread::sleep(Duration::from_millis(8));
        }
        self.frames += 1;
        if self.frames == SMOKE_WARMUP {
            self.timing = Instant::now();
        }
        if self.cli.smoke_frames.is_some_and(|n| self.frames >= n) {
            el.exit();
        }
    }
}

impl ApplicationHandler for Host {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let d = self.app.settings.display.clone();
        let (w, h) = self.cli.size.unwrap_or(d.resolution);
        let attrs = Window::default_attributes()
            .with_title("REVOLVE")
            .with_min_inner_size(winit::dpi::PhysicalSize::new(640, 360))
            .with_inner_size(winit::dpi::PhysicalSize::new(w, h))
            .with_fullscreen(fullscreen(&d));
        let scale = el.primary_monitor().map_or(1.0, |m| m.scale_factor());
        let attrs = with_icon(attrs, scale);
        let made = el
            .create_window(attrs)
            .map_err(|e| format!("could not open a window: {e}"))
            .and_then(|w| {
                let w = Arc::new(w);
                let watched = self.cli.playtest.is_some();
                Renderer::for_window(w.clone(), d.vsync, watched).map(|r| (w, r))
            });
        match made {
            Ok((w, r)) => {
                self.window = Some(w);
                self.renderer = Some(r);
                self.cli.apply(&mut self.app);
                self.run_commands(el);
                self.last = Instant::now();
            }
            Err(e) => {
                self.error = Some(e);
                el.exit();
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let input = &mut self.app.input;
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => {
                if let Some(r) = &mut self.renderer {
                    r.resize(s.width, s.height);
                }
            }
            WindowEvent::Focused(false) => {
                input.release_all();
                if self.cli.smoke_frames.is_none() {
                    self.app.pause();
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(k) = event.physical_key {
                    input.key(k, event.state, event.repeat);
                }
            }
            WindowEvent::MouseInput { state, button, .. } => input.mouse_button(button, state),
            WindowEvent::CursorMoved { position, .. } => {
                input.mouse_move(position.x as f32, position.y as f32);
            }
            WindowEvent::RedrawRequested => self.draw(el),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let cap = self.app.settings.display.frame_cap;
        let now = Instant::now();
        if cap > 0 {
            if now < self.due {
                // Sleep through most of the gap, then poll for precision.
                let gap = self.due - now;
                el.set_control_flow(if gap > Duration::from_millis(2) {
                    ControlFlow::WaitUntil(self.due - Duration::from_millis(1))
                } else {
                    ControlFlow::Poll
                });
                return;
            }
            let period = Duration::from_secs_f64(1.0 / cap as f64);
            self.due = (self.due + period).max(now);
        }
        el.set_control_flow(ControlFlow::Poll);
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
}

/// Render without a window, through the same app and renderer.
fn run_headless(cli: Cli) -> Result<(), String> {
    let (w, h) = cli.size.unwrap_or((1280, 720));
    let mut r = Renderer::offscreen(w, h)?;
    let mut app = App::new(cli.options.clone());
    cli.apply(&mut app);
    let still = cli.scene == Some(Shot::Loading);
    for _ in 0..cli.smoke_frames.unwrap_or(60).max(1) {
        let mut frame = if still {
            app.loading_still(w, h)
        } else {
            app.frame(1.0 / 60.0, w, h)
        };
        for c in std::mem::take(&mut app.commands) {
            if let HostCmd::Upload(geo) = c {
                r.upload_stage(&geo);
            }
        }
        r.render(&mut frame, &mut app.ui);
    }
    // Reading back also proves the GPU finished every frame.
    let pixels = r.read_pixels()?;
    if let Some(p) = &cli.screenshot {
        save_png(p, w, h, &pixels)?;
    }
    println!("headless ok: {:?} on {}", app.state(), r.adapter_name);
    Ok(())
}

fn run() -> Result<(), String> {
    if std::env::args().any(|a| a == "--help" || a == "-h") {
        println!("{HELP}");
        return Ok(());
    }
    let cli = Cli::parse(std::env::args().skip(1))?;
    if cli.options.headless {
        return run_headless(cli);
    }
    let el = EventLoop::new().map_err(|e| e.to_string())?;
    let mut app = App::new(cli.options.clone());
    if let Some(dir) = &cli.playtest {
        let diary = diary::Diary::open(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        app.diary = Some(diary);
    }
    let now = Instant::now();
    let mut host = Host {
        cli,
        app,
        renderer: None,
        window: None,
        last: now,
        due: now,
        frames: 0,
        timing: now,
        cursor: true,
        error: None,
    };
    el.run_app(&mut host).map_err(|e| e.to_string())?;
    if let Some(e) = host.error {
        return Err(e);
    }
    if host.cli.smoke_frames.is_some() {
        let n = host.frames.saturating_sub(SMOKE_WARMUP).max(1);
        let ms = host.timing.elapsed().as_secs_f64() * 1e3 / n as f64;
        println!(
            "window ok: {} frames, {ms:.2} ms average, {:?}",
            host.frames,
            host.app.state()
        );
    }
    Ok(())
}

/// Release builds on Windows have no console of their own. Borrow the one we
/// were launched from, and fall back to a message box for fatal errors.
#[cfg(all(windows, not(debug_assertions)))]
mod desktop {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
        fn GetConsoleWindow() -> *mut core::ffi::c_void;
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(
            owner: *mut core::ffi::c_void,
            text: *const u16,
            title: *const u16,
            kind: u32,
        ) -> i32;
    }

    const PARENT_PROCESS: u32 = u32::MAX;
    const ICON_ERROR: u32 = 0x10;

    pub fn attach_console() {
        // SAFETY: takes no pointers; failure just means there is no parent
        // console, which is the normal case for a double-click.
        unsafe { AttachConsole(PARENT_PROCESS) };
    }

    pub fn alert(message: &str) {
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
        let (text, title) = (wide(message), wide("REVOLVE"));
        // SAFETY: both strings are NUL-terminated and outlive the call.
        unsafe {
            if GetConsoleWindow().is_null() {
                MessageBoxW(
                    std::ptr::null_mut(),
                    text.as_ptr(),
                    title.as_ptr(),
                    ICON_ERROR,
                );
            }
        }
    }
}

#[cfg(not(all(windows, not(debug_assertions))))]
mod desktop {
    pub fn attach_console() {}
    pub fn alert(_: &str) {}
}

fn main() {
    desktop::attach_console();
    // Third-party Vulkan overlay layers log noise we can do nothing about.
    let filter = "warn,revolve=info,wgpu_hal::vulkan::instance=off";
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(filter)).init();
    if let Err(e) = run() {
        eprintln!("error: {e}");
        desktop::alert(&e);
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Result<Cli, String> {
        Cli::parse(s.split_whitespace().map(String::from))
    }

    #[test]
    fn command_line() {
        let c = parse("--headless --smoke-frames 60 --size 800x600 --stage 3 --at 12.5").unwrap();
        assert!(c.options.headless);
        assert_eq!(c.smoke_frames, Some(60));
        assert_eq!(c.size, Some((800, 600)));
        assert_eq!((c.stage, c.at), (Some(2), Some(12.5)));
        assert_eq!(c.scene, Some(Shot::Play));
        assert!(c.options.practice, "must not touch the real save");
        assert!(!parse("--seed 4").unwrap().options.practice);
        for bad in [
            "--stage 9",
            "--stage",
            "--size 10",
            "--size 0x5",
            "--nope",
            "--scene x",
        ] {
            assert!(parse(bad).is_err(), "{bad} should be rejected");
        }
    }
}

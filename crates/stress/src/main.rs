//! Load test: can GPUI draw a very fast chat full of animated emotes smoothly?
//!
//!   cargo run --release -p stress -- --rate 200 --emotes 300 --secs 20

mod emotes;
mod row;
mod usage;

use chat_core::{MessageLog, sim::FakeChat};
use emotes::Emote;
use gpui::{
    App, AppContext, Bounds, Context, Entity, FollowMode, IntoElement, ListAlignment, ListState,
    ParentElement, Pixels, QuitMode, Render, Styled, TaskExt, Window, WindowBounds, WindowOptions,
    div, list, px, rgb, size,
};
use row::{Row, RowElement};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

const WARMUP: Duration = Duration::from_secs(4);

#[derive(Clone)]
struct Config {
    rate: f64,
    emotes: usize,
    frames: usize,
    emote_px: usize,
    animated_pct: usize,
    splits: usize,
    history: usize,
    secs: u64,
    scroll: bool,
}

impl Config {
    fn from_args() -> Self {
        let args: Vec<String> = std::env::args().collect();
        let get = |name: &str, default: usize| {
            args.iter()
                .position(|a| a == name)
                .and_then(|i| args.get(i + 1))
                .map_or(default, |v| v.parse().unwrap_or_else(|_| panic!("bad value for {name}")))
        };
        Self {
            rate: get("--rate", 200) as f64,
            emotes: get("--emotes", 300),
            frames: get("--frames", 40),
            emote_px: get("--emote-px", 56),
            animated_pct: get("--animated", 100).min(100),
            splits: get("--splits", 1).max(1),
            history: get("--history", 1000),
            secs: get("--secs", 20) as u64,
            scroll: args.iter().any(|a| a == "--scroll"),
        }
    }
}

struct ChatPane {
    chat: FakeChat,
    log: Rc<std::cell::RefCell<MessageLog<Rc<Row>>>>,
    list: ListState,
    emotes: Rc<Vec<Emote>>,
    painted: Rc<Cell<usize>>,
    started: Instant,
    last_frame: Instant,
    sent: u64,
    rate: f64,
    scroll: bool,
}

impl ChatPane {
    /// Adds every message that became due since the last frame as one batch.
    fn receive(&mut self) {
        let due = (self.started.elapsed().as_secs_f64() * self.rate) as u64 - self.sent;
        if due == 0 {
            return;
        }
        self.sent += due;
        let mut log = self.log.borrow_mut();
        let before = log.len();
        let batch: Vec<_> = (0..due).map(|_| Row::new(self.chat.next_message())).collect();
        let dropped = log.extend(batch);
        self.list.splice(before..before, due as usize);
        self.list.splice(0..dropped, 0);
    }

    /// Scrolls up for 3 s, then down for 3 s, at 1500 px/s.
    fn auto_scroll(&mut self, dt: Duration) {
        if self.scroll && self.started.elapsed() > Duration::from_secs(2) {
            let up = (self.started.elapsed().as_secs() / 3).is_multiple_of(2);
            let distance = px(1500. * dt.as_secs_f32().min(0.1));
            self.list.scroll_by(if up { -distance } else { distance });
        }
    }
}

impl Render for ChatPane {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let dt = self.last_frame.elapsed();
        self.last_frame = Instant::now();
        self.receive();
        self.auto_scroll(dt);
        window.request_animation_frame();

        let clock = self.started.elapsed();
        let (log, emotes, painted) = (self.log.clone(), self.emotes.clone(), self.painted.clone());
        div().flex_1().h_full().min_w(px(0.)).border_r_1().border_color(rgb(0x2a2a31)).child(
            list(self.list.clone(), move |ix, _, _| match log.borrow().get(ix) {
                Some(row) => RowElement {
                    row: row.clone(),
                    emotes: emotes.clone(),
                    clock,
                    painted: painted.clone(),
                }
                .into_any_element(),
                None => div().into_any_element(),
            })
            .size_full(),
        )
    }
}

struct Root {
    panes: Vec<Entity<ChatPane>>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex().bg(rgb(0x18181b)).children(self.panes.iter().cloned())
    }
}

fn main() {
    let config = Config::from_args();
    let started = Instant::now();
    let emotes = Rc::new(emotes::generate(
        config.emotes,
        config.frames,
        config.emote_px as u32,
        config.animated_pct,
    ));
    eprintln!("generated emotes in {:.1?}", started.elapsed());

    gpui_platform::application().with_quit_mode(QuitMode::LastWindowClosed).run(
        move |cx: &mut App| {
            gpui::profiler::set_trace_enabled(true);
            let window_size = size(px(420. * config.splits.min(4) as f32), px(860.));
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    window_size,
                    cx,
                ))),
                // Chat usually sits beside a game or stream, so don't slow down
                // when another window has focus.
                inactive_frame_interval: None,
                ..Default::default()
            };
            let painted = Rc::new(Cell::new(0));
            let pane_painted = painted.clone();
            let pane_config = config.clone();
            let window = cx.open_window(options, move |_, cx| {
                let panes = (0..pane_config.splits)
                    .map(|i| cx.new(|_| new_pane(&pane_config, i, &emotes, &pane_painted)))
                    .collect();
                cx.new(|_| Root { panes })
            });
            cx.activate(true);

            cx.spawn(async move |cx| {
                let handle = window.await?;
                let executor = cx.background_executor().clone();
                let timer = |d| executor.timer(d);
                timer(WARMUP).await;
                let before = handle.update(cx, |_, window, _| window.frame_duration_snapshot())?;
                let (cpu, mem, wall) = (usage::cpu_time(), usage::footprint_mb(), Instant::now());
                painted.set(0);
                let mut peak = mem;
                let mut samples = Vec::new();
                while wall.elapsed() < Duration::from_secs(config.secs) {
                    timer(Duration::from_millis(500)).await;
                    let now = usage::footprint_mb();
                    peak = peak.max(now);
                    samples.push(now);
                }
                let elapsed = wall.elapsed().as_secs_f64();
                let step = (samples.len() / 8).max(1);
                let trend: Vec<_> =
                    samples.iter().step_by(step).map(|mb| format!("{mb:.0}")).collect();
                println!("memory over time (MB): {}", trend.join(" "));
                let cpu_pct = (usage::cpu_time() - cpu).as_secs_f64() / elapsed * 100.;
                handle.update(cx, |_, window, cx| {
                    let after = window.frame_duration_snapshot();
                    report(&config, &before, &after, elapsed, cpu_pct, mem, peak, painted.get());
                    let viewport: gpui::Size<Pixels> = window.viewport_size();
                    println!(
                        "  window {}x{} @{}x, active {}",
                        viewport.width,
                        viewport.height,
                        window.scale_factor(),
                        window.is_window_active()
                    );
                    cx.quit();
                })
            })
            .detach_and_log_err(cx);
        },
    );
}

fn new_pane(
    config: &Config,
    index: usize,
    emotes: &Rc<Vec<Emote>>,
    painted: &Rc<Cell<usize>>,
) -> ChatPane {
    let list = ListState::new(0, ListAlignment::Bottom, px(200.));
    if !config.scroll {
        list.set_follow_mode(FollowMode::Tail);
    }
    let now = Instant::now();
    ChatPane {
        chat: FakeChat::new(1000 + index as u64, config.emotes),
        log: Rc::new(MessageLog::new(config.history).into()),
        list,
        emotes: emotes.clone(),
        painted: painted.clone(),
        started: now,
        last_frame: now,
        sent: 0,
        rate: config.rate,
        scroll: config.scroll,
    }
}

#[allow(clippy::too_many_arguments)]
fn report(
    config: &Config,
    before: &gpui::profiler::FrameDurationSnapshot,
    after: &gpui::profiler::FrameDurationSnapshot,
    elapsed: f64,
    cpu_pct: f64,
    mem_start: f64,
    mem_peak: f64,
    painted: usize,
) {
    println!(
        "rate {}/s x{} | emotes {} ({}% animated, {} frames, {}px) | scroll {}",
        config.rate,
        config.splits,
        config.emotes,
        config.animated_pct,
        config.frames,
        config.emote_px,
        config.scroll
    );
    for now in &after.by_refresh_interval {
        let earlier =
            before.by_refresh_interval.iter().find(|b| b.refresh_interval == now.refresh_interval);
        let stats = earlier.map_or_else(|| now.clone(), |earlier| now.since(earlier));
        if stats.frames_drawn == 0 {
            continue;
        }
        let ms = |ns: u64| ns as f64 / 1e6;
        println!(
            "  {:.1} fps (display {:?}) | draw ms p50 {:.2} p99 {:.2} max {:.2} | work ms p99 {:.2} max {:.2} | late {} / {} | missed refreshes {} | unmeasured {}",
            stats.frames_drawn as f64 / elapsed,
            stats.refresh_interval,
            ms(stats.draw_duration.value_at_quantile(0.5)),
            ms(stats.draw_duration.value_at_quantile(0.99)),
            ms(stats.draw_duration.max()),
            ms(stats.work.value_at_quantile(0.99)),
            ms(stats.work.max()),
            stats.frames_late,
            stats.frames_late + stats.frames_on_time,
            stats.missed_refreshes,
            stats.frames_unmeasured,
        );
        println!("  emotes on screen ~{}", painted / stats.frames_drawn.max(1) as usize);
    }
    println!(
        "  cpu {cpu_pct:.0}% of one core | memory start {mem_start:.0} MB, peak {mem_peak:.0} MB, end {:.0} MB",
        usage::footprint_mb()
    );
}

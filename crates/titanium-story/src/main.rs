//! The Titanium gallery: renders one story at a time, in any theme, with the Chase probe attached.
//!
//! `titanium-story [--story button/kinds] [--theme slate]`, or drive it with `chase launch story:<name>`.
//! `titanium-story --sweep <dir> [--themes graphite,light] [--only button/]` shoots every story in every theme from
//! this one process and quits (`chase sweep` runs it): `<dir>/<theme>/<story>.png`, each with its tree beside it as
//! `.json`, and `<dir>/sweep.json` listing them. `chase review` shows two sweeps side by side.

use gpui_kit::{
    App, AppContext as _, Bounds, Context, IntoElement, Render, Window, WindowBounds, WindowOptions, px, size,
};
use titanium::prelude::*;
use titanium::story::{self, Story};

struct Gallery {
    stories: Vec<Story>,
    current: usize,
}

impl Gallery {
    fn select(&mut self, name: &str) -> Result<String, String> {
        let index = self.stories.iter().position(|s| s.name == name).ok_or_else(|| {
            let names: Vec<_> = self.stories.iter().map(|s| s.name).collect();
            format!("no story {name}; stories: {}", names.join(", "))
        })?;
        self.current = index;
        Ok(format!("story {name}"))
    }
}

impl Render for Gallery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let story = &self.stories[self.current.min(self.stories.len().saturating_sub(1))];
        panel(Surface::Base)
            .fill()
            .pad(Space::S6)
            .gap(Space::S4)
            .child(text(Text::Caption, format!("{} · {}", story.name, Theme::get(cx).id.name())).fg(Fg::Subtle))
            .child(
                panel(Surface::Card)
                    .id("story")
                    .grow()
                    .border(Border::Default)
                    .radius(Radius::Xl)
                    .pad(Space::S6)
                    .child(render_story(story.render, window, cx)),
            )
    }
}

/// A story's drawing. Under hot patching (`tools/hot.sh`) the call goes through Subsecond's jump table: the gallery
/// holds the stories' fn pointers from when it started, and a patched story must be the one drawn.
#[cfg(feature = "hot-reload")]
fn render_story(render: fn(&mut Window, &mut App) -> gpui_kit::AnyElement, window: &mut Window, cx: &mut App) -> gpui_kit::AnyElement {
    gpui::subsecond::HotFn::current(render).call((window, cx))
}

#[cfg(not(feature = "hot-reload"))]
fn render_story(render: fn(&mut Window, &mut App) -> gpui_kit::AnyElement, window: &mut Window, cx: &mut App) -> gpui_kit::AnyElement {
    render(window, cx)
}

fn arg(name: &str) -> Option<String> {
    let mut args = std::env::args().skip_while(|a| a != name);
    args.next();
    args.next()
}

fn main() {
    let story_name = arg("--story");
    let theme = arg("--theme").and_then(|t| ThemeId::from_name(&t)).unwrap_or_default();
    let sweep_dir = arg("--sweep");

    titanium::app::application().run(move |cx: &mut App| {
        titanium::init(theme, cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(900.), px(560.)), cx))),
            ..Default::default()
        };
        let story_name = story_name.clone();
        let opened = gpui_kit::open_window(options, cx, move |_, cx| {
            cx.new(|_| {
                let mut gallery = Gallery { stories: story::all(), current: 0 };
                if let Some(name) = &story_name {
                    gallery.select(name).ok();
                }
                gallery
            })
        });
        // The window opens on a later turn of the loop; the rest of the start-up needs it.
        cx.spawn(async move |cx| {
            let Ok((window, gallery)) = opened.await else {
                tracing_fallback("could not open the gallery window");
                return;
            };
            cx.update(move |cx| {
                if let Some(dir) = sweep_dir.clone() {
                    sweep::start(window, gallery, dir.into(), cx);
                    return;
                }

                let host = chase::probe::Host {
                    set: Box::new(move |key, value, _window, cx| match key {
                        "theme" => {
                            let id = ThemeId::from_name(value).ok_or_else(|| format!("no theme {value}"))?;
                            Theme::set(id, cx);
                            Ok(format!("theme {value}"))
                        }
                        "story" => gallery.update(cx, |g, cx| {
                            let result = g.select(value);
                            cx.notify();
                            result
                        }),
                        _ => Err(format!("unknown setting {key}; try theme or story")),
                    }),
                };
                if let Err(error) = chase::probe::start(window, "story", host, cx) {
                    tracing_fallback(&format!("chase probe failed to start: {error}"));
                }
            });
        })
        .detach();
    });
}

#[cfg(feature = "inspect")]
mod sweep {
    use std::path::PathBuf;
    use std::time::Instant;

    use gpui_kit::{AnyWindowHandle, App, AppContext as _, AsyncApp, Entity};
    use titanium::prelude::*;

    use super::{Gallery, arg, tracing_fallback};

    pub fn start(window: AnyWindowHandle, gallery: Entity<Gallery>, dir: PathBuf, cx: &mut App) {
        cx.spawn(async move |cx: &mut AsyncApp| {
            match run(window, &gallery, &dir, cx).await {
                Ok(summary) => tracing_fallback(&summary),
                Err(error) => {
                    tracing_fallback(&format!("sweep failed: {error}"));
                    chase::probe::finish_sweep(&dir, Err(&error)).ok();
                }
            }
            cx.update(|cx| cx.quit());
        })
        .detach();
    }

    async fn run(window: AnyWindowHandle, gallery: &Entity<Gallery>, dir: &std::path::Path, cx: &mut AsyncApp) -> Result<String, String> {
        let started = Instant::now();
        let themes: Vec<ThemeId> = match arg("--themes") {
            Some(list) => list.split(',').map(|t| ThemeId::from_name(t.trim()).ok_or_else(|| format!("no theme {t}"))).collect::<Result<_, _>>()?,
            None => ThemeId::ALL.to_vec(),
        };
        let only = arg("--only");
        let names: Vec<&'static str> = gallery.read_with(cx, |g, _| g.stories.iter().map(|s| s.name).collect());
        let names: Vec<&'static str> = names.into_iter().filter(|n| only.as_deref().is_none_or(|p| n.starts_with(p))).collect();
        let mut shots = Vec::new();
        for theme in &themes {
            cx.update(|cx| Theme::set(*theme, cx));
            for name in &names {
                gallery.update(cx, |g, cx| {
                    g.select(name).ok();
                    cx.notify();
                });
                // The first frame lays the story out; the second is what a launched gallery shows (`chase shot`).
                chase::probe::next_frame(window, cx).await?;
                chase::probe::next_frame(window, cx).await?;
                let rel = format!("{}/{name}.png", theme.name());
                let png = dir.join(&rel);
                cx.update_window(window, |_, window, _| chase::probe::capture(window, &png)).map_err(|e| e.to_string())??;
                shots.push(serde_json::json!({ "story": name, "theme": theme.name(), "png": rel }));
            }
        }
        let ms = started.elapsed().as_millis();
        let manifest = serde_json::json!({ "themes": themes.iter().map(|t| t.name()).collect::<Vec<_>>(), "shots": shots, "ms": ms });
        chase::probe::finish_sweep(dir, Ok(&manifest))?;
        Ok(format!("{} shots in {ms} ms → {}", shots.len(), dir.display()))
    }
}

#[cfg(not(feature = "inspect"))]
mod sweep {
    pub fn start(_: gpui_kit::AnyWindowHandle, _: gpui_kit::Entity<super::Gallery>, _: std::path::PathBuf, cx: &mut gpui_kit::App) {
        super::tracing_fallback("--sweep needs the inspect feature (the default)");
        cx.quit();
    }
}

/// The gallery has no log sink yet; failures go to the debugger output.
fn tracing_fallback(message: &str) {
    #[allow(clippy::print_stderr)]
    {
        eprintln!("titanium-story: {message}");
    }
}

//! The visual display: what the game window shows, so a sighted player can
//! drive by eye as well as by ear, and a low-vision player has large,
//! high-contrast text to back up the speech.
//!
//! Until this existed the window was a blank fill and the game lived
//! entirely in speech and sound; all of that is unchanged. The display only
//! reads the game -- [`scene::Scene::capture`] copies what to show out of
//! the screen stack each frame -- and never feeds anything back into it.
//!
//! * `scene`, `scene_drive` -- the copy: menus and readers as panels, the
//!   drive as road shape, traffic, signs, weather and dashboard readings.
//! * `road`, `scenery`, `signs`, `vehicles`, `sky` -- the road view through
//!   a chase camera behind the truck.
//! * `hud`, `screens`, `captions` -- the dashboard, menus, and what the
//!   game just said.
//! * `draw`, `text`, `palette` -- triangles, glyphs, and light.
//!
//! Cost is kept down on purpose. A frame is three draw calls whatever it
//! shows. A screen that would look exactly like the last frame is not drawn
//! or presented at all, so a menu costs nothing between key presses, and
//! the shell skips drawing entirely while the window is minimized or, on a
//! Mac, completely covered.

mod captions;
pub mod draw;
#[cfg(test)]
mod fit_tests;
mod hud;
mod palette;
mod rail;
mod road;
pub mod scene;
pub mod scene_drive;
mod scenery;
mod screens;
mod signs;
mod sky;
pub mod text;
mod vehicles;

use std::sync::Arc;
use std::time::Instant;

use ff_core::l10n::Translator;
use ff_core::message_log::MessageLog;

use captions::Captions;
use draw::{Batch, Painter, Rgba, LAYERS};
use road::{Camera, Geom, RoadFrame, RoadState};
pub use scene::{Panel, Scene, Screen};
pub use scene_drive::DriveView;
use screens::Placement;
use sky::SkyFrame;
use text::{Atlas, Text};

/// Background before anything is drawn (the game's old window colour).
const CLEAR: Rgba = Rgba::rgb(12, 12, 16);

/// A label read off the game while capturing a scene, in the player's
/// language. Like [`text::Text::tr_drawn`], every literal handed to a
/// `tr_drawn` call is extracted for translation.
pub fn tr_drawn(translator: &Translator, english: &str) -> String {
    translator.translate(english).into_owned()
}

/// Pixels along each edge of the canvas occupied by system bars or a
/// display cutout, so panels, captions and HUD elements stay clear of them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SafeInsets {
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
}

impl SafeInsets {
    /// Clamp each inset to a non-negative, finite value that leaves room for
    /// the display.
    pub fn clamped(self, width: f32, height: f32) -> Self {
        let clamp = |value: f32, limit: f32| {
            if value.is_finite() {
                value.clamp(0.0, limit.max(0.0))
            } else {
                0.0
            }
        };
        Self {
            top: clamp(self.top, height * 0.25),
            bottom: clamp(self.bottom, height * 0.25),
            left: clamp(self.left, width * 0.25),
            right: clamp(self.right, width * 0.25),
        }
    }
}

pub struct Visuals {
    text: Text,
    painter: Painter,
    captions: Captions,
    road: RoadState,
    started: Instant,
    last_frame: Option<Instant>,
    last_scene: Option<Scene>,
    last_size: (u32, u32),
    /// Heading for the sky when the route has no coordinates: turned by
    /// the curves the truck drives through.
    drift_heading: f32,
    last_position_ft: Option<f64>,
    safe_insets: SafeInsets,
    needs_redraw: bool,
}

impl Default for Visuals {
    fn default() -> Self {
        Self::new()
    }
}

impl Visuals {
    pub fn new() -> Visuals {
        Visuals {
            text: Text::new(),
            painter: Painter::new(Atlas::white_uv()),
            captions: Captions::default(),
            road: RoadState::default(),
            started: Instant::now(),
            last_frame: None,
            last_scene: None,
            last_size: (0, 0),
            drift_heading: 4.7,
            last_position_ft: None,
            safe_insets: SafeInsets::default(),
            needs_redraw: false,
        }
    }

    /// Draw the display's own labels in `translator`'s language.
    pub fn set_translator(&mut self, translator: &Arc<Translator>) {
        self.needs_redraw |= self.text.set_translator(translator);
    }

    #[cfg(any(target_os = "ios", target_os = "android", test))]
    pub(crate) fn set_safe_insets(&mut self, insets: SafeInsets) {
        self.needs_redraw |= self.safe_insets != insets;
        self.safe_insets = insets;
    }

    /// Build this frame's geometry for a `size` pixel canvas. Returns false
    /// when the picture would be identical to the one already on screen,
    /// in which case nothing was built and nothing needs presenting.
    pub fn build(&mut self, scene: Scene, log: &MessageLog, size: (u32, u32), force: bool) -> bool {
        let now = Instant::now();
        let added = self.captions.sync(log, now);
        let fading = self.captions.tick(now);
        let force = std::mem::take(&mut self.needs_redraw) || force;
        let unchanged = !force
            && !added
            && !fading
            && size == self.last_size
            && !scene.animates()
            && self.last_scene.as_ref() == Some(&scene);
        if unchanged {
            return false;
        }
        let dt = self
            .last_frame
            .map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.25));
        self.last_frame = Some(now);
        self.last_size = size;
        let (w, h) = (size.0 as f32, size.1 as f32);
        let safe = self.safe_insets.clamped(w, h);
        let t = now.duration_since(self.started).as_secs_f32();
        if let Screen::Drive { view, .. } = &scene.screen {
            self.drift(view);
        }
        self.painter.clear();
        self.text.begin_frame();
        let p = &mut self.painter;
        p.rect(0.0, 0.0, w, h, CLEAR);
        match &scene.screen {
            Screen::Blank => {}
            Screen::Drive { view, overlay } => {
                draw_drive(
                    p,
                    &mut self.text,
                    &mut self.road,
                    view,
                    self.drift_heading,
                    (w, h),
                    dt,
                    t,
                    true,
                    safe,
                );
                if let Some(panel) = overlay {
                    screens::scrim(p, w, h, Placement::Right, 1.0);
                    screens::panel(p, &mut self.text, panel, w, h, Placement::Right, safe);
                }
            }
            Screen::Panel(panel) => {
                let backdrop = screens::showcase();
                let mut still = RoadState::default();
                draw_drive(
                    p,
                    &mut self.text,
                    &mut still,
                    &backdrop,
                    0.0,
                    (w, h),
                    0.0,
                    0.0,
                    false,
                    safe,
                );
                screens::scrim(p, w, h, Placement::Left, 1.0);
                screens::brand(p, &mut self.text, w, h, safe);
                screens::panel(p, &mut self.text, panel, w, h, Placement::Left, safe);
            }
        }
        // Captions clear the dashboard whenever the road is on screen.
        let on_road = matches!(&scene.screen, Screen::Drive { .. });
        screens::captions(p, &mut self.text, &self.captions, w, h, on_road, now, safe);
        if let Some(notice) = &scene.achievement {
            let at_wheel = matches!(&scene.screen, Screen::Drive { overlay: None, .. });
            screens::achievement(p, &mut self.text, notice, w, h, at_wheel, safe);
        }
        self.last_scene = Some(scene);
        true
    }

    /// Turn the fallback sky heading with the road.
    fn drift(&mut self, view: &DriveView) {
        let pos = view.position_ft;
        if let Some(last) = self.last_position_ft {
            let moved = (pos - last) as f32;
            if (0.0..600.0).contains(&moved) {
                let at_truck =
                    ((0.0 - scene_drive::ROAD_START_FT) / scene_drive::ROAD_STEP_FT) as usize;
                let k = view.road.curvature.get(at_truck).copied().unwrap_or(0.0);
                self.drift_heading =
                    (self.drift_heading + k * moved).rem_euclid(std::f32::consts::TAU);
            }
        }
        self.last_position_ft = Some(pos);
    }

    /// The triangles of the frame just built, one batch per layer.
    pub fn batches(&self) -> &[Batch; LAYERS] {
        &self.painter.batches
    }

    /// The glyph atlas and the part of it changed since the last upload.
    pub fn atlas(&mut self) -> (&[u8], Option<[u32; 4]>) {
        let dirty = self.text.atlas.take_dirty();
        (&self.text.atlas.pixels, dirty)
    }

    /// The next upload sends the whole atlas (it is going to a new texture).
    pub fn invalidate_atlas(&mut self) {
        self.text.atlas.mark_all();
    }
}

/// Upload whatever the glyph atlas gained, then draw the frame just built
/// onto `canvas` (the window, or an offscreen surface). The caller presents.
pub fn draw_frame<T: sdl2::render::RenderTarget>(
    canvas: &mut sdl2::render::Canvas<T>,
    atlas: &mut sdl2::render::Texture,
    visuals: &mut Visuals,
) -> Result<(), String> {
    use sdl2::render::BlendMode;
    let (pixels, dirty) = visuals.atlas();
    if let Some([x, y, w, h]) = dirty {
        let pitch = (text::ATLAS_SIZE * 4) as usize;
        let start = y as usize * pitch + x as usize * 4;
        atlas
            .update(
                sdl2::rect::Rect::new(x as i32, y as i32, w, h),
                &pixels[start..],
                pitch,
            )
            .map_err(|e| e.to_string())?;
    }
    canvas.set_draw_color(CLEAR.to_color());
    canvas.clear();
    for (layer, batch) in visuals.batches().iter().enumerate() {
        if batch.indices.is_empty() {
            continue;
        }
        // The light layer adds to what is under it.
        atlas.set_blend_mode(if layer == draw::Layer::Glow as usize {
            BlendMode::Add
        } else {
            BlendMode::Blend
        });
        canvas.render_geometry(&batch.vertices, Some(atlas), batch.indices.as_slice())?;
    }
    Ok(())
}

/// The atlas texture for a canvas, filtered for smooth scaling.
pub fn create_atlas<T>(
    creator: &sdl2::render::TextureCreator<T>,
) -> Result<sdl2::render::Texture, String> {
    sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "1");
    let mut texture = creator
        .create_texture_streaming(
            sdl2::pixels::PixelFormatEnum::RGBA32,
            text::ATLAS_SIZE,
            text::ATLAS_SIZE,
        )
        .map_err(|e| e.to_string())?;
    texture.set_blend_mode(sdl2::render::BlendMode::Blend);
    Ok(texture)
}

#[allow(clippy::too_many_arguments)]
fn draw_drive(
    p: &mut Painter,
    text: &mut Text,
    state: &mut RoadState,
    view: &DriveView,
    drift_heading: f32,
    size: (f32, f32),
    dt: f32,
    t: f32,
    with_hud: bool,
    safe: SafeInsets,
) {
    let (w, h) = size;
    let geom = Geom::new(&view.lanes);
    let truck_u = road::truck_u(view, &geom);
    let cam = Camera::new(&view.road, truck_u, view.lanes.yaw, state, size, dt);
    let light = palette::light(&view.weather);
    let land = palette::land(&view.weather);
    let sky = SkyFrame {
        w,
        h,
        horizon: cam.horizon,
        focal: cam.focal,
        land_top: cam.far_y(),
        heading: view.weather.heading.unwrap_or(drift_heading),
        weather: &view.weather,
        light: &light,
        land: &land,
        t,
        speed_mph: view.hud.speed_mph as f32,
    };
    p.set_layer(draw::Layer::World);
    sky::draw_sky(p, &sky);
    let frame = RoadFrame {
        view,
        light: &light,
        land: &land,
        cam: &cam,
        geom,
        truck_u,
        t,
    };
    road::draw(p, text, &frame);
    sky::draw_weather(p, &sky);
    if with_hud {
        hud::draw(p, text, view, w, h, t, safe);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_safe_area_change_redraws_an_unchanged_menu() {
        let mut visuals = Visuals::new();
        let log = MessageLog::new();
        let scene = Scene {
            screen: Screen::Panel(Panel::from_lines(&["Freight Fate".to_string()]).unwrap()),
            achievement: None,
        };
        let size = (1206, 2622);
        let insets = SafeInsets {
            top: 186.0,
            bottom: 102.0,
            left: 0.0,
            right: 0.0,
        };
        assert!(visuals.build(scene.clone(), &log, size, false));
        visuals.set_safe_insets(insets);
        assert!(visuals.build(scene.clone(), &log, size, false));
        visuals.set_safe_insets(insets);
        assert!(!visuals.build(scene, &log, size, false));
    }

    #[test]
    fn invalidate_atlas_marks_entire_atlas_dirty_for_reupload() {
        let mut visuals = Visuals::new();
        let log = MessageLog::new();
        let scene = Scene {
            screen: Screen::Panel(Panel::from_lines(&["Freight Fate".to_string()]).unwrap()),
            achievement: None,
        };
        assert!(visuals.build(scene, &log, (900, 640), false));
        let (_, first_dirty) = visuals.atlas();
        assert!(first_dirty.is_some());
        let (_, after_take) = visuals.atlas();
        assert!(after_take.is_none());
        visuals.invalidate_atlas();
        let (_, reupload) = visuals.atlas();
        assert_eq!(reupload, Some([0, 0, text::ATLAS_SIZE, text::ATLAS_SIZE]));
    }

    #[test]
    fn portrait_safe_insets_keep_menu_captions_and_driving_hud_clear_of_system_bars() {
        let mut visuals = Visuals::new();
        let mut log = MessageLog::new();
        log.add("Main menu", ff_core::message_log::MessageCategory::General);
        let size = (1080, 2400);
        let insets = SafeInsets {
            top: 120.0,
            bottom: 130.0,
            left: 0.0,
            right: 0.0,
        };
        visuals.set_safe_insets(insets);

        // Menu + captions: every HUD vertex stays inside [top, h - bottom].
        let menu_scene = Scene {
            screen: Screen::Panel(
                Panel::from_lines(&[
                    "Freight Fate".to_string(),
                    String::new(),
                    "> Continue".to_string(),
                ])
                .unwrap(),
            ),
            achievement: None,
        };
        assert!(visuals.build(menu_scene, &log, size, true));
        // Skip the full-screen scrim quad (indices 0..4 cover 0..h); check all
        // panel, brand, and caption vertices drawn after it.
        let hud_verts = &visuals.batches()[draw::Layer::Hud as usize].vertices;
        assert!(hud_verts.len() > 4);
        for v in &hud_verts[4..] {
            assert!(
                v.position.y >= insets.top && v.position.y <= size.1 as f32 - insets.bottom,
                "menu HUD vertex y={} outside safe band [{}..{}]",
                v.position.y,
                insets.top,
                size.1 as f32 - insets.bottom
            );
        }

        // Driving HUD + captions: every HUD vertex stays inside [top, h - bottom].
        let mut view = screens::showcase();
        view.hud.clock = "14:30".to_string();
        view.hud.weather_name = "Clear".to_string();
        view.hud.limit_mph = Some(65.0);
        view.hud.next_cue = Some(("Exit 42".to_string(), "1 mile".to_string()));
        let drive_scene = Scene {
            screen: Screen::Drive {
                view: Box::new(view),
                overlay: None,
            },
            achievement: None,
        };
        assert!(visuals.build(drive_scene, &log, size, true));
        let drive_hud = &visuals.batches()[draw::Layer::Hud as usize].vertices;
        assert!(!drive_hud.is_empty());
        for v in drive_hud {
            assert!(
                v.position.y >= insets.top && v.position.y <= size.1 as f32 - insets.bottom,
                "drive HUD vertex y={} outside safe band [{}..{}]",
                v.position.y,
                insets.top,
                size.1 as f32 - insets.bottom
            );
        }
    }

    #[test]
    fn a_touch_screen_menu_draws_no_keyboard_footer() {
        let log = MessageLog::new();
        let menu = Panel::from_lines(&[
            "Freight Fate".to_string(),
            String::new(),
            "> New career".to_string(),
        ])
        .unwrap();
        let hud_vertices = |touch: bool| {
            let mut visuals = Visuals::new();
            let scene = Scene {
                screen: Screen::Panel(Panel {
                    touch,
                    ..menu.clone()
                }),
                achievement: None,
            };
            assert!(visuals.build(scene, &log, (900, 640), true));
            visuals.batches()[draw::Layer::Hud as usize].vertices.len()
        };
        assert!(hud_vertices(true) < hud_vertices(false));
    }

    #[test]
    fn the_title_backdrop_and_a_menu_build_one_frame_then_nothing_until_a_change() {
        let mut visuals = Visuals::new();
        let log = MessageLog::new();
        let panel = Panel::from_lines(&[
            "Freight Fate".to_string(),
            String::new(),
            "> New career".to_string(),
            "  Quit".to_string(),
        ])
        .unwrap();
        let scene = Scene {
            screen: Screen::Panel(panel.clone()),
            achievement: None,
        };
        assert!(visuals.build(scene.clone(), &log, (900, 640), false));
        let drawn = visuals.painter.vertex_count();
        assert!(
            drawn > 1000,
            "a backdrop, a panel and its text: {drawn} vertices"
        );
        assert!(
            !visuals.build(scene.clone(), &log, (900, 640), false),
            "the same menu again is not redrawn"
        );
        assert!(
            visuals.build(scene, &log, (1280, 800), false),
            "a resize is"
        );
        let mut moved = panel;
        moved.rows = Some((vec!["New career".into(), "Quit".into()], 1));
        assert!(visuals.build(
            Scene {
                screen: Screen::Panel(moved),
                achievement: None
            },
            &log,
            (1280, 800),
            false
        ));
    }

    #[test]
    fn a_moving_drive_is_drawn_every_frame_with_valid_geometry() {
        let mut visuals = Visuals::new();
        let log = MessageLog::new();
        let mut view = screens::showcase();
        view.hud.speed_mph = 55.0;
        let scene = Scene {
            screen: Screen::Drive {
                view: Box::new(view),
                overlay: None,
            },
            achievement: None,
        };
        assert!(visuals.build(scene.clone(), &log, (900, 640), false));
        assert!(
            visuals.build(scene, &log, (900, 640), false),
            "the road is moving"
        );
        for batch in visuals.batches() {
            assert_eq!(batch.indices.len() % 3, 0);
            assert!(batch
                .indices
                .iter()
                .all(|&i| (i as usize) < batch.vertices.len()));
            for v in &batch.vertices {
                assert!(v.position.x.is_finite() && v.position.y.is_finite());
            }
        }
    }

    #[test]
    fn every_kind_of_weather_and_hour_draws() {
        use ff_core::sim::weather::WeatherKind;
        let mut visuals = Visuals::new();
        let log = MessageLog::new();
        for kind in WeatherKind::ALL {
            for hour in [2.0, 6.0, 12.0, 19.5] {
                let mut view = screens::showcase();
                view.weather.kind = kind;
                view.weather.hour = hour;
                view.weather.wet = matches!(kind, WeatherKind::Rain | WeatherKind::HeavyRain);
                view.weather.snow_cover = kind == WeatherKind::Snow;
                view.hud.speed_mph = 60.0;
                let scene = Scene {
                    screen: Screen::Drive {
                        view: Box::new(view),
                        overlay: None,
                    },
                    achievement: Some("Achievement unlocked: First Haul".into()),
                };
                assert!(visuals.build(scene, &log, (1800, 1280), true));
                for batch in visuals.batches() {
                    assert!(batch
                        .indices
                        .iter()
                        .all(|&i| (i as usize) < batch.vertices.len()));
                }
            }
        }
    }
}

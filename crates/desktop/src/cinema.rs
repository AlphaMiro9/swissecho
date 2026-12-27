//! Das Video zu einer Folge. Es füllt das Fenster oder den ganzen Bildschirm; die Bedienung geht von selbst weg, solange
//! niemand die Maus bewegt.
use std::sync::Arc;
use std::time::{Duration, Instant};

use cosmic::iced::core::mouse::click;
use cosmic::iced::widget::shader::{self, Primitive, Viewport};
use cosmic::iced::widget::{Shader, Stack, opaque};
use cosmic::iced::{Alignment, Color, Event, Length, Point, Rectangle, Size, mouse, touch, wgpu, window};
use cosmic::widget::{button, column, container, row, text};
use cosmic::{Apply, theme};
use swissecho_engine::{Command, Phase, Picture, Screen};

use crate::player::{BACK, FORWARD};
use crate::shows::Item;
use crate::state::{Action, Message, State};
use crate::view::{Element, NARROW, icons, sign, single};

/// So lange bleibt die Bedienung stehen.
const REST: Duration = Duration::from_secs(3);
/// Ein Zittern der Maus holt sie nicht zurück.
const SLOP: f32 = 3.0;

const FULL: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M7,14H5v5h5v-2H7v-3zM5,10h2V7h3V5H5v5zM17,17h-3v2h5v-5h-2v3zM14,5v2h3v3h2V5h-5z"/></svg>"#;
const FULL_END: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M5,16h3v3h2v-5H5v2zM8,8H5v2h5V5H8v3zM14,19h2v-3h3v-2h-5v5zM16,8V5h-2v5h5V8h-3z"/></svg>"#;

/// Ein Kreuz; der Pfeil der App hiesse hier «nach unten».
const CLOSE: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M19,6.41L17.59,5 12,10.59 6.41,5 5,6.41 10.59,12 5,17.59 6.41,19 12,13.41 17.59,19 19,17.59 13.41,12z"/></svg>"#;

#[derive(Clone, Debug, PartialEq)]
pub enum Film {
    /// Dieses Video zur laufenden Folge zeigen.
    Open(String),
    /// Nur noch den Ton.
    Close,
    /// Vollbild an oder aus.
    Full,
    /// Zurück: erst aus dem Vollbild, dann vom Video.
    Back,
    /// Die Bedienung zeigen oder verstecken.
    Show(bool),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cinema {
    /// Zu welcher Folge es gehört.
    clip: String,
    pub full: bool,
    pub controls: bool,
    /// Ob die Wiedergabe es schon meldet. Vorher kann noch eine ältere Meldung kommen.
    begun: bool,
}

impl State {
    pub fn film(&mut self, wish: Film) -> Vec<Action> {
        let free = self.free();
        match (wish, &mut self.cinema) {
            (Film::Open(_), _) if !free => self.say(self.texts.blocked),
            (Film::Open(url), _) => {
                let Some(clip) = &self.clip else { return Vec::new() };
                self.cinema = Some(Cinema { clip: clip.episode.url.clone(), controls: true, ..Default::default() });
                self.sheet = None;
                if self.now.phase == Phase::Idle {
                    let mut out = self.play_again();
                    out.push(Action::Engine(Command::Watch(url)));
                    return out;
                }
                return vec![Action::Engine(Command::Watch(url))];
            }
            (Film::Full, Some(cinema)) => (cinema.full, cinema.controls) = (!cinema.full, true),
            (Film::Back, Some(cinema)) if cinema.full => cinema.full = false,
            (Film::Back | Film::Close, Some(_)) => {
                self.cinema = None;
                return vec![Action::Engine(Command::Watch(String::new()))];
            }
            (Film::Show(on), Some(cinema)) => cinema.controls = on,
            (_, None) => {}
        }
        Vec::new()
    }

    /// Schliesst das Video, wenn etwas anderes spielt oder die Wiedergabe es beendet hat.
    pub fn follow_film(&mut self) {
        let Some(cinema) = &mut self.cinema else { return };
        let same = self.clip.as_ref().is_some_and(|clip| clip.episode.url == cinema.clip);
        cinema.begun |= same && !self.now.film.is_empty();
        if same && !self.blocked && (!cinema.begun || !self.now.film.is_empty()) {
            return;
        }
        self.cinema = None;
        // Der Ton läuft weiter; dass das Bild fehlt, soll nicht rätselhaft bleiben.
        if same && !self.blocked && self.now.over.is_none() && self.now.cast.is_none() && self.duet.is_none() {
            self.say(self.texts.load_failed);
        }
    }

    pub fn cinema<'a>(&'a self, cinema: &'a Cinema, clip: &'a Item, size: Size) -> Element<'a> {
        let t = self.texts;
        // Angehalten oder am Griff der Zeitleiste bleibt die Bedienung da.
        let stays = !self.active() || self.seek.is_some() || self.sheet.is_some();
        let show = cinema.controls || stays;
        let picture = Shader::new(Show { screen: self.screen.clone(), playing: self.active(), controls: cinema.controls, stays }).width(Length::Fill).height(Length::Fill);
        let black = theme::Container::custom(|_| container::Style { background: Some(Color::BLACK.into()), ..Default::default() });
        let waits = matches!(self.now.phase, Phase::Connecting | Phase::Reconnecting | Phase::Mute);
        let note = waits.then(|| text::body(self.state()).apply(container).padding(theme::spacing().space_xs).class(theme::Container::Tooltip).apply(container).center(Length::Fill));
        let controls = show.then(|| {
            let space = theme::spacing();
            let card = |content: Element<'a>| opaque(container(content).padding(space.space_xs).class(theme::Container::Dialog(true)));
            let names = column::with_capacity(2).push(single(text::heading(&clip.episode.title))).push(single(text::caption(&clip.show.title)));
            let close = button::icon(sign(CLOSE)).medium().name(t.close).tooltip(t.close).on_press(Message::Film(Film::Close));
            let top = row::with_capacity(2).push(names.width(Length::Fill)).push(close).spacing(space.space_xs).align_y(Alignment::Center);
            column::with_capacity(3)
                .push(card(top.into()))
                .push(cosmic::widget::space::vertical().height(Length::Fill))
                .push(card(self.film_controls(cinema.full, size.width)))
                .apply(container)
                .max_width(900)
                .apply(container)
                .center_x(Length::Fill)
                .padding(space.space_s)
        });
        let layers = [Some(container(picture).class(black).into()), note.map(Into::into), controls.map(Into::into)];
        Stack::with_children(layers.into_iter().flatten()).into()
    }

    fn film_controls(&self, full: bool, width: f32) -> Element<'_> {
        let t = self.texts;
        let space = theme::spacing();
        let jump = |symbol, label: &'static str, seconds| button::icon(sign(symbol)).large().name(label).tooltip(label).on_press(Message::Send(Command::Jump(seconds)));
        let (symbol, label) = if full { (FULL_END, t.full_end) } else { (FULL, t.full) };
        let full = button::icon(sign(symbol)).large().name(label).tooltip(label).on_press(Message::Film(Film::Full));
        let middle = row::with_capacity(3)
            .push(jump(icons::REWIND, t.rewind, BACK))
            .push(self.main_button().large())
            .push(jump(icons::FORWARD, t.forward, FORWARD))
            .spacing(space.space_xs)
            .align_y(Alignment::Center);
        let buttons = if width >= NARROW {
            // Beide Seiten sind gleich breit, damit die Knöpfe in der Mitte stehen.
            row::with_capacity(3)
                .push(container(self.loudness()).width(Length::Fill))
                .push(middle)
                .push(container(full).width(Length::Fill).align_x(Alignment::End))
        } else {
            row::with_capacity(2).push(container(middle).center_x(Length::Fill)).push(full)
        };
        let buttons = buttons.align_y(Alignment::Center);
        column::with_capacity(2).push(self.progress()).push(buttons).spacing(space.space_xxs).into()
    }
}

/// Das Bild selbst und was mit der Maus darauf geschieht.
struct Show {
    screen: Screen,
    playing: bool,
    controls: bool,
    stays: bool,
}

#[derive(Default)]
struct Pointer {
    last: Option<Point>,
    moved: Option<Instant>,
    click: Option<click::Click>,
}

impl Show {
    fn press(&self, pointer: &mut Pointer, at: Point, finger: bool) -> Option<Message> {
        let click = click::Click::new(at, mouse::Button::Left, pointer.click);
        pointer.click = Some(click);
        pointer.moved = Some(Instant::now());
        match click.kind() {
            click::Kind::Double => Some(Message::Film(Film::Full)),
            // Ein Finger schwebt nicht: Er holt die Bedienung und schickt sie wieder weg.
            _ if finger => Some(Message::Film(Film::Show(!self.controls))),
            _ => (!self.controls).then_some(Message::Film(Film::Show(true))),
        }
    }
}

impl shader::Program<Message> for Show {
    type State = Pointer;
    type Primitive = Shot;

    fn update(&self, pointer: &mut Pointer, event: &Event, bounds: Rectangle, cursor: mouse::Cursor) -> Option<shader::Action<Message>> {
        let message = match event {
            Event::Window(window::Event::RedrawRequested(now)) => {
                let since = *pointer.moved.get_or_insert(*now);
                if self.controls && !self.stays && *now > since + REST {
                    return Some(shader::Action::publish(Message::Film(Film::Show(false))));
                }
                let due = self.screen.due().filter(|_| self.playing || self.screen.loading());
                return due.map(shader::Action::request_redraw_at);
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let last = *pointer.last.get_or_insert(*position);
                if last.distance(*position) < SLOP {
                    return None;
                }
                (pointer.last, pointer.moved) = (Some(*position), Some(Instant::now()));
                (!self.controls).then_some(Message::Film(Film::Show(true)))
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => self.press(pointer, cursor.position_over(bounds)?, false),
            Event::Touch(touch::Event::FingerPressed { position, .. }) if bounds.contains(*position) => self.press(pointer, *position, true),
            // Auch wer an einem Regler zieht oder tippt, ist noch da.
            Event::Mouse(_) | Event::Touch(_) | Event::Keyboard(_) => {
                pointer.moved = Some(Instant::now());
                None
            }
            _ => None,
        };
        message.map(shader::Action::publish)
    }

    fn draw(&self, _: &Pointer, _: mouse::Cursor, _: Rectangle) -> Shot {
        Shot(self.screen.now())
    }

    fn mouse_interaction(&self, _: &Pointer, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if !self.controls && !self.stays && cursor.is_over(bounds) { mouse::Interaction::Hidden } else { mouse::Interaction::default() }
    }
}

struct Shot(Option<Arc<Picture>>);

impl std::fmt::Debug for Shot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Bild bei {:?}", self.0.as_ref().map(|picture| picture.time))
    }
}

/// Was die Grafikkarte zum Zeichnen braucht. Die Farben rechnet sie selbst um, das wäre für den Prozessor viel Arbeit.
struct Painter {
    pipeline: wgpu::RenderPipeline,
    frame: wgpu::Buffer,
    smooth: wgpu::Sampler,
    linear: bool,
    /// Bild und Platz dafür; gleich grosse Bilder benutzen ihn wieder.
    loaded: Option<(Arc<Picture>, [wgpu::Texture; 3], wgpu::BindGroup)>,
}

/// Breite und Höhe der drei Auszüge.
fn planes(picture: &Picture) -> [(u32, u32); 3] {
    let (width, height) = (picture.width, picture.height);
    let half = (width.div_ceil(2), height.div_ceil(2));
    [(width, height), half, half]
}

/// Welchen Anteil der Fläche das Bild füllt, ohne verzerrt zu sein.
fn fit(picture: (f32, f32), bounds: Size) -> [f32; 2] {
    let (across, down) = (bounds.width / picture.0, bounds.height / picture.1);
    let scale = across.min(down);
    [scale / across, scale / down]
}

impl shader::Pipeline for Painter {
    fn new(device: &wgpu::Device, _: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::include_wgsl!("film.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Video"),
            layout: None,
            vertex: wgpu::VertexState { module: &module, entry_point: Some("corner"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("colour"), compilation_options: Default::default(), targets: &[Some(format.into())] }),
            multiview_mask: None,
            cache: None,
        });
        let frame = device.create_buffer(&wgpu::BufferDescriptor { label: Some("Video"), size: 16, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        let smooth = device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
        Painter { pipeline, frame, smooth, linear: format.is_srgb(), loaded: None }
    }
}

impl Painter {
    fn room(&self, device: &wgpu::Device, picture: &Picture) -> ([wgpu::Texture; 3], wgpu::BindGroup) {
        let textures = planes(picture).map(|(width, height)| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Video"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        });
        let views = textures.each_ref().map(|texture| texture.create_view(&Default::default()));
        let mut entries = vec![
            wgpu::BindGroupEntry { binding: 0, resource: self.frame.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.smooth) },
        ];
        entries.extend((2..).zip(&views).map(|(binding, view)| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(view) }));
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("Video"), layout: &self.pipeline.get_bind_group_layout(0), entries: &entries });
        (textures, group)
    }
}

impl Primitive for Shot {
    type Pipeline = Painter;

    fn prepare(&self, painter: &mut Painter, device: &wgpu::Device, queue: &wgpu::Queue, bounds: &Rectangle, _: &Viewport) {
        let Some(picture) = &self.0 else { return painter.loaded = None };
        let [x, y] = fit((picture.width as f32, picture.height as f32), bounds.size());
        let frame: Vec<u8> = [x, y, f32::from(u8::from(painter.linear)), 0.0].iter().flat_map(|part| part.to_ne_bytes()).collect();
        queue.write_buffer(&painter.frame, 0, &frame);
        let (textures, group) = match painter.loaded.take() {
            Some((old, textures, group)) if Arc::ptr_eq(&old, picture) => return painter.loaded = Some((old, textures, group)),
            Some((old, textures, group)) if (old.width, old.height) == (picture.width, picture.height) => (textures, group),
            _ => painter.room(device, picture),
        };
        let mut data = &picture.planes[..];
        for (texture, (width, height)) in textures.iter().zip(planes(picture)) {
            let (plane, rest) = data.split_at((width * height) as usize);
            data = rest;
            queue.write_texture(
                texture.as_image_copy(),
                plane,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width), rows_per_image: None },
                wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            );
        }
        painter.loaded = Some((picture.clone(), textures, group));
    }

    fn draw(&self, painter: &Painter, pass: &mut wgpu::RenderPass<'_>) -> bool {
        if let Some((_, _, group)) = &painter.loaded {
            pass.set_pipeline(&painter.pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.draw(0..4, 0..1);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_keeps_its_shape() {
        let near = |a: [f32; 2], b: [f32; 2]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.001);
        assert!(near([1.0, 1.0], fit((1280.0, 720.0), Size::new(1920.0, 1080.0))));
        assert!(near([1.0, 0.421_875], fit((1280.0, 720.0), Size::new(720.0, 960.0))));
        assert!(near([0.75, 1.0], fit((640.0, 480.0), Size::new(1600.0, 900.0))));
    }
}

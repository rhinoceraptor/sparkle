//! What everything looks like. The pages are made in two steps: a struct with what's
//! on it, and then the view, which borrows from that.

use amp_list::SLOTS;
use buoyant::environment::DefaultEnvironment;
use buoyant::primitives;
use buoyant::render::Render;
use buoyant::render_target::{EmbeddedGraphicsRenderTarget, RenderTarget};
use buoyant::view::prelude::*;
use buoyant::{if_view, match_view};
use embedded_graphics::mono_font::MonoFont;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::{DrawTarget, RgbColor};
use heapless::Vec;
use profont::{
    PROFONT_9_POINT, PROFONT_12_POINT, PROFONT_14_POINT, PROFONT_18_POINT, PROFONT_24_POINT,
};
use spark_protocol::models::{REVERB_TYPES, Slot};
use spark_protocol::{AmpName, Tone};

use crate::button::{Buttons, Touchable};
use crate::symbols::{self, Symbol};
use crate::{Button, Canvas, EFFECTS, PRESETS, SCREEN, Save, Ui, dials, tuner};

/// Around what's visible of a button. It responds to touches there too.
pub const MARGIN: u32 = 4;
/// The outline is in the margin, so it doesn't cover anything.
const OUTLINE_MARGIN: u32 = 2;
const OUTLINE_WIDTH: u32 = 2;
/// Between a symbol and the name below it.
const SYMBOL_GAP: u32 = 4;

pub const BACKGROUND: Rgb565 = Rgb565::BLACK;
pub const BUTTON: Rgb565 = Rgb565::new(6, 12, 6);
pub const ACTIVE_BUTTON: Rgb565 = Rgb565::new(26, 24, 0);
pub const TEXT: Rgb565 = Rgb565::WHITE;

const BAR_HEIGHT: u32 = 44;
/// Everything below the amps.
pub const BODY_HEIGHT: u32 = SCREEN.height - BAR_HEIGHT;
const AMP_WIDTH: u32 = 75;
const PRESETS_WIDTH: u32 = 80;
const NAME_HEIGHT: u32 = 36;
const EFFECTS_HEIGHT: u32 = 92;

const MODEL_COLUMNS: usize = 3;
const MODEL_ROWS: usize = 5;
pub const MODELS_PER_PAGE: usize = MODEL_ROWS * MODEL_COLUMNS;
/// The height of a row of models, and of the buttons below them.
pub const ROW_HEIGHT: u32 = BODY_HEIGHT / (MODEL_ROWS as u32 + 1);

/// A font, and a smaller one for texts that don't fit.
pub type Fonts = [&'static MonoFont<'static>; 2];
const BAR_FONTS: Fonts = [&PROFONT_12_POINT, &PROFONT_9_POINT];
const PRESET_FONTS: Fonts = [&PROFONT_24_POINT, &PROFONT_18_POINT];
const NAME_FONTS: Fonts = [&PROFONT_24_POINT, &PROFONT_14_POINT];
pub const AMP_FONTS: Fonts = [&PROFONT_18_POINT, &PROFONT_12_POINT];
pub const EFFECT_FONTS: Fonts = [&PROFONT_12_POINT, &PROFONT_9_POINT];
pub const MODEL_FONTS: Fonts = [&PROFONT_14_POINT, &PROFONT_12_POINT];
pub const NAVIGATION_FONTS: Fonts = [&PROFONT_24_POINT, &PROFONT_18_POINT];

/// Draws the whole screen.
pub fn draw<D: DrawTarget<Color = Rgb565>>(
    ui: &Ui,
    names: &[Option<AmpName>; SLOTS],
    selected: Option<usize>,
    canvas: &mut Canvas,
    display: &mut D,
) -> Result<(), D::Error> {
    let screen = Screen::new(ui, names, selected);
    let (tree, _) = place(&screen.view());
    canvas.draw(display, |band, top| {
        let Ok(()) = band.clear(BACKGROUND);
        EmbeddedGraphicsRenderTarget::new(band).with_layer(
            |layer| layer.offset(primitives::Point::new(0, -top)),
            |target| tree.render(target, &TEXT),
        );
    })
}

/// Where the buttons on the screen are.
pub fn buttons(ui: &Ui, names: &[Option<AmpName>; SLOTS], selected: Option<usize>) -> Buttons {
    place(&Screen::new(ui, names, selected).view()).1
}

/// Decides where everything goes. We don't use animations, so there's no state to keep.
fn place<V: View<Rgb565, Buttons>>(view: &V) -> (V::Renderables, Buttons) {
    let mut buttons = Buttons::default();
    let environment = DefaultEnvironment::non_animated();
    let mut state = view.build_state(&mut buttons);
    let layout = view.layout(&SCREEN.into(), &environment, &mut buttons, &mut state);
    let origin = primitives::Point::zero();
    let tree = view.render_tree(
        &layout.sublayouts,
        origin,
        &environment,
        &mut buttons,
        &mut state,
    );
    (tree, buttons)
}

pub fn clear<D: DrawTarget<Color = Rgb565>>(display: &mut D) -> Result<(), D::Error> {
    display.clear(BACKGROUND)
}

/// Draws a cross to tap, for calibrating the touch screen.
pub fn draw_target<D: DrawTarget<Color = Rgb565>>(
    display: &mut D,
    target: embedded_graphics::geometry::Point,
    message: &str,
) -> Result<(), D::Error> {
    clear(display)?;
    let cross = ZStack::new((Rectangle.frame_sized(31, 3), Rectangle.frame_sized(3, 31)));
    let view = ZStack::new((
        label(message, BACKGROUND, NAME_FONTS),
        cross.offset(target.x - 15, target.y - 15),
    ))
    .with_alignment(Alignment::TopLeading);
    let (tree, _) = place(&view);
    tree.render(&mut EmbeddedGraphicsRenderTarget::new(display), &TEXT);
    Ok(())
}

pub fn button_color(is_active: bool) -> Rgb565 {
    if is_active { ACTIVE_BUTTON } else { BUTTON }
}

/// A button with a text on it.
pub struct Item<'a> {
    button: Button,
    text: &'a str,
    color: Rgb565,
}

impl<'a> Item<'a> {
    pub fn new(button: Button, text: &'a str, color: Rgb565) -> Self {
        Self {
            button,
            text,
            color,
        }
    }

    /// Invisible if there's no use for it.
    fn shown_if(is_shown: bool, item: Self) -> Self {
        match is_shown {
            true => item,
            false => Self::new(item.button, "", BACKGROUND),
        }
    }
}

pub fn button(item: &Item<'_>, fonts: Fonts) -> impl View<Rgb565, Buttons> {
    Touchable::new(item.button, label(item.text, item.color, fonts))
}

/// Fills an area, with a text in the middle.
pub fn label(text: &str, color: Rgb565, fonts: Fonts) -> impl View<Rgb565, Buttons> {
    face(color, fitting_text(text, fonts))
}

/// Fills an area, with something in the middle. Whatever doesn't fit is cut off.
fn face(color: Rgb565, content: impl View<Rgb565, Buttons>) -> impl View<Rgb565, Buttons> {
    // The rectangle decides the size, so that high contents don't change it.
    Rectangle
        .foreground_color(color)
        .overlay(Alignment::Center, content)
        .clipped()
        .padding(Edges::All, MARGIN)
}

/// In the first font if it fits, or else in the second one. If that doesn't either, it
/// takes several lines.
pub fn fitting_text(text: &str, fonts: Fonts) -> impl View<Rgb565, Buttons> {
    let [large, small] = fonts.map(|font| {
        Text::new(text, font).multiline_text_alignment(HorizontalTextAlignment::Center)
    });
    // Otherwise lines that are a little too high for their frame disappear.
    ViewThatFits::new(FitAxis::Horizontal, large)
        .or(small)
        .fixed_size(false, true)
}

/// Shows what the knob is for.
pub fn outline(is_shown: bool) -> impl View<Rgb565, Buttons> {
    if_view!((is_shown) {
        Rectangle
            .stroked(OUTLINE_WIDTH)
            .foreground_color(TEXT)
            .padding(Edges::All, OUTLINE_MARGIN)
    })
}

struct Screen<'a> {
    amps: [Item<'a>; SLOTS],
    actions: [Item<'a>; 3],
    page: Page<'a>,
}

/// What's below the amps.
#[allow(
    clippy::large_enum_variant,
    reason = "there's no heap, and only one of these at a time"
)]
enum Page<'a> {
    Message(MessagePage<'a>),
    Effects(EffectsPage<'a>),
    Models(ModelsPage<'a>),
    Dials(dials::Page<'a>),
    Tuner(tuner::Page),
}

impl<'a> Screen<'a> {
    fn new(ui: &'a Ui, names: &'a [Option<AmpName>; SLOTS], selected: Option<usize>) -> Self {
        let amps = core::array::from_fn(|slot| {
            let color = button_color(selected == Some(slot));
            let name = names[slot].as_deref();
            let item = Item::new(Button::Amp(slot), name.unwrap_or_default(), color);
            Item::shown_if(name.is_some(), item)
        });
        Self {
            amps,
            actions: actions(ui),
            page: Page::new(ui),
        }
    }

    fn view(&self) -> impl View<Rgb565, Buttons> {
        let bar = HStack::new((
            ForEach::<SLOTS>::new_horizontal(&self.amps, |amp| button(amp, BAR_FONTS))
                .frame()
                .with_width(AMP_WIDTH * SLOTS as u32),
            ForEach::<3>::new_horizontal(&self.actions, |action| button(action, BAR_FONTS)),
        ));
        let page = match_view!(&self.page, {
            Page::Message(page) => page.view(),
            Page::Effects(page) => page.view(),
            Page::Models(page) => page.view(),
            Page::Dials(page) => page.view(),
            Page::Tuner(page) => page.view(),
        });
        VStack::new((
            bar.frame().with_height(BAR_HEIGHT),
            page.frame().with_height(BODY_HEIGHT),
        ))
    }
}

/// The buttons to the right of the amps.
fn actions(ui: &Ui) -> [Item<'_>; 3] {
    let save = match ui.save {
        Save::Idle => "Save",
        Save::Confirming => "Sure?",
        Save::Saving => "Saving",
        Save::Failed => "Failed",
    };
    let has_tuner = ui.has_tuner && ui.tone.is_some();
    let has_preset = ui.active_preset().is_some();
    let is_saving = ui.save == Save::Saving;
    [
        (Button::Tuner, "Tuner", has_tuner),
        (
            Button::Save,
            save,
            has_preset && (is_saving || ui.is_edited()),
        ),
        (Button::Reset, "Reset", has_preset),
    ]
    .map(|(button, text, is_offered)| {
        let color = button_color(button == Button::Save && !is_saving);
        Item::shown_if(is_offered, Item::new(button, text, color))
    })
}

impl<'a> Page<'a> {
    fn new(ui: &'a Ui) -> Self {
        let presets = || {
            core::array::from_fn(|index| {
                let number = index as u8 + 1;
                let is_active = ui.preset.is_some_and(|preset| preset.get() == number);
                let button = Button::Preset(core::num::NonZeroU8::MIN.saturating_add(index as u8));
                Item::new(button, PRESETS[index], button_color(is_active))
            })
        };
        let message = || {
            Self::Message(MessagePage {
                presets: presets(),
                message: &ui.message,
            })
        };
        match (ui.view, &ui.tone) {
            (crate::View::Effects, Some(tone)) => Self::Effects(EffectsPage {
                presets: presets(),
                name: &tone.name,
                amp: Effect::new(tone, Slot::Amp, ui.outlined),
                effects: EFFECTS.map(|slot| Effect::new(tone, slot, ui.outlined)),
            }),
            (crate::View::Models { slot, page }, _) => {
                Self::Models(ModelsPage::new(ui, slot, page))
            }
            (crate::View::Dials { slot }, tone) => {
                let title = tone.as_ref().map_or("", |tone| name(tone, slot));
                Self::Dials(dials::Page::new(ui, slot, title))
            }
            (crate::View::Tuner, _) => Self::Tuner(ui.tuner.page()),
            (crate::View::Message, _) | (crate::View::Effects, None) => message(),
        }
    }
}

fn preset_buttons<'a>(presets: &'a [Item<'a>; PRESETS.len()]) -> impl View<Rgb565, Buttons> {
    ForEach::<{ PRESETS.len() }>::new_vertical(presets, |preset| button(preset, PRESET_FONTS))
        .frame_sized(PRESETS_WIDTH, BODY_HEIGHT - EFFECTS_HEIGHT)
}

struct MessagePage<'a> {
    presets: [Item<'a>; PRESETS.len()],
    message: &'a str,
}

impl MessagePage<'_> {
    fn view(&self) -> impl View<Rgb565, Buttons> {
        HStack::new((
            preset_buttons(&self.presets),
            label(self.message, BACKGROUND, NAME_FONTS),
        ))
        .with_alignment(VerticalAlignment::Top)
    }
}

/// The presets are down the left, and the effects are along the bottom. The amp model
/// is in what's left between them, below the name of the tone.
struct EffectsPage<'a> {
    presets: [Item<'a>; PRESETS.len()],
    name: &'a str,
    amp: Effect<'a>,
    effects: [Effect<'a>; EFFECTS.len()],
}

impl EffectsPage<'_> {
    fn view(&self) -> impl View<Rgb565, Buttons> {
        let main = VStack::new((
            label(self.name, BACKGROUND, NAME_FONTS)
                .frame()
                .with_height(NAME_HEIGHT),
            self.amp.view(),
        ));
        let effects = ForEach::<{ EFFECTS.len() }>::new_horizontal(&self.effects, Effect::view);
        VStack::new((
            HStack::new((preset_buttons(&self.presets), main)),
            effects.frame().with_height(EFFECTS_HEIGHT),
        ))
    }
}

/// An effect or the amp model.
struct Effect<'a> {
    slot: Slot,
    symbol: Symbol,
    name: &'a str,
    is_on: bool,
    is_outlined: bool,
}

impl<'a> Effect<'a> {
    fn new(tone: &'a Tone, slot: Slot, outlined: Option<Slot>) -> Self {
        Self {
            slot,
            symbol: Symbol::new(symbols::in_use(tone, slot)),
            name: name(tone, slot),
            is_on: tone.effect(slot).is_on,
            is_outlined: outlined == Some(slot),
        }
    }

    /// Its symbol, and its name below.
    fn view(&self) -> impl View<Rgb565, Buttons> {
        let fonts = match self.slot {
            Slot::Amp => AMP_FONTS,
            _ => EFFECT_FONTS,
        };
        let content = VStack::new((Image::new(&self.symbol), name_lines(self.name, fonts)))
            .with_spacing(SYMBOL_GAP);
        let face = face(button_color(self.is_on), content)
            .overlay(Alignment::Center, outline(self.is_outlined));
        Touchable::new(Button::Effect(self.slot), face)
    }
}

/// Splits a name over two lines if it doesn't fit on one in the largest font.
fn name_lines(name: &str, fonts: Fonts) -> impl View<Rgb565, Buttons> {
    let (first, rest) = split_name(name);
    let lines = VStack::new((
        fitting_text(first, fonts),
        rest.map(|rest| fitting_text(rest, fonts)),
    ));
    ViewThatFits::new(FitAxis::Horizontal, Text::new(name, fonts[0])).or(lines)
}

pub fn split_name(name: &str) -> (&str, Option<&str>) {
    match name.split_once(' ') {
        Some((first, rest)) => (first, Some(rest)),
        None => (name, None),
    }
}

/// What to call what's in a slot.
fn name(tone: &Tone, slot: Slot) -> &str {
    match slot {
        Slot::Reverb => REVERB_TYPES
            .get(usize::from(tone.reverb_type))
            .copied()
            .unwrap_or("Reverb"),
        _ => slot.model_name(&tone.effect(slot).model),
    }
}

/// The list of models, which goes from left to right, then down.
struct ModelsPage<'a> {
    rows: Vec<Vec<Item<'a>, MODEL_COLUMNS>, MODEL_ROWS>,
    navigation: [Item<'a>; 4],
}

impl ModelsPage<'_> {
    fn new(ui: &Ui, slot: Slot, page: usize) -> Self {
        let choices = ui.choices(slot).skip(page * MODELS_PER_PAGE);
        let mut items = choices.enumerate().map(|(position, choice)| {
            let color = button_color(choice.is_selected);
            Item::new(Button::Model(position), choice.name, color)
        });
        let rows = (0..MODEL_ROWS).map(|_| items.by_ref().take(MODEL_COLUMNS).collect());
        let navigation = [
            (Button::Back, "Back", true),
            (Button::Dials, "Dials", true),
            (Button::PreviousPage, "<", page > 0),
            (Button::NextPage, ">", page + 1 < ui.pages(slot)),
        ];
        Self {
            rows: rows.collect(),
            navigation: navigation.map(|(button, text, is_shown)| {
                Item::shown_if(is_shown, Item::new(button, text, BUTTON))
            }),
        }
    }

    fn view(&self) -> impl View<Rgb565, Buttons> {
        let models = ForEach::<MODEL_ROWS>::new_vertical(&self.rows, |row| {
            ForEach::<MODEL_COLUMNS>::new_horizontal(row, |model| {
                button(model, MODEL_FONTS)
                    .frame()
                    .with_width(SCREEN.width / MODEL_COLUMNS as u32)
            })
            .frame()
            .with_height(ROW_HEIGHT)
        })
        .with_alignment(HorizontalAlignment::Leading);
        let navigation =
            ForEach::<4>::new_horizontal(&self.navigation, |item| button(item, NAVIGATION_FONTS));
        VStack::new((models, navigation.frame().with_height(ROW_HEIGHT)))
            .with_alignment(HorizontalAlignment::Leading)
    }
}

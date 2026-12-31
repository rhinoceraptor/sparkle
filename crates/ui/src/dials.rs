//! The page with the dials of a model. Knobs are sliders, with a button on each
//! end for small steps.

use core::fmt::Write;

use buoyant::if_view;
use buoyant::view::prelude::*;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::primitives::Rectangle as Area;
use heapless::{String, Vec};
use profont::{PROFONT_12_POINT, PROFONT_14_POINT, PROFONT_18_POINT, PROFONT_24_POINT};
use spark_protocol::Tone;
use spark_protocol::models::{Dial, Slot};

use crate::button::{Buttons, Touchable};
use crate::views::{
    ACTIVE_BUTTON, BACKGROUND, BODY_HEIGHT, BUTTON, Fonts, Item, MARGIN, NAVIGATION_FONTS,
    ROW_HEIGHT, button, button_color, fitting_text, label, outline,
};
use crate::{Button, Ui};

/// Between the end of a slider and its text.
const PADDING: u32 = 8;
const FONTS: Fonts = [&PROFONT_14_POINT, &PROFONT_12_POINT];
const STEP_FONTS: Fonts = [&PROFONT_24_POINT, &PROFONT_18_POINT];
const MAX_DIALS: usize = 8;

/// A dial of a model that's in use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    pub number: u8,
    name: String<16>,
    pub is_switch: bool,
    /// In percent.
    pub value: u8,
}

/// The dials of what's in a slot. All of them if it's a model that we don't
/// know, or else the ones that the app has too.
pub fn settings(tone: &Tone, slot: Slot) -> impl Iterator<Item = Setting> {
    let effect = tone.effect(slot);
    let known = slot.dials(&effect.model);
    let values = effect.dials.iter().enumerate();
    values.map_while(move |(index, &value)| {
        let mut name = String::new();
        let mut is_switch = false;
        let written = match known {
            None => write!(name, "Dial {}", index + 1),
            Some(dials) => match dials.get(index)? {
                Dial::Knob(known) => name.write_str(known),
                Dial::Switch(known) => {
                    is_switch = true;
                    name.write_str(known)
                }
            },
        };
        // The tests check that the names fit.
        written.ok()?;
        Some(Setting {
            number: index as u8,
            name,
            is_switch,
            value,
        })
    })
}

impl Setting {
    pub fn is_on(&self) -> bool {
        self.value >= 50
    }
}

/// The value for a touch on a slider, or past either end.
pub fn value_at(area: Area, x: i32) -> u8 {
    let slider = area.offset(-(MARGIN as i32));
    let width = slider.size.width as i32;
    let x = (x - slider.top_left.x).clamp(0, width);
    ((x * 100 + width / 2) / width) as u8
}

/// How much of a slider is filled.
pub fn filled(width: u32, value: u8) -> u32 {
    width * u32::from(value) / 100
}

pub struct Page<'a> {
    rows: Vec<Row, MAX_DIALS>,
    back: Item<'a>,
    /// The name of the model that they belong to.
    title: &'a str,
}

struct Row {
    index: usize,
    setting: Setting,
    height: u32,
    /// Whether the knob turns this one.
    is_outlined: bool,
}

impl<'a> Page<'a> {
    pub fn new(ui: &Ui, slot: Slot, title: &'a str) -> Self {
        let count = ui.settings(slot).count() as u32;
        // As high as the models, if there's enough room.
        let height = ((BODY_HEIGHT - ROW_HEIGHT) / count.max(1)).min(ROW_HEIGHT);
        let rows = ui.settings(slot).enumerate().map(|(index, setting)| Row {
            index,
            setting,
            height,
            is_outlined: index == ui.dial,
        });
        Self {
            rows: rows.take(MAX_DIALS).collect(),
            back: Item::new(Button::Back, "Back", BUTTON),
            title,
        }
    }

    pub fn view(&self) -> impl View<Rgb565, Buttons> {
        let navigation = HStack::new((
            button(&self.back, NAVIGATION_FONTS)
                .frame()
                .with_width(crate::SCREEN.width / 4),
            label(self.title, BACKGROUND, NAVIGATION_FONTS),
        ));
        VStack::new((
            ForEach::<MAX_DIALS>::new_vertical(&self.rows, Row::view),
            Spacer::default(),
            navigation.frame().with_height(ROW_HEIGHT),
        ))
    }
}

impl Row {
    fn view(&self) -> impl View<Rgb565, Buttons> {
        let row = if_view!((self.setting.is_switch) {
            self.switch()
        } else {
            HStack::new((
                step(Button::Decrease(self.index), "-"),
                self.slider(),
                step(Button::Increase(self.index), "+"),
            ))
        });
        row.frame()
            .with_height(self.height)
            .overlay(Alignment::Center, outline(self.is_outlined))
    }

    fn switch(&self) -> impl View<Rgb565, Buttons> {
        let is_on = self.setting.is_on();
        let value = Text::new(if is_on { "On" } else { "Off" }, FONTS[0]);
        let texts = self
            .texts(value)
            .background_color(button_color(is_on), Rectangle);
        Touchable::new(
            Button::Slider(self.index),
            texts.padding(Edges::All, MARGIN),
        )
    }

    fn slider(&self) -> impl View<Rgb565, Buttons> {
        let value = self.setting.value;
        // Like the app, which goes from 0 to 10.
        let number = Text::new_fmt::<4>(format_args!("{}.{}", value / 10, value % 10), FONTS[0]);
        let bar = GeometryReader::new(move |size| {
            HStack::new((
                Rectangle
                    .foreground_color(ACTIVE_BUTTON)
                    .frame()
                    .with_width(filled(size.width, value)),
                Rectangle.foreground_color(BUTTON),
            ))
        });
        let texts = self.texts(number).background(Alignment::Center, bar);
        Touchable::new(
            Button::Slider(self.index),
            texts.padding(Edges::All, MARGIN),
        )
    }

    /// The name on the left, and the value on the right.
    fn texts(&self, value: impl View<Rgb565, Buttons>) -> impl View<Rgb565, Buttons> {
        HStack::new((
            fitting_text(&self.setting.name, FONTS),
            Spacer::default(),
            value,
        ))
        .padding(Edges::Horizontal, PADDING)
        .flex_infinite_height(VerticalAlignment::Center)
    }
}

/// A square button for a small step.
fn step(name: Button, text: &str) -> impl View<Rgb565, Buttons> {
    Touchable::new(name, label(text, BUTTON, STEP_FONTS))
        .frame()
        .with_width(ROW_HEIGHT)
}

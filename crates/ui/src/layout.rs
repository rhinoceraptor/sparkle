//! Which button is where. The areas are what the buttons respond to, including
//! the margin around them.

use core::num::NonZeroU8;

use amp_list::SLOTS;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use spark_protocol::models::Slot;

use crate::{Button, MARGIN, View};

pub const SCREEN: Size = Size::new(480, 320);

pub const PRESETS: [&str; 4] = ["1", "2", "3", "4"];

/// The effects along the bottom, in the order of the signal chain.
pub const EFFECTS: [Slot; 6] = [
    Slot::Gate,
    Slot::Compressor,
    Slot::Drive,
    Slot::Modulation,
    Slot::Delay,
    Slot::Reverb,
];

const AMP_CELL: Size = Size::new(90, 44);
/// These are to the right of the amps.
const PRESET_ACTIONS: [Button; 2] = [Button::Save, Button::Reset];
const PRESET_ACTION_CELL: Size = Size::new(
    (SCREEN.width - AMP_CELL.width * SLOTS as u32) / PRESET_ACTIONS.len() as u32,
    AMP_CELL.height,
);
const EFFECT_CELL: Size = Size::new(SCREEN.width / EFFECTS.len() as u32, 92);

/// Everything below the amps.
pub const BODY: Rectangle = Rectangle::new(
    Point::new(0, AMP_CELL.height as i32),
    Size::new(SCREEN.width, SCREEN.height - AMP_CELL.height),
);

/// The presets are down the left, between the amps and the effects.
const PRESET_CELL: Size = Size::new(
    80,
    (BODY.size.height - EFFECT_CELL.height) / PRESETS.len() as u32,
);
/// What's left between them.
const MAIN: Rectangle = Rectangle::new(
    Point::new(PRESET_CELL.width as i32, BODY.top_left.y),
    Size::new(
        SCREEN.width - PRESET_CELL.width,
        BODY.size.height - EFFECT_CELL.height,
    ),
);

const NAME_HEIGHT: u32 = 36;
const TUNER_WIDTH: u32 = 80;
/// The name of the tone.
pub const NAME: Rectangle = Rectangle::new(
    MAIN.top_left,
    Size::new(MAIN.size.width - TUNER_WIDTH, NAME_HEIGHT),
);
/// The button for the tuner, next to that.
pub const TUNER: Rectangle = Rectangle::new(
    Point::new((SCREEN.width - TUNER_WIDTH) as i32, MAIN.top_left.y),
    Size::new(TUNER_WIDTH, NAME_HEIGHT),
);
/// The amp model.
const AMP_MODEL: Rectangle = Rectangle::new(
    Point::new(MAIN.top_left.x, MAIN.top_left.y + NAME_HEIGHT as i32),
    Size::new(MAIN.size.width, MAIN.size.height - NAME_HEIGHT),
);

/// Instead of the amp model and the effects, if there's no amp.
pub const MESSAGE: Rectangle =
    Rectangle::new(MAIN.top_left, Size::new(MAIN.size.width, BODY.size.height));

/// The list of models covers all of the body.
const MODEL_COLUMNS: usize = 3;
const MODEL_ROWS: usize = 5;
pub const MODELS_PER_PAGE: usize = MODEL_ROWS * MODEL_COLUMNS;
const MODEL_CELL: Size = Size::new(
    BODY.size.width / MODEL_COLUMNS as u32,
    BODY.size.height / (MODEL_ROWS as u32 + 1),
);

/// The row below the models or dials.
const NAVIGATION: [Button; 4] = [
    Button::Back,
    Button::Dials,
    Button::PreviousPage,
    Button::NextPage,
];
const NAVIGATION_CELL: Size = Size::new(SCREEN.width / NAVIGATION.len() as u32, MODEL_CELL.height);
/// The name of the model that the dials belong to, next to the button to go back.
pub const TITLE: Rectangle = Rectangle::new(
    Point::new(
        NAVIGATION_CELL.width as i32,
        (SCREEN.height - NAVIGATION_CELL.height) as i32,
    ),
    Size::new(SCREEN.width - NAVIGATION_CELL.width, NAVIGATION_CELL.height),
);

/// The dials cover the body too. The buttons for small steps are square.
const DIALS_HEIGHT: u32 = BODY.size.height - NAVIGATION_CELL.height;
const STEP_WIDTH: u32 = MODEL_CELL.height;

/// What was touched. `dials` is how many there are, if that's what we're showing.
pub fn button_at(view: View, dials: usize, point: Point) -> Option<Button> {
    if view == View::Tuner {
        return Some(Button::CloseTuner);
    }
    if let Some(slot) = (0..SLOTS).find(|&slot| amp_cell(slot).contains(point)) {
        return Some(Button::Amp(slot));
    }
    if let Some(action) = PRESET_ACTIONS
        .into_iter()
        .find(|&action| preset_action_cell(action).contains(point))
    {
        return Some(action);
    }
    match view {
        View::Models { .. } => {
            let model = (0..MODELS_PER_PAGE)
                .find(|&index| model_cell(index).contains(point))
                .map(Button::Model);
            return model.or_else(|| navigation_at(point));
        }
        View::Dials { .. } => {
            let dial = (0..dials).find_map(|row| dial_cells(row, dials).button_at(row, point));
            // The others are covered by the title.
            let back = || navigation_at(point).filter(|&button| button == Button::Back);
            return dial.or_else(back);
        }
        View::Message | View::Effects | View::Tuner => {}
    }
    if let Some(index) = (0..PRESETS.len()).find(|&index| preset_cell(index).contains(point)) {
        return NonZeroU8::new(index as u8 + 1).map(Button::Preset);
    }
    if view != View::Effects {
        return None;
    }
    if TUNER.contains(point) {
        return Some(Button::Tuner);
    }
    Slot::ALL
        .into_iter()
        .find(|&slot| effect_cell(slot).contains(point))
        .map(Button::Effect)
}

fn navigation_at(point: Point) -> Option<Button> {
    NAVIGATION
        .into_iter()
        .find(|&button| navigation_cell(button).contains(point))
}

pub fn amp_cell(slot: usize) -> Rectangle {
    Rectangle::new(Point::new(slot as i32 * AMP_CELL.width as i32, 0), AMP_CELL)
}

/// Where the buttons to save and reset the preset are.
pub fn preset_action_cell(action: Button) -> Rectangle {
    let amps = AMP_CELL.width * SLOTS as u32;
    row_cell(&PRESET_ACTIONS, action, amps, 0, PRESET_ACTION_CELL)
}

/// Where a button of the row at the bottom is.
pub fn navigation_cell(button: Button) -> Rectangle {
    row_cell(&NAVIGATION, button, 0, TITLE.top_left.y, NAVIGATION_CELL)
}

/// Where a button is in a row of them. It's empty if it isn't in there.
fn row_cell(row: &[Button], button: Button, left: u32, y: i32, size: Size) -> Rectangle {
    match row.iter().position(|&other| other == button) {
        Some(index) => {
            let x = left + index as u32 * size.width;
            Rectangle::new(Point::new(x as i32, y), size)
        }
        None => Rectangle::zero(),
    }
}

pub fn preset_cell(index: usize) -> Rectangle {
    let y = BODY.top_left.y + index as i32 * PRESET_CELL.height as i32;
    Rectangle::new(Point::new(0, y), PRESET_CELL)
}

/// Where an effect is, or the amp model.
pub fn effect_cell(slot: Slot) -> Rectangle {
    match EFFECTS.iter().position(|&effect| effect == slot) {
        Some(index) => {
            let x = index as i32 * EFFECT_CELL.width as i32;
            let y = (SCREEN.height - EFFECT_CELL.height) as i32;
            Rectangle::new(Point::new(x, y), EFFECT_CELL)
        }
        None => AMP_MODEL,
    }
}

/// A place in the list of models, from left to right, then down.
pub fn model_cell(index: usize) -> Rectangle {
    let column = (index % MODEL_COLUMNS) as i32;
    let row = (index / MODEL_COLUMNS) as i32;
    let offset = Point::new(
        column * MODEL_CELL.width as i32,
        row * MODEL_CELL.height as i32,
    );
    Rectangle::new(BODY.top_left + offset, MODEL_CELL)
}

/// Where the parts of a dial are.
pub struct DialCells {
    pub decrease: Rectangle,
    slider: Rectangle,
    pub increase: Rectangle,
}

/// Where a dial is, out of `count` of them. They're as high as the models if
/// there's enough room.
pub fn dial_cells(row: usize, count: usize) -> DialCells {
    let height = (DIALS_HEIGHT / count.max(1) as u32).min(MODEL_CELL.height);
    let y = BODY.top_left.y + row as i32 * height as i32;
    let cell = |x: u32, width| Rectangle::new(Point::new(x as i32, y), Size::new(width, height));
    DialCells {
        decrease: cell(0, STEP_WIDTH),
        slider: cell(STEP_WIDTH, SCREEN.width - 2 * STEP_WIDTH),
        increase: cell(SCREEN.width - STEP_WIDTH, STEP_WIDTH),
    }
}

impl DialCells {
    /// The whole row.
    pub fn all(&self) -> Rectangle {
        let end = self.increase.top_left + self.increase.size - Point::new(1, 1);
        Rectangle::with_corners(self.decrease.top_left, end)
    }

    /// The part that fills up.
    pub fn slider(&self) -> Rectangle {
        self.slider.offset(-MARGIN)
    }

    /// Where the slider ends for a value in percent.
    pub fn position(&self, value: u8) -> i32 {
        let slider = self.slider();
        slider.top_left.x + (slider.size.width * u32::from(value) / 100) as i32
    }

    /// The value for a touch on the slider, or past either end.
    pub fn value_at(&self, x: i32) -> u8 {
        let slider = self.slider();
        let width = slider.size.width as i32;
        let x = (x - slider.top_left.x).clamp(0, width);
        ((x * 100 + width / 2) / width) as u8
    }

    fn button_at(&self, row: usize, point: Point) -> Option<Button> {
        if self.decrease.contains(point) {
            Some(Button::Decrease(row))
        } else if self.increase.contains(point) {
            Some(Button::Increase(row))
        } else {
            self.slider.contains(point).then_some(Button::Slider(row))
        }
    }
}

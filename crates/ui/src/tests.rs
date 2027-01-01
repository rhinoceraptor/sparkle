extern crate std;

use std::vec::Vec;

use amp_list::SLOTS;
use embedded_graphics::mono_font::MonoFont;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::primitives::PointsIter;
use spark_protocol::{Effect, Pitch};
use tinybmp::Bmp;

use super::*;
use crate::views::{
    ACTIVE_BUTTON, AMP_FONTS, BACKGROUND, EFFECT_FONTS, MARGIN, MODEL_FONTS, TEXT, split_name,
};

/// Remembers what color every pixel is, and how many were sent.
struct Display {
    pixels: Vec<Rgb565>,
    sent: usize,
}

impl Display {
    fn new() -> Self {
        Self {
            pixels: Vec::from([Rgb565::RED; 480 * 320]),
            sent: 0,
        }
    }

    fn pixel(&self, point: Point) -> Rgb565 {
        self.pixels[index(point)]
    }
}

impl OriginDimensions for Display {
    fn size(&self) -> Size {
        SCREEN
    }
}

impl DrawTarget for Display {
    type Color = Rgb565;
    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Rgb565>>,
    {
        for Pixel(point, color) in pixels {
            assert!(self.bounding_box().contains(point));
            self.pixels[index(point)] = color;
            self.sent += 1;
        }
        Ok(())
    }
}

fn index(point: Point) -> usize {
    (point.y * SCREEN.width as i32 + point.x) as usize
}

fn draw(screens: &Screens) -> Display {
    let mut display = Display::new();
    screens.draw(&mut Canvas::new(), &mut display).unwrap();
    display
}

fn picture(screens: &Screens) -> Vec<Rgb565> {
    draw(screens).pixels
}

fn area(screens: &Screens, button: Button) -> Rectangle {
    let buttons = screens.buttons();
    let found = buttons.all().iter().find(|(other, _)| *other == button);
    found.unwrap_or_else(|| panic!("there's no {button:?}")).1
}

/// Nothing is below this.
const BODY: Rectangle = Rectangle::new(Point::new(0, 44), Size::new(480, 276));

/// The first of the amps, which is the one that's shown.
struct Tester {
    screens: Screens,
}

impl core::ops::Deref for Tester {
    type Target = Ui;

    fn deref(&self) -> &Ui {
        &self.screens.amps[0]
    }
}

impl Tester {
    fn new() -> Self {
        Self {
            screens: Screens::new(),
        }
    }

    /// Opens the dials of what's in a slot.
    fn open_dials(&mut self, slot: Slot) {
        self.hold(slot);
        if self.view != (View::Dials { slot }) {
            assert_eq!(self.tap(Button::Dials), None);
        }
        assert_eq!(self.view, View::Dials { slot });
    }

    /// Connected to an amp with the newest firmware, on the first preset.
    fn connected() -> Self {
        let mut tester = Self::new();
        tester.show(Status::Connected);
        tester.show(Status::Received(Message::Firmware(0x0207_02C8)));
        let preset = NonZeroU8::new(1);
        tester.show(Status::Received(Message::HardwarePreset(preset)));
        tester.show(Status::Received(Message::Tone(tone())));
        tester
    }

    fn show(&mut self, status: Status) {
        self.screens.show(Update::Link(0, status));
    }

    fn touch(&mut self, touch: Touch) -> Option<Action> {
        self.input(Input::Touch(touch))
    }

    fn input(&mut self, input: Input) -> Option<Action> {
        self.screens.input(input).map(|(_, action)| action)
    }

    fn pedal(&mut self, pedal: Pedal) -> Option<Action> {
        self.input(Input::Pedal(pedal))
    }

    fn knob(&mut self, knob: Knob) -> Option<Action> {
        self.input(Input::Knob(knob))
    }

    fn area(&self, button: Button) -> Rectangle {
        area(&self.screens, button)
    }

    fn press(&mut self, button: Button) -> Option<Action> {
        self.touch(Touch::Press(self.area(button).center()))
    }

    /// Touches a button briefly.
    fn tap(&mut self, button: Button) -> Option<Action> {
        let action = self.press(button);
        action.or(self.touch(Touch::Release))
    }

    /// Touches a button for longer.
    fn hold(&mut self, slot: Slot) {
        assert_eq!(self.press(Button::Effect(slot)), None);
        assert_eq!(self.touch(Touch::Hold), None);
        assert_eq!(self.touch(Touch::Release), None);
    }

    fn is_active(&self, button: Button) -> bool {
        let corner = self.area(button).offset(-(MARGIN as i32)).top_left;
        draw(&self.screens).pixel(corner) == ACTIVE_BUTTON
    }

    fn picture(&self) -> Vec<Rgb565> {
        picture(&self.screens)
    }

    /// What's below the amps.
    fn body(&self) -> Vec<Rgb565> {
        self.picture().split_off(index(BODY.top_left))
    }
}

fn id(id: &str) -> ModelId {
    id.try_into().unwrap()
}

fn tone() -> Tone {
    let models: [(_, _, &[u8]); 7] = [
        ("bias.noisegate", true, &[20, 10, 0]),
        ("Compressor", false, &[40, 60]),
        ("Booster", true, &[80]),
        ("GK800", true, &[55, 21, 18, 25, 89]),
        ("GuitarEQ6", true, &[50, 50, 18, 57, 50, 50, 50]),
        ("DelayRe201", false, &[18, 18, 0, 69, 0]),
        ("bias.reverb", false, &[71, 9, 70, 71, 17, 17, 80]),
    ];
    Tone {
        name: "Clean Rich Reverb".try_into().unwrap(),
        effects: models
            .into_iter()
            .map(|(model, is_on, dials)| Effect {
                model: id(model),
                is_on,
                dials: dials.try_into().unwrap(),
            })
            .collect(),
        reverb_type: 8,
    }
}

fn switch(model: &str, is_on: bool) -> Command {
    let model = id(model);
    Command::SwitchEffect { model, is_on }
}

fn replace(from: &str, to: &str) -> Command {
    let (from, to) = (id(from), id(to));
    Command::ReplaceModel { from, to }
}

fn count_covered(cells: impl Iterator<Item = Rectangle>) -> Vec<i32> {
    let mut covered = Vec::from([0; 480 * 320]);
    for point in cells.flat_map(|cell| cell.points()) {
        covered[index(point)] += 1;
    }
    covered
}

#[test]
fn buttons_dont_overlap() {
    let mut tester = Tester::connected();
    let bar = SLOTS as i32 * 75 * 44 + 3 * 60 * 44;
    let count = |tester: &Tester| -> i32 {
        let buttons = tester.screens.buttons();
        let covered = count_covered(buttons.all().iter().map(|(_, area)| *area));
        assert!(covered.iter().all(|&count| count <= 1));
        covered.iter().sum()
    };
    // Only the name of the tone isn't a button.
    assert_eq!(count(&tester), 480 * 320 - 400 * 36);
    let all_models = bar + 480 * 276;
    tester.hold(Slot::Amp);
    assert_eq!(count(&tester), all_models);
    // There are only three on the last page.
    while tester.knob(RIGHT) != None
        || tester.view
            != (View::Models {
                slot: Slot::Amp,
                page: 2,
            })
    {}
    assert_eq!(count(&tester), all_models - 12 * 160 * 46);
    // Dials may leave some room.
    for dials in 0..=8 {
        let mut tone = tone();
        let drive = &mut tone.effects[Slot::Drive as usize];
        drive.model = id("unknown");
        drive.dials = core::iter::repeat_n(50, dials).collect();
        let mut tester = Tester::connected();
        tester.show(Status::Received(Message::Tone(tone)));
        tester.open_dials(Slot::Drive);
        let height = (230 / dials.max(1) as i32).min(46);
        let expected = bar + 480 * height * dials as i32 + 120 * 46;
        assert_eq!(count(&tester), expected, "{dials}");
    }
}

#[test]
fn texts_arent_left_out() {
    let has_text = |tester: &Tester, area: Rectangle| {
        let display = draw(&tester.screens);
        area.offset(-(MARGIN as i32))
            .points()
            .any(|point| display.pixel(point) == TEXT)
    };
    let row = |y, height| Rectangle::new(Point::new(80, y), Size::new(400, height));
    let mut tester = Tester::connected();
    assert!(has_text(&tester, row(44, 36)));
    // This has the most dials, so the rows are low.
    tester.open_dials(Slot::Modulation);
    let buttons = tester.screens.buttons();
    let shown = buttons
        .all()
        .iter()
        .filter(|(button, _)| !matches!(button, Button::Amp(_) | Button::Save));
    for &(button, area) in shown {
        assert!(has_text(&tester, area), "{button:?}");
    }
    hear(&mut tester, 6, 10);
    assert!(has_text(&tester, row(44, 132)));
    assert!(has_text(&tester, row(176, 32)));
    assert!(has_text(&tester, row(280, 36)));
}

#[test]
fn only_sends_changes() {
    let mut tester = Tester::connected();
    let mut display = Display::new();
    let mut canvas = Canvas::new();
    let mut update = |tester: &Tester| {
        display.sent = 0;
        tester.screens.draw(&mut canvas, &mut display).unwrap();
        assert!(display.pixels == tester.picture());
        display.sent
    };
    assert_eq!(update(&tester), 480 * 320);
    assert_eq!(update(&tester), 0);
    // One effect, which touches 6 by 7 tiles at most.
    tester.show(Status::Done(switch("Compressor", true)));
    let sent = update(&tester);
    // The button to save appears too.
    assert!(sent > 0 && sent <= (6 * 7 + 5 * 3) * 256, "{sent}");
    for slot in Slot::ALL {
        tester.open_dials(slot);
        update(&tester);
        tester.knob(RIGHT);
        update(&tester);
        tester.tap(Button::Back);
        update(&tester);
    }
    for (note, cents) in [(4, -50), (4, 0), (6, 50), (12, 127), (255, -128)] {
        hear(&mut tester, note, cents);
        update(&tester);
    }
}

/// At either end, a part of the slider is empty, which used to crash between bands.
#[test]
fn draws_dials_at_both_ends() {
    for value in [0, 1, 50, 99, 100] {
        for count in 1..=8 {
            let mut tone = tone();
            let drive = &mut tone.effects[Slot::Drive as usize];
            drive.model = id("unknown");
            drive.dials = core::iter::repeat_n(value, count).collect();
            let mut tester = Tester::connected();
            tester.show(Status::Received(Message::Tone(tone)));
            tester.open_dials(Slot::Drive);
            let display = draw(&tester.screens);
            for row in 0..count {
                let slider = tester.area(Button::Slider(row)).offset(-(MARGIN as i32));
                // Below the texts.
                let y = slider.bottom_right().unwrap().y;
                let filled = slider
                    .columns()
                    .filter(|&x| display.pixel(Point::new(x, y)) == ACTIVE_BUTTON)
                    .count();
                let expected = dials::filled(slider.size.width, value);
                assert_eq!(filled as u32, expected, "{value} in row {row} of {count}");
            }
        }
    }
}

#[test]
fn effects_wait_for_the_release() {
    let mut tester = Tester::connected();
    let delay = Button::Effect(Slot::Delay);
    assert_eq!(tester.press(delay), None);
    let command = switch("DelayRe201", true);
    assert_eq!(tester.touch(Touch::Release), Some(Action::Send(command)));
    assert_eq!(tester.touch(Touch::Release), None);

    // Presets don't, and holding them does nothing more.
    let preset = Button::Preset(NonZeroU8::new(3).unwrap());
    let command = Command::SetHardwarePreset(NonZeroU8::new(3).unwrap());
    let action = tester.press(preset);
    assert_eq!(action, Some(Action::Send(command)));
    assert_eq!(tester.touch(Touch::Hold), None);
    assert_eq!(tester.touch(Touch::Release), None);
}

#[test]
fn holding_the_gate_opens_its_dials() {
    let mut tester = Tester::connected();
    tester.hold(Slot::Gate);
    assert_eq!(tester.view, View::Dials { slot: Slot::Gate });
    // The third isn't one that the app has.
    assert_eq!(tester.settings(Slot::Gate).count(), 2);
    tester.tap(Button::Back);
    assert_eq!(tester.view, View::Effects);
}

#[test]
fn a_lost_connection_cancels_a_touch() {
    let mut tester = Tester::connected();
    tester.press(Button::Effect(Slot::Drive));
    tester.show(Status::Waiting);
    tester.show(Status::Received(Message::Tone(tone())));
    assert_eq!(tester.touch(Touch::Release), None);
}

#[test]
fn switches_effects_once_the_amp_has() {
    let mut tester = Tester::connected();
    let cell = Button::Effect(Slot::Compressor);
    assert!(!tester.is_active(cell));
    let command = switch("Compressor", true);
    assert_eq!(tester.tap(cell), Some(Action::Send(command.clone())));
    assert!(!tester.is_active(cell));
    tester.show(Status::Done(command));
    assert!(tester.is_active(cell));
    // The next tap turns it off again.
    let command = switch("Compressor", false);
    assert_eq!(tester.tap(cell), Some(Action::Send(command)));
}

#[test]
fn follows_changes_made_on_the_amp() {
    let mut tester = Tester::connected();
    let (model, is_on) = (id("Booster"), false);
    tester.show(Status::Received(Message::EffectSwitched { model, is_on }));
    assert!(!tester.is_active(Button::Effect(Slot::Drive)));
    let (from, to) = (id("GK800"), id("Twin"));
    tester.show(Status::Received(Message::ModelReplaced { from, to }));
    let command = switch("Twin", false);
    let tapped = tester.tap(Button::Effect(Slot::Amp));
    assert_eq!(tapped, Some(Action::Send(command)));
}

#[test]
fn selects_a_model() {
    let mut tester = Tester::connected();
    tester.hold(Slot::Compressor);
    // The one in use is highlighted.
    let active: Vec<_> = (0..5).map(|i| tester.is_active(Button::Model(i))).collect();
    assert_eq!(active, [false, false, true, false, false]);
    let command = replace("Compressor", "BlueComp");
    assert_eq!(
        tester.tap(Button::Model(1)),
        Some(Action::Send(command.clone()))
    );

    // We're back at the effects.
    tester.show(Status::Done(command));
    tester.show(Status::Done(switch("BlueComp", true)));
    assert!(tester.is_active(Button::Effect(Slot::Compressor)));
}

#[test]
fn selecting_the_same_model_turns_it_on() {
    let mut tester = Tester::connected();
    tester.hold(Slot::Compressor);
    let command = switch("Compressor", true);
    assert_eq!(tester.tap(Button::Model(2)), Some(Action::Send(command)));
}

#[test]
fn selects_a_reverb_type() {
    let mut tester = Tester::connected();
    tester.hold(Slot::Reverb);
    assert!(tester.is_active(Button::Model(8)));
    let command = Command::SetReverbType(3);
    assert_eq!(
        tester.tap(Button::Model(3)),
        Some(Action::Send(command.clone()))
    );
    tester.show(Status::Done(command));
    assert_eq!(tester.tone.as_ref().unwrap().reverb_type, 3);
}

#[test]
fn turns_pages() {
    let mut tester = Tester::connected();
    let buttons = [Button::Back, Button::PreviousPage, Button::NextPage];
    let [back, previous, next] = buttons;
    let models = |page| View::Models {
        slot: Slot::Amp,
        page,
    };
    // This opens at the page with the current one.
    tester.hold(Slot::Amp);
    assert_eq!(tester.view, models(1));
    assert!(tester.is_active(Button::Model(14)));
    for expected in [2, 2] {
        tester.tap(next);
        assert_eq!(tester.view, models(expected));
    }
    // There are only three on the last page.
    let below = tester.area(Button::Model(0)).center() + Point::new(0, 46);
    assert_eq!(tester.touch(Touch::Press(below)), None);
    let command = replace("GK800", "Hammer500");
    assert_eq!(tester.tap(Button::Model(2)), Some(Action::Send(command)));

    tester.hold(Slot::Amp);
    for expected in [0, 0] {
        tester.tap(previous);
        assert_eq!(tester.view, models(expected));
    }
    tester.tap(back);
    assert_eq!(tester.view, View::Effects);
}

#[test]
fn offers_only_models_that_the_amp_has() {
    let last_page = |firmware| {
        let mut tester = Tester::new();
        tester.show(Status::Connecting);
        if let Some(firmware) = firmware {
            tester.show(Status::Received(Message::Firmware(firmware)));
        }
        tester.show(Status::Received(Message::Tone(tone())));
        tester.choices(Slot::Drive).count()
    };
    assert_eq!(last_page(None), 9);
    assert_eq!(last_page(Some(0x0102_0325)), 9);
    assert_eq!(last_page(Some(0x0104_0000)), 10);
}

#[test]
fn shows_the_preset_after_closing_the_list() {
    let mut tester = Tester::connected();
    tester.hold(Slot::Drive);
    let before = tester.body();
    let preset = NonZeroU8::new(2);
    tester.show(Status::Received(Message::HardwarePreset(preset)));
    assert!(tester.body() == before);
    tester.tap(Button::Back);
    assert!(tester.is_active(Button::Preset(NonZeroU8::new(2).unwrap())));
}

#[test]
fn forgets_the_amp_after_disconnecting() {
    let mut tester = Tester::connected();
    let drive = tester.area(Button::Effect(Slot::Drive)).center();
    tester.hold(Slot::Drive);
    tester.show(Status::Waiting);
    assert_eq!(tester.touch(Touch::Press(drive)), None);
    assert_eq!(tester.touch(Touch::Release), None);
    // Too late to matter.
    tester.show(Status::Done(switch("Booster", false)));
    assert!(tester.view == View::Message);
}

#[test]
fn selects_amps() {
    let mut tester = Tester::connected();
    let action = tester.tap(Button::Amp(1));
    assert_eq!(action, Some(Action::SelectAmp(1)));
}

/// The names in a list, and what identifies their symbols.
fn names(slot: Slot) -> Vec<(&'static str, &'static str)> {
    match slot {
        Slot::Reverb => REVERB_TYPES.map(|name| (name, name)).into(),
        _ => slot
            .models(Some(u32::MAX))
            .map(|model| (model.name, model.id))
            .collect(),
    }
}

#[test]
fn names_fit() {
    let fits = |font: &MonoFont<'_>, text: &str, area: Rectangle| {
        let width = font.character_size.width * text.chars().count() as u32;
        width <= area.size.width - 2 * MARGIN
    };
    let mut tester = Tester::connected();
    let buttons = Slot::ALL.map(|slot| tester.area(Button::Effect(slot)));
    tester.hold(Slot::Amp);
    let model = tester.area(Button::Model(0));
    let mut too_long = Vec::new();
    for slot in Slot::ALL {
        let fonts = match slot {
            Slot::Amp => AMP_FONTS,
            _ => EFFECT_FONTS,
        };
        let button = buttons[slot as usize];
        for (name, _) in names(slot) {
            let (first, rest) = split_name(name);
            let mut lines = [Some(first), rest].into_iter().flatten();
            let is_split = !fits(fonts[0], name, button);
            if is_split && !lines.all(|line| fits(fonts[1], line, button))
                || !fits(MODEL_FONTS[1], name, model)
            {
                too_long.push(name);
            }
        }
    }
    assert!(too_long.is_empty(), "{too_long:?}");
}

#[test]
fn symbols_are_valid() {
    for slot in Slot::ALL {
        let size = match slot {
            Slot::Amp => symbols::AMP_SIZE,
            _ => symbols::EFFECT_SIZE,
        };
        let known = names(slot).into_iter().map(|(name, id)| {
            let symbol = symbols::named(slot, id);
            (
                name,
                symbol.unwrap_or_else(|| panic!("{name} has no symbol")),
            )
        });
        for (name, symbol) in known.chain([("other", symbols::other(slot))]) {
            let symbol = Bmp::<Rgb565>::from_slice(symbol);
            let symbol = symbol.unwrap_or_else(|error| panic!("{name}: {error:?}"));
            assert_eq!(symbol.size(), size.into(), "{name} has the wrong size");
            assert_eq!(
                symbol.pixels().count() as u32,
                size.0 * size.1,
                "{name} is incomplete"
            );
        }
    }
}

fn turn(model: &str, number: u8, value: u8) -> Option<Action> {
    let model = id(model);
    Some(Action::Send(Command::TurnDial {
        model,
        number,
        value,
    }))
}

/// A point on the slider of an amp model's dial.
fn on_slider(row: usize, value: u8) -> Point {
    let mut tester = Tester::connected();
    tester.open_dials(Slot::Amp);
    let slider = tester.area(Button::Slider(row)).offset(-(MARGIN as i32));
    let x = dials::filled(slider.size.width, value) as i32;
    Point::new(slider.top_left.x + x, slider.center().y)
}

#[test]
fn drags_sliders() {
    let mut tester = Tester::connected();
    tester.open_dials(Slot::Amp);
    let press = Touch::Press(on_slider(1, 30));
    assert_eq!(tester.touch(press), turn("GK800", 1, 30));
    assert_eq!(tester.touch(Touch::Hold), None);
    assert_eq!(
        tester.touch(Touch::Move(on_slider(1, 64))),
        turn("GK800", 1, 64)
    );
    assert_eq!(tester.touch(Touch::Move(on_slider(1, 64))), None);
    // It stays with that slider, and stops at the ends.
    assert_eq!(
        tester.touch(Touch::Move(on_slider(3, 20))),
        turn("GK800", 1, 20)
    );
    let left = Touch::Move(Point::new(0, 100));
    assert_eq!(tester.touch(left), turn("GK800", 1, 0));
    let right = Touch::Move(Point::new(479, 100));
    assert_eq!(tester.touch(right), turn("GK800", 1, 100));
    assert_eq!(tester.touch(Touch::Release), None);
    assert_eq!(tester.touch(Touch::Move(on_slider(1, 50))), None);
}

#[test]
fn every_value_can_be_selected() {
    let mut tester = Tester::connected();
    tester.open_dials(Slot::Amp);
    let area = tester.area(Button::Slider(0));
    for value in 0..=100 {
        assert_eq!(dials::value_at(area, on_slider(0, value).x), value);
    }
}

#[test]
fn turns_dials_in_small_steps() {
    let mut tester = Tester::connected();
    tester.open_dials(Slot::Amp);
    assert_eq!(tester.tap(Button::Increase(0)), turn("GK800", 0, 56));
    assert_eq!(tester.tap(Button::Decrease(0)), turn("GK800", 0, 55));
    tester.touch(Touch::Press(on_slider(0, 100)));
    assert_eq!(tester.tap(Button::Increase(0)), None);
}

#[test]
fn flips_switches() {
    let mut tester = Tester::connected();
    tester.open_dials(Slot::Delay);
    let bpm = Button::Slider(4);
    let corner = tester.area(bpm).top_left;
    assert_eq!(tester.press(bpm), turn("DelayRe201", 4, 100));
    assert_eq!(tester.touch(Touch::Move(corner)), None);
    assert_eq!(tester.touch(Touch::Release), None);
    assert_eq!(tester.tap(bpm), turn("DelayRe201", 4, 0));
}

#[test]
fn dials_follow_the_amp() {
    let mut tester = Tester::connected();
    tester.open_dials(Slot::Amp);
    tester.show(Status::Received(Message::DialTurned {
        model: id("GK800"),
        number: 4,
        value: 30,
    }));
    let value = tester.settings(Slot::Amp).nth(4).unwrap().value;
    assert_eq!(value, 30);
    // The dials of another model aren't known at first.
    let (from, to) = (id("GK800"), id("Twin"));
    tester.show(Status::Received(Message::ModelReplaced { from, to }));
    assert_eq!(tester.settings(Slot::Amp).count(), 0);
    let mut other = tone();
    other.effects[Slot::Amp as usize].model = id("Twin");
    tester.show(Status::Received(Message::Tone(other)));
    assert_eq!(tester.settings(Slot::Amp).count(), 5);
}

#[test]
fn numbers_the_dials_of_unknown_models() {
    let mut tone = tone();
    tone.effects[Slot::Drive as usize].model = id("JH.Octavia");
    let settings: Vec<_> = settings(&tone, Slot::Drive).collect();
    assert_eq!(settings.len(), 1);
    assert!(std::format!("{settings:?}").contains("Dial 1"));
}

#[test]
fn dial_names_fit() {
    for slot in Slot::ALL {
        for model in slot.models(Some(u32::MAX)) {
            let mut tone = tone();
            let effect = &mut tone.effects[slot as usize];
            effect.model = id(model.id);
            effect.dials = [100; 8].into_iter().collect();
            let known = slot.dials(model.id).unwrap().len();
            assert_eq!(settings(&tone, slot).count(), known, "{}", model.id);
        }
    }
}

#[test]
fn saves_after_confirming() {
    let mut tester = Tester::connected();
    let save = Button::Save;
    assert!(!tester.is_active(save));
    tester.show(Status::Done(switch("Booster", false)));
    assert!(tester.is_active(save));

    assert_eq!(tester.tap(save), None);
    // Touching anything else cancels it.
    tester.touch(Touch::Press(Point::new(280, 60)));
    assert_eq!(tester.save, Save::Idle);
    assert_eq!(tester.tap(save), None);
    let preset = NonZeroU8::new(1).unwrap();
    assert_eq!(tester.tap(save), Some(Action::Save(preset)));
    assert_eq!(tester.tap(save), None);

    tester.show(Status::Saved(false));
    assert_eq!(tester.save, Save::Failed);
    assert!(tester.is_active(save));
    assert_eq!(tester.tap(save), None);
    assert_eq!(tester.tap(save), Some(Action::Save(preset)));
    tester.show(Status::Saved(true));
    assert!(!tester.is_active(save));
}

#[test]
fn only_offers_to_save_changes() {
    let mut tester = Tester::connected();
    let save = Button::Save;
    let is_offered = |tester: &mut Tester| {
        let is_shown = tester.is_active(save);
        tester.tap(save);
        assert_eq!(tester.save == Save::Confirming, is_shown);
        is_shown
    };
    assert!(!is_offered(&mut tester));

    // Going back to how it was also cancels saving.
    tester.show(Status::Done(switch("Booster", false)));
    assert!(is_offered(&mut tester));
    tester.show(Status::Done(switch("Booster", true)));
    assert_eq!(tester.save, Save::Idle);
    assert!(!is_offered(&mut tester));

    // The amp may tell us about a change only by sending the tone.
    let mut changed = tone();
    changed.turn("GK800", 0, 56);
    tester.show(Status::Received(Message::Tone(changed.clone())));
    assert!(is_offered(&mut tester));
    tester.show(Status::Received(Message::Tone(tone())));
    assert!(!is_offered(&mut tester));

    // Another preset has other settings.
    let preset = NonZeroU8::new(2);
    tester.show(Status::Received(Message::HardwarePreset(preset)));
    assert!(!is_offered(&mut tester));
    tester.show(Status::Received(Message::Tone(changed)));
    assert!(!is_offered(&mut tester));

    // After saving, those are what to compare with.
    tester.show(Status::Done(switch("Booster", false)));
    tester.show(Status::Saved(true));
    assert!(!is_offered(&mut tester));
    let mut saved = tester.tone.clone().unwrap();
    tester.show(Status::Received(Message::Tone(saved.clone())));
    assert!(!is_offered(&mut tester));
    tester.show(Status::Done(switch("Booster", true)));
    assert!(is_offered(&mut tester));

    // Changed before we knew the settings, so there's nothing to compare with.
    tester.show(Status::Received(Message::HardwarePreset(preset)));
    tester.show(Status::Done(switch("Booster", false)));
    saved.switch("Booster", false);
    tester.show(Status::Received(Message::Tone(saved)));
    assert!(is_offered(&mut tester));
}

#[test]
fn resets_to_the_stored_preset() {
    let mut tester = Tester::connected();
    tester.open_dials(Slot::Amp);
    tester.tap(Button::Increase(0));
    assert!(tester.is_active(Button::Save));
    let command = Command::SetHardwarePreset(NonZeroU8::new(1).unwrap());
    let action = tester.tap(Button::Reset);
    assert_eq!(action, Some(Action::Send(command.clone())));
    tester.show(Status::Done(command));
    tester.show(Status::Received(Message::Tone(tone())));
    assert!(!tester.is_active(Button::Save));
}

#[test]
fn only_saves_while_a_preset_is_known() {
    let mut tester = Tester::connected();
    let cells = [Button::Save, Button::Reset];
    tester.tap(cells[0]);
    tester.show(Status::Waiting);
    let display = draw(&tester.screens);
    for cell in cells.into_iter().chain([Button::Tuner]) {
        assert_eq!(tester.tap(cell), None);
        assert_eq!(tester.tap(cell), None);
        assert!(
            tester
                .area(cell)
                .points()
                .all(|point| display.pixel(point) == BACKGROUND)
        );
    }
}

fn hear(tester: &mut Tester, note: u8, cents: i8) {
    let pitch = Pitch { note, cents };
    tester.show(Status::Received(Message::Tuner(Some(pitch))));
}

#[test]
fn tunes() {
    let mut tester = Tester::connected();
    let on = Command::SwitchTuner(true);
    let action = tester.tap(Button::Tuner);
    assert_eq!(action, Some(Action::Send(on.clone())));
    assert_eq!(tester.view, View::Effects);
    tester.show(Status::Done(on));
    assert_eq!(tester.view, View::Tuner);
    tester.show(Status::Received(Message::Tuner(None)));
    // The last two aren't notes that should happen.
    for (note, cents) in [
        (4, -50),
        (4, -5),
        (4, -4),
        (4, 0),
        (6, 50),
        (12, 127),
        (255, -128),
    ] {
        hear(&mut tester, note, cents);
    }
    tester.show(Status::Received(Message::Tuner(None)));
}

#[test]
fn touching_anything_closes_the_tuner() {
    for point in [Point::new(100, 20), Point::new(280, 160)] {
        let mut tester = Tester::connected();
        hear(&mut tester, 4, 0);
        assert_eq!(tester.view, View::Tuner);
        let off = Command::SwitchTuner(false);
        let action = tester.touch(Touch::Press(point));
        assert_eq!(action, Some(Action::Send(off.clone())));
        // This one was already on its way.
        hear(&mut tester, 4, 0);
        assert_eq!(tester.view, View::Effects);
        // If it's turned on again, it was on the amp.
        tester.show(Status::Done(off));
        hear(&mut tester, 4, 0);
        assert_eq!(tester.view, View::Tuner);
    }
}

#[test]
fn tuner_follows_the_amp() {
    let mut tester = Tester::connected();
    tester.show(Status::Received(Message::TunerSwitched(true)));
    assert_eq!(tester.view, View::Tuner);
    // Nothing else draws over it.
    let before = tester.body();
    let preset = NonZeroU8::new(2);
    tester.show(Status::Received(Message::HardwarePreset(preset)));
    let (model, is_on) = (id("Booster"), false);
    tester.show(Status::Received(Message::EffectSwitched { model, is_on }));
    assert!(tester.body() == before);
    tester.show(Status::Received(Message::TunerSwitched(false)));
    assert_eq!(tester.view, View::Effects);
    assert!(tester.is_active(Button::Preset(NonZeroU8::new(2).unwrap())));

    tester.show(Status::Received(Message::TunerSwitched(true)));
    tester.show(Status::Waiting);
    assert_eq!(tester.view, View::Message);
    hear(&mut tester, 4, 0);
    assert_eq!(tester.view, View::Message);
}

#[test]
fn hides_the_tuner_if_the_amp_has_none() {
    let mut tester = Tester::connected();
    tester.show(Status::Failed(Command::SwitchTuner(true)));
    assert_eq!(tester.tap(Button::Tuner), None);
    // Another amp may have one.
    tester.show(Status::Connecting);
    tester.show(Status::Received(Message::Tone(tone())));
    assert!(tester.tap(Button::Tuner).is_some());
}

fn amps(selected: usize) -> Update {
    let name = |name: &str| Some(name.try_into().unwrap());
    Update::Amps {
        names: [name("Spark 2"), name("Spark 40"), None, None],
        selected: Some(selected),
        link: selected,
    }
}

/// Two connected amps, on presets 1 and 2, with the first one shown.
fn two_amps() -> Screens {
    let mut screens = Screens::new();
    screens.show(amps(0));
    for (link, preset) in [(0, 1), (1, 2)] {
        for status in [
            Status::Connecting,
            Status::Connected,
            Status::Received(Message::HardwarePreset(NonZeroU8::new(preset))),
            Status::Received(Message::Tone(tone())),
        ] {
            screens.show(Update::Link(link, status));
        }
    }
    screens
}

#[test]
fn hidden_amps_dont_draw() {
    let mut screens = two_amps();
    let before = picture(&screens);
    for status in [
        Status::Done(switch("Booster", false)),
        Status::Received(Message::Tuner(None)),
        Status::Waiting,
    ] {
        screens.show(Update::Link(1, status));
        assert!(picture(&screens) == before);
    }
}

#[test]
fn switching_shows_what_happened_meanwhile() {
    let mut screens = two_amps();
    let first = picture(&screens);
    let changes = [
        Status::Done(switch("Booster", false)),
        Status::Done(replace("GK800", "AmericanHighGain")),
        Status::Failed(Command::SwitchTuner(true)),
    ];
    for status in changes.clone() {
        screens.show(Update::Link(1, status));
    }
    screens.show(amps(1));

    // It looks like it was shown all along.
    let mut expected = Tester::new();
    let Update::Amps { names, .. } = amps(1) else {
        unreachable!();
    };
    expected.screens.show(Update::Amps {
        names,
        selected: Some(1),
        link: 0,
    });
    expected.show(Status::Connecting);
    let preset = NonZeroU8::new(2);
    expected.show(Status::Received(Message::HardwarePreset(preset)));
    expected.show(Status::Received(Message::Tone(tone())));
    for status in changes {
        expected.show(status);
    }
    assert!(picture(&screens) == expected.picture());

    screens.show(amps(0));
    assert!(picture(&screens) == first);
}

#[test]
fn touches_are_for_the_amp_thats_shown() {
    let mut screens = two_amps();
    let toggle = |screens: &mut Screens| {
        let press = Touch::Press(area(&screens, Button::Effect(Slot::Drive)).center());
        assert_eq!(screens.input(Input::Touch(press)), None);
        screens.input(Input::Touch(Touch::Release))
    };
    let action = || Action::Send(switch("Booster", false));
    assert_eq!(toggle(&mut screens), Some((0, action())));
    screens.show(amps(1));
    assert_eq!(toggle(&mut screens), Some((1, action())));
}

#[test]
fn switching_to_a_missing_amp_shows_the_message() {
    let mut screens = two_amps();
    let waiting = Update::Link(1, Status::Waiting);
    screens.show(waiting.clone());
    screens.show(amps(1));
    assert_eq!(screens.amps[1].message, "Waiting for amp...");
    let switched = picture(&screens);
    screens.show(waiting);
    assert!(picture(&screens) == switched);
}

#[test]
fn switching_closes_the_dials() {
    let mut screens = two_amps();
    let before = picture(&screens);
    let press = Touch::Press(area(&screens, Button::Effect(Slot::Gate)).center());
    for touch in [press, Touch::Hold] {
        screens.input(Input::Touch(touch));
    }
    assert!(picture(&screens) != before);
    screens.show(amps(1));
    screens.show(amps(0));
    assert!(picture(&screens) == before);
}

const LEFT: Knob = Knob::Turn {
    is_right: false,
    is_fast: false,
};
const RIGHT: Knob = Knob::Turn {
    is_right: true,
    is_fast: false,
};

fn select_preset(preset: u8) -> Option<Action> {
    let preset = NonZeroU8::new(preset).unwrap();
    Some(Action::Send(Command::SetHardwarePreset(preset)))
}

#[test]
fn pedals_switch_effects_in_every_view() {
    let expected = [
        switch("bias.noisegate", false),
        switch("Compressor", true),
        switch("Booster", false),
        switch("GuitarEQ6", false),
        switch("DelayRe201", true),
        switch("bias.reverb", true),
    ];
    assert_eq!(expected.len(), PEDALS);
    for open in [
        |_: &mut Tester| {},
        |tester: &mut Tester| tester.hold(Slot::Drive),
        |tester: &mut Tester| tester.open_dials(Slot::Drive),
    ] {
        let mut tester = Tester::connected();
        open(&mut tester);
        let view = tester.view;
        for (number, command) in expected.iter().enumerate() {
            let action = tester.pedal(Pedal::Short(number));
            assert_eq!(action, Some(Action::Send(command.clone())));
            tester.show(Status::Done(command.clone()));
        }
        assert_eq!(tester.view, view);
    }
    assert_eq!(Tester::connected().pedal(Pedal::Short(PEDALS)), None);
}

#[test]
fn lights_follow_the_effects() {
    assert_eq!(Screens::new().lights(), [false; PEDALS]);

    let mut tester = Tester::connected();
    let mut expected = [true, false, true, true, false, false];
    assert_eq!(tester.screens.lights(), expected);
    for number in 0..PEDALS {
        let Some(Action::Send(command)) = tester.pedal(Pedal::Short(number)) else {
            panic!("pedal {number} does nothing");
        };
        // Only once the amp has done it.
        assert_eq!(tester.screens.lights(), expected);
        tester.show(Status::Done(command));
        expected[number] = !expected[number];
        assert_eq!(tester.screens.lights(), expected);
    }
    let (model, is_on) = (id("Booster"), true);
    tester.show(Status::Received(Message::EffectSwitched { model, is_on }));
    assert!(tester.screens.lights()[2]);

    tester.show(Status::Waiting);
    assert_eq!(tester.screens.lights(), [false; PEDALS]);
}

#[test]
fn lights_are_for_the_amp_thats_shown() {
    let mut screens = two_amps();
    let first = screens.lights();
    screens.show(Update::Link(1, Status::Done(switch("Booster", false))));
    assert_eq!(screens.lights(), first);
    screens.show(amps(1));
    let mut second = first;
    second[2] = false;
    assert_eq!(screens.lights(), second);
    screens.show(amps(0));
    assert_eq!(screens.lights(), first);
}

#[test]
fn holding_pedals_selects_presets_and_the_tuner() {
    let mut tester = Tester::connected();
    for number in 0..4 {
        let action = tester.pedal(Pedal::Long(number));
        assert_eq!(action, select_preset(number as u8 + 1));
    }
    let on = Command::SwitchTuner(true);
    let action = tester.pedal(Pedal::Long(5));
    assert_eq!(action, Some(Action::Send(on.clone())));
    tester.show(Status::Done(on));
    assert_eq!(tester.view, View::Tuner);
}

#[test]
fn pedals_need_an_amp() {
    let mut tester = Tester::new();
    for number in 0..PEDALS {
        assert_eq!(tester.pedal(Pedal::Short(number)), None);
    }
    assert_eq!(tester.pedal(Pedal::Long(5)), None);
    for knob in [LEFT, RIGHT, Knob::Press, Knob::Hold] {
        assert_eq!(tester.knob(knob), None);
    }
    assert_eq!(tester.view, View::Message);
}

#[test]
fn anything_closes_the_tuner() {
    let pedals = (0..PEDALS).flat_map(|number| [Pedal::Short(number), Pedal::Long(number)]);
    let knobs = [LEFT, RIGHT, Knob::Press, Knob::Hold];
    let inputs = pedals.map(Input::Pedal).chain(knobs.map(Input::Knob));
    for input in inputs {
        let mut screens = two_amps();
        let on = Status::Received(Message::TunerSwitched(true));
        screens.show(Update::Link(0, on));
        let action = screens.input(input);
        let off = Action::Send(Command::SwitchTuner(false));
        assert_eq!(action, Some((0, off)), "{input:?}");
        assert_eq!(screens.amps[0].view, View::Effects);
    }
}

#[test]
fn pedals_cancel_saving() {
    let mut tester = Tester::connected();
    tester.show(Status::Done(switch("Booster", false)));
    tester.tap(Button::Save);
    assert_eq!(tester.save, Save::Confirming);
    tester.pedal(Pedal::Short(0));
    assert_eq!(tester.save, Save::Idle);
}

#[test]
fn a_pedal_goes_to_the_next_amp() {
    let next = |nearby: [bool; SLOTS], selected| {
        let mut screens = Screens::new();
        let update = Update::Amps {
            names: nearby.map(|is_nearby| is_nearby.then(|| "Spark".try_into().unwrap())),
            selected,
            link: 0,
        };
        screens.show(update);
        let action = screens.input(Input::Pedal(NEXT_AMP));
        match action {
            Some((_, Action::SelectAmp(slot))) => Some(slot),
            None => None,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(next([false; SLOTS], None), None);
    assert_eq!(next([true, false, false, false], Some(0)), None);
    assert_eq!(next([true, true, false, false], Some(0)), Some(1));
    assert_eq!(next([true, true, false, false], Some(1)), Some(0));
    assert_eq!(next([true, false, true, true], Some(0)), Some(2));
    assert_eq!(next([true, false, true, true], Some(3)), Some(0));
    assert_eq!(next([false, true, false, false], None), Some(1));
}

#[test]
fn the_knob_selects_an_effect() {
    let mut tester = Tester::connected();
    let before = tester.picture();
    assert_eq!(tester.knob(RIGHT), None);
    assert_eq!(tester.outlined, Some(Slot::Amp));
    assert!(tester.picture() != before);
    for (knob, last) in [(RIGHT, Slot::Reverb), (LEFT, Slot::Gate)] {
        for _ in 0..Slot::ALL.len() {
            tester.knob(knob);
        }
        assert_eq!(tester.outlined, Some(last));
    }
    // Drawing the effect keeps the outline.
    tester.show(Status::Done(switch("bias.noisegate", false)));
    tester.knob(Knob::Press);
    assert_eq!(tester.view, View::Dials { slot: Slot::Gate });
    tester.knob(Knob::Hold);
    assert_eq!(tester.view, View::Effects);
    assert_eq!(tester.outlined, Some(Slot::Gate));
}

#[test]
fn the_knob_turns_dials() {
    let mut tester = Tester::connected();
    tester.open_dials(Slot::Amp);
    assert_eq!(tester.knob(RIGHT), turn("GK800", 0, 56));
    assert_eq!(tester.knob(LEFT), turn("GK800", 0, 55));
    for (is_right, end) in [(true, 100), (false, 0)] {
        let is_fast = true;
        let knob = Knob::Turn { is_right, is_fast };
        while tester.knob(knob).is_some() {}
        assert_eq!(tester.settings(Slot::Amp).next().unwrap().value, end);
    }
    assert_eq!(tester.knob(Knob::Press), None);
    assert_eq!(tester.knob(RIGHT), turn("GK800", 1, 22));
    // After the last comes the first.
    for _ in 0..4 {
        tester.knob(Knob::Press);
    }
    assert_eq!(tester.knob(RIGHT), turn("GK800", 0, 1));
    // Touching a dial selects it too.
    tester.tap(Button::Increase(3));
    assert_eq!(tester.knob(RIGHT), turn("GK800", 3, 27));
}

#[test]
fn the_knob_turns_switches_on_to_the_right() {
    let mut tester = Tester::connected();
    tester.open_dials(Slot::Delay);
    tester.tap(Button::Slider(4));
    assert_eq!(tester.knob(RIGHT), None);
    assert_eq!(tester.knob(LEFT), turn("DelayRe201", 4, 0));
    assert_eq!(tester.knob(LEFT), None);
    assert_eq!(tester.knob(RIGHT), turn("DelayRe201", 4, 100));
}

#[test]
fn the_knob_turns_pages() {
    let mut tester = Tester::connected();
    let slot = Slot::Amp;
    tester.hold(slot);
    for (knob, page) in [(RIGHT, 2), (RIGHT, 2), (LEFT, 1), (LEFT, 0), (LEFT, 0)] {
        tester.knob(knob);
        assert_eq!(tester.view, View::Models { slot, page });
    }
    tester.knob(Knob::Press);
    assert_eq!(tester.view, View::Dials { slot });
    tester.knob(Knob::Hold);
    tester.hold(slot);
    tester.knob(Knob::Hold);
    assert_eq!(tester.view, View::Effects);
}

#[test]
fn switching_amps_moves_the_outline() {
    let mut screens = two_amps();
    let first = picture(&screens);
    screens.show(amps(1));
    let second = picture(&screens);
    screens.input(Input::Knob(RIGHT));
    let outlined = picture(&screens);
    assert!(outlined != second);
    screens.show(amps(0));
    assert!(picture(&screens) == first);
    screens.show(amps(1));
    assert!(picture(&screens) == outlined);
}

extern crate std;

use std::vec::Vec;

use embedded_graphics::primitives::PointsIter;
use spark_protocol::{Effect, Pitch};

use super::*;
use crate::layout::{action_cell, dial_cells, effect_cell, model_cell, navigation_cell};

/// Remembers what color every pixel is.
struct Screen(Vec<Rgb565>);

impl OriginDimensions for Screen {
    fn size(&self) -> Size {
        SCREEN
    }
}

impl DrawTarget for Screen {
    type Color = Rgb565;
    type Error = core::convert::Infallible;

    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Rgb565>>,
    {
        for Pixel(point, color) in pixels {
            if self.bounding_box().contains(point) {
                self.0[index(point)] = color;
            }
        }
        Ok(())
    }
}

fn index(point: Point) -> usize {
    (point.y * SCREEN.width as i32 + point.x) as usize
}

struct Tester {
    screen: Screen,
    ui: Ui,
}

impl Tester {
    fn new() -> Self {
        let mut screen = Screen(Vec::from([Rgb565::RED; 480 * 320]));
        let ui = Ui::new(&mut screen).unwrap();
        Self { screen, ui }
    }

    /// Whether two parts of the screen look like they do in another state.
    fn looks_like(&self, area: Rectangle, other: &[Rgb565]) -> bool {
        area.points()
            .all(|point| self.screen.0[index(point)] == other[index(point)])
    }

    /// Opens the dials of what's in a slot.
    fn open_dials(&mut self, slot: Slot) {
        self.hold(slot);
        if self.ui.view != (View::Dials { slot }) {
            assert_eq!(self.tap(navigation_cell(Button::Dials)), None);
        }
        assert_eq!(self.ui.view, View::Dials { slot });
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
        self.ui.show(&mut self.screen, status).unwrap();
    }

    fn touch(&mut self, touch: Touch) -> Option<Action> {
        self.input(Input::Touch(touch))
    }

    fn input(&mut self, input: Input) -> Option<Action> {
        self.ui.input(&mut self.screen, input).unwrap()
    }

    fn pedal(&mut self, pedal: Pedal) -> Option<Action> {
        self.input(Input::Pedal(pedal))
    }

    fn knob(&mut self, knob: Knob) -> Option<Action> {
        self.input(Input::Knob(knob))
    }

    /// Touches a button briefly.
    fn tap(&mut self, cell: Rectangle) -> Option<Action> {
        let action = self.touch(Touch::Press(cell.center()));
        action.or(self.touch(Touch::Release))
    }

    /// Touches a button for longer.
    fn hold(&mut self, slot: Slot) {
        assert_eq!(self.touch(Touch::Press(effect_cell(slot).center())), None);
        assert_eq!(self.touch(Touch::Hold), None);
        assert_eq!(self.touch(Touch::Release), None);
    }

    fn is_active(&self, cell: Rectangle) -> bool {
        let corner = cell.offset(-MARGIN).top_left;
        self.screen.0[index(corner)] == ACTIVE_BUTTON
    }

    /// Redraws everything, to compare it with what was only updated.
    fn redraw(&self) -> Vec<Rgb565> {
        let mut screen = Screen(self.screen.0.clone());
        self.ui.draw_actions(&mut screen).unwrap();
        self.ui.draw_body(&mut screen).unwrap();
        screen.0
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
fn cells_cover_the_screen_without_overlapping() {
    let actions = layout::ACTIONS.map(action_cell);
    let amps = (0..SLOTS).map(layout::amp_cell).chain(actions);
    let presets = (0..PRESETS.len()).map(layout::preset_cell);
    let effects = Slot::ALL.into_iter().map(effect_cell);
    let cells = presets.chain(effects).chain([layout::NAME]);
    assert!(
        count_covered(amps.clone().chain(cells))
            .iter()
            .all(|&count| count == 1)
    );

    let navigation = [
        Button::Back,
        Button::Dials,
        Button::PreviousPage,
        Button::NextPage,
    ];
    let models = (0..MODELS_PER_PAGE).map(model_cell);
    let models = models.chain(navigation.map(navigation_cell));
    let covered = count_covered(amps.clone().chain(models));
    assert!(covered.iter().all(|&count| count == 1));

    // Dials may leave some room.
    for count in 0..=8 {
        let dials = (0..count).map(|row| dial_cells(row, count).all());
        let bottom = [navigation_cell(Button::Back), layout::TITLE];
        let covered = count_covered(amps.clone().chain(dials).chain(bottom));
        assert!(covered.iter().all(|&count| count <= 1));
    }
}

#[test]
fn effects_wait_for_the_release() {
    let mut tester = Tester::connected();
    let center = effect_cell(Slot::Delay).center();
    assert_eq!(tester.touch(Touch::Press(center)), None);
    let command = switch("DelayRe201", true);
    assert_eq!(tester.touch(Touch::Release), Some(Action::Send(command)));
    assert_eq!(tester.touch(Touch::Release), None);

    // Presets don't, and holding them does nothing more.
    let center = layout::preset_cell(2).center();
    let command = Command::SetHardwarePreset(NonZeroU8::new(3).unwrap());
    let action = tester.touch(Touch::Press(center));
    assert_eq!(action, Some(Action::Send(command)));
    assert_eq!(tester.touch(Touch::Hold), None);
    assert_eq!(tester.touch(Touch::Release), None);
}

#[test]
fn holding_the_gate_opens_its_dials() {
    let mut tester = Tester::connected();
    tester.hold(Slot::Gate);
    assert_eq!(tester.ui.view, View::Dials { slot: Slot::Gate });
    // The third isn't one that the app has.
    assert_eq!(tester.ui.settings(Slot::Gate).count(), 2);
    tester.tap(navigation_cell(Button::Back));
    assert_eq!(tester.ui.view, View::Effects);
    assert_eq!(tester.screen.0, tester.redraw());
}

#[test]
fn a_lost_connection_cancels_a_touch() {
    let mut tester = Tester::connected();
    tester.touch(Touch::Press(effect_cell(Slot::Drive).center()));
    tester.show(Status::Waiting);
    tester.show(Status::Received(Message::Tone(tone())));
    assert_eq!(tester.touch(Touch::Release), None);
}

#[test]
fn switches_effects_once_the_amp_has() {
    let mut tester = Tester::connected();
    let cell = effect_cell(Slot::Compressor);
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
    assert!(!tester.is_active(effect_cell(Slot::Drive)));
    let (from, to) = (id("GK800"), id("Twin"));
    tester.show(Status::Received(Message::ModelReplaced { from, to }));
    let command = switch("Twin", false);
    let tapped = tester.tap(effect_cell(Slot::Amp));
    assert_eq!(tapped, Some(Action::Send(command)));
}

#[test]
fn selects_a_model() {
    let mut tester = Tester::connected();
    tester.hold(Slot::Compressor);
    // The one in use is highlighted.
    let active: Vec<_> = (0..5).map(|i| tester.is_active(model_cell(i))).collect();
    assert_eq!(active, [false, false, true, false, false]);
    let command = replace("Compressor", "BlueComp");
    assert_eq!(
        tester.tap(model_cell(1)),
        Some(Action::Send(command.clone()))
    );

    // We're back at the effects.
    tester.show(Status::Done(command));
    tester.show(Status::Done(switch("BlueComp", true)));
    assert!(tester.is_active(effect_cell(Slot::Compressor)));
    assert_eq!(tester.screen.0, tester.redraw());
}

#[test]
fn selecting_the_same_model_turns_it_on() {
    let mut tester = Tester::connected();
    tester.hold(Slot::Compressor);
    let command = switch("Compressor", true);
    assert_eq!(tester.tap(model_cell(2)), Some(Action::Send(command)));
}

#[test]
fn selects_a_reverb_type() {
    let mut tester = Tester::connected();
    tester.hold(Slot::Reverb);
    assert!(tester.is_active(model_cell(8)));
    let command = Command::SetReverbType(3);
    assert_eq!(
        tester.tap(model_cell(3)),
        Some(Action::Send(command.clone()))
    );
    tester.show(Status::Done(command));
    assert_eq!(tester.ui.tone.as_ref().unwrap().reverb_type, 3);
    assert_eq!(tester.screen.0, tester.redraw());
}

#[test]
fn turns_pages() {
    let mut tester = Tester::connected();
    let buttons = [Button::Back, Button::PreviousPage, Button::NextPage];
    let [back, previous, next] = buttons.map(navigation_cell);
    let models = |page| View::Models {
        slot: Slot::Amp,
        page,
    };
    // This opens at the page with the current one.
    tester.hold(Slot::Amp);
    assert_eq!(tester.ui.view, models(1));
    assert!(tester.is_active(model_cell(14)));
    for expected in [2, 2] {
        tester.tap(next);
        assert_eq!(tester.ui.view, models(expected));
    }
    // There are only three on the last page.
    assert_eq!(tester.tap(model_cell(3)), None);
    let command = replace("GK800", "Hammer500");
    assert_eq!(tester.tap(model_cell(2)), Some(Action::Send(command)));

    tester.hold(Slot::Amp);
    for expected in [0, 0] {
        tester.tap(previous);
        assert_eq!(tester.ui.view, models(expected));
    }
    tester.tap(back);
    assert_eq!(tester.ui.view, View::Effects);
    assert_eq!(tester.screen.0, tester.redraw());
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
        tester.ui.choices(Slot::Drive).count()
    };
    assert_eq!(last_page(None), 9);
    assert_eq!(last_page(Some(0x0102_0325)), 9);
    assert_eq!(last_page(Some(0x0104_0000)), 10);
}

#[test]
fn shows_the_preset_after_closing_the_list() {
    let mut tester = Tester::connected();
    tester.hold(Slot::Drive);
    let before = tester.screen.0.clone();
    let preset = NonZeroU8::new(2);
    tester.show(Status::Received(Message::HardwarePreset(preset)));
    assert!(tester.looks_like(BODY, &before));
    tester.tap(navigation_cell(Button::Back));
    assert!(tester.is_active(layout::preset_cell(1)));
}

#[test]
fn forgets_the_amp_after_disconnecting() {
    let mut tester = Tester::connected();
    tester.hold(Slot::Drive);
    tester.show(Status::Waiting);
    assert_eq!(tester.tap(effect_cell(Slot::Drive)), None);
    // Too late to matter.
    tester.show(Status::Done(switch("Booster", false)));
    assert!(tester.ui.view == View::Message);
}

#[test]
fn selects_amps() {
    let mut tester = Tester::connected();
    let action = tester.tap(layout::amp_cell(1));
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
    let mut too_long = Vec::new();
    for slot in Slot::ALL {
        let fonts = match slot {
            Slot::Amp => AMP_FONTS,
            _ => EFFECT_FONTS,
        };
        let button = effect_cell(slot).offset(-MARGIN);
        for (name, _) in names(slot) {
            let lines = name_lines(name, &fonts, button);
            let mut lines = lines.into_iter().flatten();
            if !lines.all(|line| fits(fonts[1], line, button))
                || !fits(&PROFONT_12_POINT, name, model_cell(0).offset(-MARGIN))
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
    let cells = dial_cells(row, 5);
    Point::new(cells.position(value), cells.slider().center().y)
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
    assert_eq!(tester.screen.0, tester.redraw());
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
    assert_eq!(tester.screen.0, tester.redraw());
}

#[test]
fn every_value_can_be_selected() {
    let cells = dial_cells(0, 5);
    for value in 0..=100 {
        assert_eq!(cells.value_at(cells.position(value)), value);
    }
}

#[test]
fn turns_dials_in_small_steps() {
    let mut tester = Tester::connected();
    tester.open_dials(Slot::Amp);
    let cells = dial_cells(0, 5);
    assert_eq!(tester.tap(cells.increase), turn("GK800", 0, 56));
    assert_eq!(tester.tap(cells.decrease), turn("GK800", 0, 55));
    tester.touch(Touch::Press(on_slider(0, 100)));
    assert_eq!(tester.tap(cells.increase), None);
    assert_eq!(tester.screen.0, tester.redraw());
}

#[test]
fn flips_switches() {
    let mut tester = Tester::connected();
    tester.open_dials(Slot::Delay);
    let bpm = dial_cells(4, 5).all();
    let press = Touch::Press(bpm.center());
    assert_eq!(tester.touch(press), turn("DelayRe201", 4, 100));
    assert_eq!(tester.touch(Touch::Move(bpm.top_left)), None);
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
    let value = tester.ui.settings(Slot::Amp).nth(4).unwrap().value;
    assert_eq!(value, 30);
    assert_eq!(tester.screen.0, tester.redraw());
    // The dials of another model aren't known at first.
    let (from, to) = (id("GK800"), id("Twin"));
    tester.show(Status::Received(Message::ModelReplaced { from, to }));
    assert_eq!(tester.ui.settings(Slot::Amp).count(), 0);
    let mut other = tone();
    other.effects[Slot::Amp as usize].model = id("Twin");
    tester.show(Status::Received(Message::Tone(other)));
    assert_eq!(tester.ui.settings(Slot::Amp).count(), 5);
    assert_eq!(tester.screen.0, tester.redraw());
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
    let save = action_cell(Button::Save);
    assert!(!tester.is_active(save));
    tester.show(Status::Done(switch("Booster", false)));
    assert!(tester.is_active(save));

    assert_eq!(tester.tap(save), None);
    // Touching anything else cancels it.
    tester.touch(Touch::Press(layout::NAME.center()));
    assert_eq!(tester.ui.save, Save::Idle);
    assert_eq!(tester.tap(save), None);
    let preset = NonZeroU8::new(1).unwrap();
    assert_eq!(tester.tap(save), Some(Action::Save(preset)));
    assert_eq!(tester.tap(save), None);

    tester.show(Status::Saved(false));
    assert_eq!(tester.ui.save, Save::Failed);
    assert!(tester.is_active(save));
    assert_eq!(tester.tap(save), None);
    assert_eq!(tester.tap(save), Some(Action::Save(preset)));
    tester.show(Status::Saved(true));
    assert!(!tester.is_active(save));
}

#[test]
fn only_offers_to_save_changes() {
    let mut tester = Tester::connected();
    let save = action_cell(Button::Save);
    let is_offered = |tester: &mut Tester| {
        let is_shown = tester.is_active(save);
        tester.tap(save);
        assert_eq!(tester.ui.save == Save::Confirming, is_shown);
        assert_eq!(tester.screen.0, tester.redraw());
        is_shown
    };
    assert!(!is_offered(&mut tester));

    // Going back to how it was also cancels saving.
    tester.show(Status::Done(switch("Booster", false)));
    assert!(is_offered(&mut tester));
    tester.show(Status::Done(switch("Booster", true)));
    assert_eq!(tester.ui.save, Save::Idle);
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
    let mut saved = tester.ui.tone.clone().unwrap();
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
    tester.tap(dial_cells(0, 5).increase);
    assert!(tester.is_active(action_cell(Button::Save)));
    let command = Command::SetHardwarePreset(NonZeroU8::new(1).unwrap());
    let action = tester.tap(action_cell(Button::Reset));
    assert_eq!(action, Some(Action::Send(command.clone())));
    tester.show(Status::Done(command));
    tester.show(Status::Received(Message::Tone(tone())));
    assert!(!tester.is_active(action_cell(Button::Save)));
    assert_eq!(tester.screen.0, tester.redraw());
}

#[test]
fn only_saves_while_a_preset_is_known() {
    let mut tester = Tester::connected();
    let cells = [Button::Save, Button::Reset].map(action_cell);
    tester.tap(cells[0]);
    tester.show(Status::Waiting);
    for cell in cells.into_iter().chain([action_cell(Button::Tuner)]) {
        assert_eq!(tester.tap(cell), None);
        assert_eq!(tester.tap(cell), None);
        assert!(
            cell.points()
                .all(|point| tester.screen.0[index(point)] == BACKGROUND)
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
    let action = tester.tap(action_cell(Button::Tuner));
    assert_eq!(action, Some(Action::Send(on.clone())));
    assert_eq!(tester.ui.view, View::Effects);
    tester.show(Status::Done(on));
    assert_eq!(tester.ui.view, View::Tuner);
    tester.show(Status::Received(Message::Tuner(None)));
    assert_eq!(tester.screen.0, tester.redraw());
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
        assert_eq!(tester.screen.0, tester.redraw(), "{note} {cents}");
    }
    tester.show(Status::Received(Message::Tuner(None)));
    assert_eq!(tester.screen.0, tester.redraw());
}

#[test]
fn touching_anything_closes_the_tuner() {
    for cell in [layout::amp_cell(1), effect_cell(Slot::Amp)] {
        let mut tester = Tester::connected();
        hear(&mut tester, 4, 0);
        assert_eq!(tester.ui.view, View::Tuner);
        let off = Command::SwitchTuner(false);
        assert_eq!(tester.tap(cell), Some(Action::Send(off.clone())));
        // This one was already on its way.
        hear(&mut tester, 4, 0);
        assert_eq!(tester.ui.view, View::Effects);
        assert_eq!(tester.screen.0, tester.redraw());
        // If it's turned on again, it was on the amp.
        tester.show(Status::Done(off));
        hear(&mut tester, 4, 0);
        assert_eq!(tester.ui.view, View::Tuner);
    }
}

#[test]
fn tuner_follows_the_amp() {
    let mut tester = Tester::connected();
    tester.show(Status::Received(Message::TunerSwitched(true)));
    assert_eq!(tester.ui.view, View::Tuner);
    // Nothing else draws over it.
    let before = tester.screen.0.clone();
    let preset = NonZeroU8::new(2);
    tester.show(Status::Received(Message::HardwarePreset(preset)));
    let (model, is_on) = (id("Booster"), false);
    tester.show(Status::Received(Message::EffectSwitched { model, is_on }));
    assert!(tester.looks_like(BODY, &before));
    tester.show(Status::Received(Message::TunerSwitched(false)));
    assert_eq!(tester.ui.view, View::Effects);
    assert!(tester.is_active(layout::preset_cell(1)));

    tester.show(Status::Received(Message::TunerSwitched(true)));
    tester.show(Status::Waiting);
    assert_eq!(tester.ui.view, View::Message);
    hear(&mut tester, 4, 0);
    assert_eq!(tester.ui.view, View::Message);
}

#[test]
fn hides_the_tuner_if_the_amp_has_none() {
    let mut tester = Tester::connected();
    tester.show(Status::Failed(Command::SwitchTuner(true)));
    assert_eq!(tester.tap(action_cell(Button::Tuner)), None);
    assert_eq!(tester.screen.0, tester.redraw());
    // Another amp may have one.
    tester.show(Status::Connecting);
    tester.show(Status::Received(Message::Tone(tone())));
    assert!(tester.tap(action_cell(Button::Tuner)).is_some());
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
fn two_amps() -> (Screen, Screens) {
    let mut screen = Screen(Vec::from([Rgb565::RED; 480 * 320]));
    let mut screens = Screens::new(&mut screen).unwrap();
    screens.show(&mut screen, amps(0)).unwrap();
    for (link, preset) in [(0, 1), (1, 2)] {
        for status in [
            Status::Connecting,
            Status::Connected,
            Status::Received(Message::HardwarePreset(NonZeroU8::new(preset))),
            Status::Received(Message::Tone(tone())),
        ] {
            screens
                .show(&mut screen, Update::Link(link, status))
                .unwrap();
        }
    }
    (screen, screens)
}

#[test]
fn hidden_amps_dont_draw() {
    let (mut screen, mut screens) = two_amps();
    let before = screen.0.clone();
    for status in [
        Status::Done(switch("Booster", false)),
        Status::Received(Message::Tuner(None)),
        Status::Waiting,
    ] {
        screens.show(&mut screen, Update::Link(1, status)).unwrap();
        assert!(screen.0 == before);
    }
}

#[test]
fn switching_shows_what_happened_meanwhile() {
    let (mut screen, mut screens) = two_amps();
    let first = screen.0.clone();
    let changes = [
        Status::Done(switch("Booster", false)),
        Status::Done(replace("GK800", "AmericanHighGain")),
        Status::Failed(Command::SwitchTuner(true)),
    ];
    for status in changes.clone() {
        screens.show(&mut screen, Update::Link(1, status)).unwrap();
    }
    screens.show(&mut screen, amps(1)).unwrap();

    // It looks like it was shown all along.
    let mut expected = Tester::new();
    draw_amps(
        &mut expected.screen,
        &[
            Some("Spark 2".try_into().unwrap()),
            Some("Spark 40".try_into().unwrap()),
            None,
            None,
        ],
        Some(1),
    )
    .unwrap();
    expected.show(Status::Connecting);
    let preset = NonZeroU8::new(2);
    expected.show(Status::Received(Message::HardwarePreset(preset)));
    expected.show(Status::Received(Message::Tone(tone())));
    for status in changes {
        expected.show(status);
    }
    assert!(screen.0 == expected.screen.0);

    screens.show(&mut screen, amps(0)).unwrap();
    assert!(screen.0 == first);
}

#[test]
fn touches_are_for_the_amp_thats_shown() {
    let (mut screen, mut screens) = two_amps();
    let toggle = |screens: &mut Screens, screen: &mut Screen| {
        let press = Touch::Press(effect_cell(Slot::Drive).center());
        assert_eq!(screens.input(screen, Input::Touch(press)).unwrap(), None);
        screens.input(screen, Input::Touch(Touch::Release)).unwrap()
    };
    let action = || Action::Send(switch("Booster", false));
    assert_eq!(toggle(&mut screens, &mut screen), Some((0, action())));
    screens.show(&mut screen, amps(1)).unwrap();
    assert_eq!(toggle(&mut screens, &mut screen), Some((1, action())));
}

#[test]
fn switching_to_a_missing_amp_shows_the_message() {
    let (mut screen, mut screens) = two_amps();
    let waiting = Update::Link(1, Status::Waiting);
    screens.show(&mut screen, waiting.clone()).unwrap();
    screens.show(&mut screen, amps(1)).unwrap();
    assert_eq!(screens.amps[1].message, "Waiting for amp...");
    let switched = screen.0.clone();
    screens.show(&mut screen, waiting).unwrap();
    assert!(screen.0 == switched);
}

#[test]
fn switching_closes_the_dials() {
    let (mut screen, mut screens) = two_amps();
    let before = screen.0.clone();
    let press = Touch::Press(effect_cell(Slot::Gate).center());
    for touch in [press, Touch::Hold] {
        screens.input(&mut screen, Input::Touch(touch)).unwrap();
    }
    assert!(screen.0 != before);
    screens.show(&mut screen, amps(1)).unwrap();
    screens.show(&mut screen, amps(0)).unwrap();
    assert!(screen.0 == before);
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
        let view = tester.ui.view;
        for (number, command) in expected.iter().enumerate() {
            let action = tester.pedal(Pedal::Short(number));
            assert_eq!(action, Some(Action::Send(command.clone())));
            tester.show(Status::Done(command.clone()));
        }
        assert_eq!(tester.ui.view, view);
        assert_eq!(tester.screen.0, tester.redraw());
    }
    assert_eq!(Tester::connected().pedal(Pedal::Short(PEDALS)), None);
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
    assert_eq!(tester.ui.view, View::Tuner);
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
    assert_eq!(tester.ui.view, View::Message);
}

#[test]
fn anything_closes_the_tuner() {
    let pedals = (0..PEDALS).flat_map(|number| [Pedal::Short(number), Pedal::Long(number)]);
    let knobs = [LEFT, RIGHT, Knob::Press, Knob::Hold];
    let inputs = pedals.map(Input::Pedal).chain(knobs.map(Input::Knob));
    for input in inputs {
        let (mut screen, mut screens) = two_amps();
        let on = Status::Received(Message::TunerSwitched(true));
        screens.show(&mut screen, Update::Link(0, on)).unwrap();
        let action = screens.input(&mut screen, input).unwrap();
        let off = Action::Send(Command::SwitchTuner(false));
        assert_eq!(action, Some((0, off)), "{input:?}");
        assert_eq!(screens.amps[0].view, View::Effects);
    }
}

#[test]
fn pedals_cancel_saving() {
    let mut tester = Tester::connected();
    tester.show(Status::Done(switch("Booster", false)));
    tester.tap(action_cell(Button::Save));
    assert_eq!(tester.ui.save, Save::Confirming);
    tester.pedal(Pedal::Short(0));
    assert_eq!(tester.ui.save, Save::Idle);
    assert_eq!(tester.screen.0, tester.redraw());
}

#[test]
fn a_pedal_goes_to_the_next_amp() {
    let next = |nearby: [bool; SLOTS], selected| {
        let mut screen = Screen(Vec::from([Rgb565::RED; 480 * 320]));
        let mut screens = Screens::new(&mut screen).unwrap();
        let update = Update::Amps {
            names: nearby.map(|is_nearby| is_nearby.then(|| "Spark".try_into().unwrap())),
            selected,
            link: 0,
        };
        screens.show(&mut screen, update).unwrap();
        let action = screens.input(&mut screen, Input::Pedal(NEXT_AMP));
        match action.unwrap() {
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
    let before = tester.screen.0.clone();
    assert_eq!(tester.knob(RIGHT), None);
    assert_eq!(tester.ui.outlined, Some(Slot::Amp));
    assert!(tester.screen.0 != before);
    for (knob, last) in [(RIGHT, Slot::Reverb), (LEFT, Slot::Gate)] {
        for _ in 0..Slot::ALL.len() {
            tester.knob(knob);
            assert_eq!(tester.screen.0, tester.redraw());
        }
        assert_eq!(tester.ui.outlined, Some(last));
    }
    // Drawing the effect keeps the outline.
    tester.show(Status::Done(switch("bias.noisegate", false)));
    assert_eq!(tester.screen.0, tester.redraw());
    tester.knob(Knob::Press);
    assert_eq!(tester.ui.view, View::Dials { slot: Slot::Gate });
    tester.knob(Knob::Hold);
    assert_eq!(tester.ui.view, View::Effects);
    assert_eq!(tester.ui.outlined, Some(Slot::Gate));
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
        assert_eq!(tester.ui.settings(Slot::Amp).next().unwrap().value, end);
        assert_eq!(tester.screen.0, tester.redraw());
    }
    assert_eq!(tester.knob(Knob::Press), None);
    assert_eq!(tester.screen.0, tester.redraw());
    assert_eq!(tester.knob(RIGHT), turn("GK800", 1, 22));
    // After the last comes the first.
    for _ in 0..4 {
        tester.knob(Knob::Press);
    }
    assert_eq!(tester.knob(RIGHT), turn("GK800", 0, 1));
    // Touching a dial selects it too.
    tester.tap(dial_cells(3, 5).increase);
    assert_eq!(tester.screen.0, tester.redraw());
    assert_eq!(tester.knob(RIGHT), turn("GK800", 3, 27));
}

#[test]
fn the_knob_turns_switches_on_to_the_right() {
    let mut tester = Tester::connected();
    tester.open_dials(Slot::Delay);
    tester.tap(dial_cells(4, 5).all());
    assert_eq!(tester.knob(RIGHT), None);
    assert_eq!(tester.knob(LEFT), turn("DelayRe201", 4, 0));
    assert_eq!(tester.knob(LEFT), None);
    assert_eq!(tester.knob(RIGHT), turn("DelayRe201", 4, 100));
    assert_eq!(tester.screen.0, tester.redraw());
}

#[test]
fn the_knob_turns_pages() {
    let mut tester = Tester::connected();
    let slot = Slot::Amp;
    tester.hold(slot);
    for (knob, page) in [(RIGHT, 2), (RIGHT, 2), (LEFT, 1), (LEFT, 0), (LEFT, 0)] {
        tester.knob(knob);
        assert_eq!(tester.ui.view, View::Models { slot, page });
    }
    tester.knob(Knob::Press);
    assert_eq!(tester.ui.view, View::Dials { slot });
    tester.knob(Knob::Hold);
    tester.hold(slot);
    tester.knob(Knob::Hold);
    assert_eq!(tester.ui.view, View::Effects);
    assert_eq!(tester.screen.0, tester.redraw());
}

#[test]
fn switching_amps_moves_the_outline() {
    let (mut screen, mut screens) = two_amps();
    let first = screen.0.clone();
    screens.show(&mut screen, amps(1)).unwrap();
    let second = screen.0.clone();
    screens.input(&mut screen, Input::Knob(RIGHT)).unwrap();
    let outlined = screen.0.clone();
    assert!(outlined != second);
    screens.show(&mut screen, amps(0)).unwrap();
    assert!(screen.0 == first);
    screens.show(&mut screen, amps(1)).unwrap();
    assert!(screen.0 == outlined);
}

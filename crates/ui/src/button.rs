//! Finds out which button is where, by laying out the views.

use buoyant::environment::LayoutEnvironment;
use buoyant::event::{Event, EventContext, EventResult};
use buoyant::layout::ResolvedLayout;
use buoyant::primitives::{Point, ProposedDimensions, Size, geometry};
use buoyant::view::{ViewLayout, ViewMarker};
use embedded_graphics::primitives::Rectangle;
use heapless::Vec;

use crate::Button;

/// More than any page has: the bar has 7, and 8 dials with 3 each and a button to go
/// back are the most below it.
const MAX_BUTTONS: usize = 40;

/// Where the buttons on the screen are. Laying out a view adds the ones in it.
#[derive(Default)]
pub struct Buttons(Vec<(Button, Rectangle), MAX_BUTTONS>);

impl Buttons {
    /// The button at a point, and all of its area.
    pub fn at(&self, point: embedded_graphics::geometry::Point) -> Option<(Button, Rectangle)> {
        let mut buttons = self.0.iter().copied();
        buttons.find(|(_, area)| area.contains(point))
    }

    #[cfg(test)]
    pub fn all(&self) -> &[(Button, Rectangle)] {
        &self.0
    }
}

/// Makes a view a button. Buoyant has these too, but they only react to letting go,
/// and can't tell how long they were held.
pub struct Touchable<V> {
    button: Button,
    view: V,
}

impl<V: ViewMarker> Touchable<V> {
    pub fn new(button: Button, view: V) -> Self {
        Self { button, view }
    }
}

impl<V: ViewMarker> ViewMarker for Touchable<V> {
    type Renderables = V::Renderables;
    type Transition = V::Transition;
}

impl<V: ViewLayout<Buttons>> ViewLayout<Buttons> for Touchable<V> {
    type State = V::State;
    type Sublayout = ResolvedLayout<V::Sublayout>;
    type FocusTree = V::FocusTree;

    fn priority(&self) -> i8 {
        self.view.priority()
    }

    fn is_empty(&self) -> bool {
        self.view.is_empty()
    }

    fn transition(&self) -> Self::Transition {
        self.view.transition()
    }

    fn build_state(&self, buttons: &mut Buttons) -> Self::State {
        self.view.build_state(buttons)
    }

    fn layout(
        &self,
        offer: &ProposedDimensions,
        env: &impl LayoutEnvironment,
        buttons: &mut Buttons,
        state: &mut Self::State,
    ) -> ResolvedLayout<Self::Sublayout> {
        let layout = self.view.layout(offer, env, buttons, state);
        ResolvedLayout {
            resolved_size: layout.resolved_size,
            sublayouts: layout,
        }
    }

    /// This only happens once for each view, when its place is final.
    fn render_tree(
        &self,
        layout: &Self::Sublayout,
        origin: Point,
        env: &impl LayoutEnvironment,
        buttons: &mut Buttons,
        state: &mut Self::State,
    ) -> Self::Renderables {
        let area = geometry::Rectangle::new(origin, Size::from(layout.resolved_size));
        let is_added = buttons.0.push((self.button, area.into())).is_ok();
        debug_assert!(is_added, "too many buttons");
        self.view
            .render_tree(&layout.sublayouts, origin, env, buttons, state)
    }

    fn handle_event(
        &self,
        _: &Event,
        _: &EventContext,
        _: &mut Self::Renderables,
        _: &mut Buttons,
        _: &mut Self::State,
        _: &mut Self::FocusTree,
    ) -> EventResult {
        EventResult::Deferred
    }
}

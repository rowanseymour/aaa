//! The flares team commands place, and how many a side keeps.

use std::collections::HashMap;

use crate::{GameData, Id, defs};

/// What `[FlareComponent]` gives a flare that sets nothing.
const DURATION: f32 = 180.0;
const OFFSET: [f32; 3] = [0.0, 0.0, 7.0];
const ALL_ALLIES: [f32; 3] = [1.0, 1.0, 1.0];
/// How many flares a side keeps where the settings don't say.
const MOST_FLARES: usize = 5;

/// A template whose things are flares.
#[derive(Debug, Clone, PartialEq)]
pub struct Flare {
    /// The order it asks allies for, e.g. `kill`.
    pub command: Id,
    /// Whether it's placed on a thing rather than a place.
    pub on_thing: bool,
    /// Seconds it lasts.
    pub duration: f32,
    /// Where it's drawn from the thing it's on, across, along and up.
    pub offset: [f32; 3],
    /// Its colour when it's for all allies, red, green and blue.
    pub all_allies: [f32; 3],
}

impl GameData {
    /// Every flare template, by template id.
    pub fn flares(&self) -> HashMap<Id, Flare> {
        self.by_template(|t| flare(t.flare_component.as_ref()?))
    }

    /// How many flares a side keeps at once.
    pub fn most_flares(&self) -> usize {
        self.svar(|v| v.max_flares_per_kingdom)
            .map_or(MOST_FLARES, |n| n as usize)
    }
}

fn flare(f: &defs::FlareComponent) -> Option<Flare> {
    Some(Flare {
        command: f.command.clone()?,
        on_thing: f.target_actor.unwrap_or(false),
        duration: f.default_duration.unwrap_or(DURATION),
        offset: f.actor_offset.unwrap_or(OFFSET),
        all_allies: f.all_ally_color.unwrap_or(ALL_ALLIES),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn component(text: &str) -> defs::FlareComponent {
        let parsed = tgi::parse(text);
        let templates = tgi::Templates::new([&parsed.root]);
        let block = parsed.root.blocks_of("FlareComponent").next().unwrap();
        templates.deserialize(block).unwrap()
    }

    #[test]
    fn a_flare_takes_the_components_defaults_for_what_it_leaves_out() {
        let found = flare(&component(
            "[FlareComponent]\n{\n\ttarget_actor = true\n\tcommand = kill\n}\n",
        ));
        assert_eq!(
            found,
            Some(Flare {
                command: Id::from("kill"),
                on_thing: true,
                duration: 180.0,
                offset: [0.0, 0.0, 7.0],
                all_allies: [1.0, 1.0, 1.0],
            })
        );
        let place = flare(&component(
            "[FlareComponent]\n{\n\ttarget_location = true\n\tcommand = explore\n\
             \tdefault_duration = 30\n}\n",
        ))
        .unwrap();
        assert!(!place.on_thing);
        assert_eq!(place.duration, 30.0);
    }

    #[test]
    fn a_flare_without_an_order_is_none() {
        assert_eq!(flare(&component("[FlareComponent]\n{\n}\n")), None);
    }
}

//! Things the map's triggers make in play, and the names they give them.

use tgdata::{Id, Shape};
use tgmap::Domain;
use tgmap::pathing::CELL_SIZE;
use tgmap::triggers::{Parameter, Value};

use crate::summons::{FACING, rings};
use crate::{Prop, World, heading};

/// How many rings round the place a clear spot is looked for in, a half
/// tile apart.
const RINGS: u32 = 8;

impl World {
    /// Makes `template` for the side `owner` at the clear spot nearest
    /// `at`, giving it `name` unless that's empty. Whether anything was
    /// made: nothing is for a name something in the world bears already.
    pub(crate) fn make_named(
        &mut self,
        template: &Id,
        owner: u32,
        at: [f32; 2],
        name: &str,
    ) -> bool {
        if !name.is_empty() && self.name_taken(name) {
            return false;
        }
        let id = match self.make(template, owner, at) {
            Some(id) => id,
            None => {
                log::debug!("triggers can't make {template} at {at:?}");
                return false;
            }
        };
        if !name.is_empty() {
            self.triggers.names.push((name.to_string(), id));
        }
        true
    }

    /// Makes `template` at the clear spot nearest `at`, returning its id.
    fn make(&mut self, template: &Id, owner: u32, at: [f32; 2]) -> Option<u32> {
        self.sides.player(owner)?;
        if let Some(kind) = self.rules.props.get(template).copied() {
            let (to, facing) = self.made_spot(at, Some(kind.shape), Domain::Land)?;
            let id = self.take_ids(1);
            self.props.push(Prop {
                id,
                template: template.clone(),
                owner: kind.ownable.then_some(owner),
                position: to,
                facing,
                died: None,
                gone: false,
            });
            return Some(id);
        }
        let mut organization = self.rules.raisable.get(template)?.clone();
        organization.owner = owner;
        let r = match organization.lone() {
            // Its own shape is tested whether it blocks or not.
            true => {
                let member = &organization.members[0];
                let body = self.rules.bodies.get(&member.template);
                let shape = body.map(|f| f.shape).or(member.shape);
                let domain = match body.is_some_and(|f| f.water) {
                    true => Domain::Naval,
                    false => Domain::Land,
                };
                let (to, facing) = self.made_spot(at, shape, domain)?;
                organization.place(to, facing);
                self.add_new_organization(organization)
            }
            false => {
                let shape = self.rules.organization_shapes.get(template).copied();
                let (to, facing) = self.made_spot(at, shape, Domain::Land)?;
                self.summon_regiment(organization, to, facing)?
            }
        };
        Some(self.organizations[r].id)
    }

    /// The first clear spot for something of `shape` at or round `at`,
    /// and the way it faces there: the default way at `at`, else away
    /// from it.
    fn made_spot(
        &self,
        at: [f32; 2],
        shape: Option<Shape>,
        domain: Domain,
    ) -> Option<([f32; 2], [f32; 2])> {
        let spots = rings(at, FACING, CELL_SIZE / 2.0, RINGS);
        let to = self.first_clear_on(spots, FACING, shape, domain, &self.blocking())?;
        let away = heading(at, to);
        Some((to, away.unwrap_or(FACING)))
    }

    /// Whether something still in the world bears `name`.
    pub(crate) fn name_taken(&self, name: &str) -> bool {
        (self.triggers.names.iter())
            .any(|(n, id)| n.eq_ignore_ascii_case(name) && self.by_id(*id).is_some())
    }
}

/// The template a creating effect's parameter names, whichever kind of
/// template the effect offers.
pub(crate) fn made_template(p: Option<&Parameter>) -> Option<Id> {
    match p.map(|p| (p.source.as_str(), &p.value))? {
        ("mi_actor_data_named" | "mi_unit_data" | "mi_organization_data", Value::String(n))
            if !n.is_empty() =>
        {
            Some(Id::from(n.as_str()))
        }
        _ => None,
    }
}

/// The map position a parameter gives.
pub(crate) fn location(p: Option<&Parameter>) -> Option<[f32; 2]> {
    match p.map(|p| (p.source.as_str(), &p.value))? {
        ("mi_location", Value::Location([x, y, _])) => Some([*x, *y]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use tgdata::{Id, Shape};
    use tgmap::{Domain, Tile};

    use crate::testing::*;

    /// A lone thing of `template` that player 1 can have made, standing on
    /// water if it `floats`, two tiles across.
    fn raisable(w: &mut crate::World, template: &str, floats: bool) {
        let mut m = member(0, [0.0, 0.0], 1.0);
        m.template = template.into();
        w.rules
            .raisable
            .insert(template.into(), organization(0, template, 0, m));
        let body = crate::Body {
            shape: Shape::Circle { radius: 1.0 },
            water: floats,
        };
        w.rules.bodies.insert(template.into(), body);
    }

    #[test]
    fn what_floats_is_made_on_water_and_anything_needs_room_for_its_shape() {
        let mut w = battle(&[1, 2], vec![soldier(vec![]), soldier(vec![])], at_war());
        for y in 0..w.pathing.side as i32 {
            for x in 0..4 {
                w.pathing.set(Tile::new(x, y), Domain::Naval);
            }
        }
        raisable(&mut w, "boat", true);
        raisable(&mut w, "ghost", false);
        // Aimed at land just off the water, the boat goes onto the water.
        assert!(w.make_named(&Id::from("boat"), 1, [8.5, 20.0], "Boat"));
        let boat = w.units.last().unwrap();
        assert!(boat.position[0] < 8.0, "{:?}", boat.position);
        assert_eq!(boat.domain, Domain::Naval);
        // Made beside a unit, something that doesn't block still needs
        // room for its shape.
        w.units[0].shape = Some(Shape::Circle { radius: 0.5 });
        let [x, y] = w.units[0].position;
        let at = [x + 1.2, y];
        assert!(w.make_named(&Id::from("ghost"), 1, at, ""));
        assert_ne!(w.units.last().unwrap().position, at);
    }
}

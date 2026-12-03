//! What a city centre, or a building of its town, brings with it as it
//! arrives on the map: the layouts it builds from, the names its city can
//! take and the ground it paints under itself.

use std::collections::{HashMap, HashSet};

use crate::{GameData, Id, defs};

/// One thing a layout creates, placed relative to what builds it.
#[derive(Debug, Clone, PartialEq)]
pub struct TownObject {
    pub template: Id,
    /// Metres to its right and ahead of what builds it.
    pub offset: [f32; 2],
    /// The way it faces, to the right and ahead of what builds it.
    pub orientation: [f32; 2],
}

/// What a template with a `[CityComponent]` builds as it arrives.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Town {
    /// Each layout's objects, in the order the layouts are written.
    pub layouts: Vec<Vec<TownObject>>,
    /// Whether it holds a city, which what its layouts create joins.
    pub city: bool,
    /// The list its city's name is drawn from.
    pub name_list: Option<Id>,
}

/// The terrain a building paints under itself before play.
#[derive(Debug, Clone, PartialEq)]
pub struct BaseTerrain {
    pub variation: Id,
    /// How much further than its blocking shape it paints.
    pub padding: f32,
}

impl GameData {
    /// What each template with a `[CityComponent]` builds, by template.
    pub fn towns(&self) -> HashMap<Id, Town> {
        self.by_template(|t| {
            let c = t.city_component.as_ref()?;
            let layouts = (c.layout.iter())
                .map(|l| l.object.iter().filter_map(object).collect())
                .collect();
            Some(Town {
                layouts,
                city: c.zone_radius.is_some_and(|r| r > 0.0),
                name_list: crate::not_null(t.name_list_ids.clone()),
            })
        })
    }

    /// The names each name list holds, in its order, by list.
    pub fn name_lists(&self) -> HashMap<Id, Vec<String>> {
        let files = self.parse_tgis(|n| n.starts_with("namelists/"));
        let strings = self.strings();
        let mut out = HashMap::new();
        for f in crate::scoped(&files) {
            for list in f.root.blocks_of("NameList") {
                if let Some(id) = list.value("ids").map(Id::from) {
                    let names = (list.blocks_of("Name"))
                        .map(|n| strings.localized(n.value("name").unwrap_or_default()))
                        .collect();
                    out.entry(id).or_insert(names);
                }
            }
        }
        out
    }

    /// The terrain each template paints under itself on maps of `biome`,
    /// by template; those with none for it are left out.
    pub fn base_terrains(&self, biome: &str) -> HashMap<Id, BaseTerrain> {
        self.by_template(|t| {
            let b = t.base_terrain.as_ref()?;
            let entry = (b.biome_base_terrain.iter())
                .rfind(|e| e.biome_ids.as_ref().is_some_and(|i| i.as_str() == biome))?;
            Some(BaseTerrain {
                variation: crate::not_null(entry.variation_ids.clone())?,
                padding: b.padding.unwrap_or(0.0),
            })
        })
    }

    /// The templates with a `[StructureComponent]`, which join the city of
    /// the town that creates them.
    pub fn structures(&self) -> HashSet<Id> {
        self.by_template(|t| t.structure_component.as_ref().map(|_| ()))
            .into_keys()
            .collect()
    }
}

fn object(o: &defs::CityObject) -> Option<TownObject> {
    Some(TownObject {
        template: crate::not_null(o.object_ids.clone())?,
        offset: o.offset.unwrap_or_default(),
        orientation: o.orientation.unwrap_or([0.0, -1.0]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_centre_lists_its_layouts_objects_in_order() {
        let text = "[Template Block01 Inherit=CityLayout]\n{\n\
             \t[Object]\n\tobject_ids = block\n\toffset = 16,-16\n\
             \t[Object]\n\tobject_ids = bank\n\toffset = 0,8\n\torientation = +1,0\n}\n\
             [Thing]\n{\n\tIDS = centre\n\tname_list_ids = names\n\
             \t[CityComponent]\n\t{\n\t\tzone_radius = 40\n\
             \t\t[Layout Template=Block01]\n\t\t[Layout]\n\t}\n}\n";
        let things: Vec<defs::Thing> = crate::tests::read_all(text, "Thing");
        let c = things[0].city_component.as_ref().unwrap();
        let layouts: Vec<Vec<TownObject>> = (c.layout.iter())
            .map(|l| l.object.iter().filter_map(object).collect())
            .collect();
        assert_eq!(layouts.len(), 2);
        assert_eq!(
            layouts[0],
            [
                TownObject {
                    template: Id::from("block"),
                    offset: [16.0, -16.0],
                    orientation: [0.0, -1.0],
                },
                TownObject {
                    template: Id::from("bank"),
                    offset: [0.0, 8.0],
                    orientation: [1.0, 0.0],
                },
            ]
        );
        assert!(layouts[1].is_empty());
    }
}

//! The order the game reads a thing's fields in, which decides what a
//! refused thing keeps: the fields read before the one it was refused for
//! (`docs/spec/data.toml#field-order-of-things`). What the order doesn't
//! name isn't read, so a refused thing doesn't keep it. Things of the
//! visual effect categories and the cutscene, camera and dynamic doodad
//! ones aren't covered.

use tgi::{Block, Item};

/// One step of reading a section.
enum Step {
    /// Every field with this key.
    Key(&'static str),
    /// Every field whose key starts with this.
    Prefix(&'static str),
    /// Every section of this kind, read whole.
    Whole(&'static str),
    /// Every section of this kind, each read by its steps.
    Section(&'static str, fn() -> &'static [Step]),
    /// These steps when the section's field has one of these values.
    When(&'static str, &'static [&'static str], &'static [Step]),
    /// The first steps when the section has a section of this kind, the
    /// others when it hasn't.
    IfHas(&'static str, &'static [Step], &'static [Step]),
}

use Step::*;

const BASE: &[Step] = &[
    Key("name"),
    Section("Flags", || {
        &[
            Key("ethereal"),
            Key("revealed"),
            Key("tributable"),
            Key("blocking"),
            Key("corpse_blocking"),
            Key("invulnerable"),
            Key("flying"),
            Key("water_based"),
            Key("flatten_terrain"),
            Key("targetable"),
            Key("random_orientation"),
            Key("tile_locked"),
            Key("axis_locked"),
            Key("invisible"),
            Key("radar"),
            Key("ownable"),
            Key("conform_to_terrain"),
            Key("allow_alpha_blend"),
        ]
    }),
];

const OBJECT: &[Step] = &[
    Key("needs_space_for_settlement_zone"),
    Key("description"),
    Section("Size", || {
        &[
            Key("height"),
            Key("scale_min"),
            Key("scale_max"),
            Key("blocking_shape"),
            When("blocking_shape", &["circle"], &[Key("blocking_radius")]),
            When("blocking_shape", &["square"], &[Key("square_size")]),
            When(
                "blocking_shape",
                &["rect"],
                &[Key("rect_height"), Key("rect_width")],
            ),
            Key("soft_shape"),
            When("soft_shape", &["circle"], &[Key("soft_radius")]),
            When("soft_shape", &["square"], &[Key("soft_square_size")]),
            When(
                "soft_shape",
                &["rect"],
                &[Key("soft_rect_height"), Key("soft_rect_width")],
            ),
            Key("target_shape"),
            When("target_shape", &["circle"], &[Key("target_radius")]),
            When("target_shape", &["square"], &[Key("target_square_size")]),
            When(
                "target_shape",
                &["rect"],
                &[Key("target_rect_height"), Key("target_rect_width")],
            ),
        ]
    }),
    Section("View", || {
        &[
            Key("resource_prefix"),
            Section("TextureSearchPath", || &[Key("path")]),
            Key("disable_unit_fog"),
            Key("unique"),
            Key("minimap_icon"),
            Key("aspects_as_variations"),
            Whole("AspectNormal"),
            Whole("Aspect"),
            Key("shadow_type"),
            Key("shadow_texture"),
            Key("icon"),
            Key("banner_ids"),
            Key("banner_icon"),
            Key("use_faction_banner"),
            Key("z_offset"),
            Key("radar_factor"),
            Key("selected_vfx"),
            Key("focused_vfx"),
            Key("portrait_ids"),
            Key("idle_loops_min"),
            Key("idle_loops_max"),
            Whole("WhenCreated"),
            Whole("WhenDestroyed"),
            Whole("WhenSelected"),
            Whole("WhenCommanded"),
            Whole("WhenCommandedAggressive"),
            Whole("WhenConstructed"),
            Section("Swivel", || {
                &[
                    Key("swivel_node_ids"),
                    Key("swivel_inertia"),
                    Key("spring_constant"),
                    Key("swivel_mass"),
                    Key("wind_sway"),
                    Key("recoil"),
                    Key("impact_sway"),
                    Key("movement_inertia"),
                    Key("sway_speed"),
                    Key("sway_strength"),
                ]
            }),
            Key("align_with_wind"),
            Key("vfx_attached_scale_size"),
        ]
    }),
    Section("Placement", || {
        &[
            Key("placement_group_IDS"),
            Key("placement_category"),
            Key("weight"),
            Section("Biome", || {
                &[
                    Key("IDS"),
                    Key("weight"),
                    Section("Terrain", || {
                        &[Key("IDS"), Key("weight"), Key("primary_doodad")]
                    }),
                ]
            }),
        ]
    }),
    Section("BaseTerrain", || {
        &[
            Key("padding"),
            Key("default_variation_IDS"),
            Key("default_connecting_variation_IDS"),
            Section("BiomeBaseTerrain", || {
                &[
                    Key("biome_IDS"),
                    Key("variation_IDS"),
                    Key("connecting_variation_IDS"),
                ]
            }),
        ]
    }),
    Section("RandomObject", || {
        &[Key("random_object_ids"), Key("weight")]
    }),
];

const ACTOR: &[Step] = &[
    Key("editor_name"),
    Key("recruitable"),
    Key("transport_actor"),
    Key("fall_drag"),
    Key("name_list_ids"),
    Key("numbered"),
    Key("show_faction_portrait"),
    Key("blocking_while_dying"),
    Key("hide_if_missing_properties"),
    Key("starting_location_priority"),
    Section("Stance", || {
        &[
            Key("ids"),
            Key("aspect_ids"),
            Key("property_ids"),
            Key("health"),
            Key("actor_state"),
        ]
    }),
    Whole("WhenEnter"),
    Whole("WhenLeave"),
    Section("DetectionComponent", || {
        &[Key("detection_range"), Key("remote_detection_range")]
    }),
    Section("PropertiesComponent", || &[Whole("Property")]),
    Section("CharacterComponent", || {
        &[
            Key("animation_blend_time"),
            Whole("Animation"),
            Whole("AspectAnimationSet"),
        ]
    }),
    Section("PerformerComponent", || {
        &[
            Key("attack_height"),
            Key("mana_max"),
            Key("mana_regeneration"),
            Key("move_bonus"),
            Key("use_bonus"),
            Key("wait_bonus"),
            Key("cv_bias"),
            Key("check_damage_resistance"),
            Section("Turret", turret),
            Section("Ability", ability),
        ]
    }),
    Section("DefenderComponent", || {
        &[Key("control_range"), Section("Ability", ability)]
    }),
    Section("MoverComponent", || {
        &[
            Key("speed_max"),
            Key("collision_impulse"),
            Key("acceleration"),
            Key("turn_radius"),
            Key("turn_type"),
            Key("tire_circumference"),
            Whole("Tire"),
            Whole("TrackInfo"),
            Key("trailer_actor"),
            Whole("TrailerHitch"),
            Whole("WhenStartMoving"),
            Whole("WhenStopMoving"),
        ]
    }),
    Section("BodyComponent", || {
        &[
            Key("defense"),
            Key("captureable"),
            Key("destructible"),
            Key("health"),
            Key("rot_time"),
            Key("sink_time"),
            Key("unit_shortfall_damage_rate"),
            Key("defense_icon"),
            Section("OnDeathAbility", ability),
            Whole("WhenStartDie"),
            Whole("WhenHealth"),
            Key("health_bar_vfx_ids"),
        ]
    }),
    Section("ProjectileComponent", || {
        &[
            Key("projectile_speed"),
            Key("projectile_type"),
            Key("projectile_spread"),
            Key("projectile_life"),
        ]
    }),
    Section("EconomyComponent", || {
        &[
            Key("supply_required"),
            Whole("Cost"),
            Whole("Upkeep"),
            Whole("Production"),
        ]
    }),
    Section("ElementComponent", || {
        &[
            Key("resupply_rate"),
            Key("morale_value"),
            Key("group_priority"),
            Key("primary_minimum_health"),
            Key("primary_time_to_death"),
            Key("required_structures"),
            Key("required_properties"),
            Key("denizen_type"),
            Key("random_hero"),
            Whole("SupportProperty"),
        ]
    }),
    Section("AircraftComponent", || {
        &[
            Key("taxi_scale"),
            Key("taxi_height"),
            Key("taxi_speed"),
            Key("operational_height"),
            Key("bank_factor"),
        ]
    }),
    Section("TransportComponent", || &[Key("deployment_delay")]),
    Section("OrganizationComponent", || {
        &[
            Key("supply_used"),
            Key("shortfall_damage_rate"),
            Key("company_group_priority"),
            Key("morale_breakpoint"),
            Key("control_range"),
            Key("operational_range"),
            Key("layout_IDS"),
            Key("entrenchment_time"),
            Key("rampages"),
            Key("rampage_wait_chance"),
            Key("rampage_points_to_try"),
            Key("rampage_direction"),
            Key("rampage_distance"),
            Key("rampage_max_detached_ratio"),
            Key("rampage_aggressive"),
            Key("recruit_time"),
            Key("recruit_full"),
            Key("in_supply_detached"),
            Whole("Slot"),
        ]
    }),
    Section("DenizenComponent", || {
        &[
            Key("guard_range"),
            Key("guard_operational_range"),
            Whole("Organization"),
            Whole("DenizenGroup"),
            Whole("Inventory"),
            Whole("Runway"),
            Whole("DeploymentInfo"),
            Whole("AirAttackCost"),
            Whole("AirReconCost"),
        ]
    }),
    Section("SupplyComponent", || {
        &[Key("supply_range"), Key("is_relay"), Key("stockpile_max")]
    }),
    Section("WallComponent", || &[Key("gate"), Key("can_gate_close")]),
    Section("StructureComponent", || {
        &[Whole("SupportProperty"), Whole("TechnologyProperty")]
    }),
    Section("SettlementComponent", || {
        &[
            Key("default_layout_ids"),
            Key("connected_wall"),
            Key("first_level_has_walls"),
            Key("wall_neighbor_damage_factor"),
            Section("AvailableStructures", || {
                &[Section("Structure", || &[Key("structure_ids")])]
            }),
            Section("Levels", || {
                &[Section("Level", || {
                    &[
                        Key("settlement_center_ids"),
                        Key("wallset_ids"),
                        Key("max_structures"),
                    ]
                })]
            }),
            Section("Placeholders", || {
                &[
                    Key("wall_segment_placeholder_ids"),
                    Key("wall_corner_placeholder_ids"),
                    Key("gate_placeholder_ids"),
                ]
            }),
            Section("Shape", || {
                &[
                    Key("wall_diameter"),
                    Key("num_wall_sides"),
                    Key("num_wall_gates"),
                ]
            }),
            Section("StructureLayouts", || {
                &[Section("Layout", || &[Key("layout_ids")])]
            }),
            Key("intruder_raze_property"),
        ]
    }),
    Section("ConstructionComponent", || {
        &[
            Key("finished_node_name"),
            Key("construction_node_name_prefix"),
            Whole("Upgrade"),
            Key("can_sell"),
            Key("can_raze"),
            Key("cannot_upgrade_description"),
        ]
    }),
    Section("RecruitComponent", || &[Whole("RecruitActor")]),
    Section("ExperienceComponent", || {
        &[Key("fake_cv_value"), Whole("ExperienceLevel")]
    }),
    Section("BuilderComponent", || &[Whole("BuildActor")]),
    Section("LairComponent", || {
        &[
            Key("spawn_max"),
            Key("event_time"),
            Key("event_chance"),
            Key("marauder_chance"),
            Key("spawn_distance"),
            Key("spawn_ids"),
            Key("reward"),
        ]
    }),
    Section("FlareComponent", || {
        &[
            Key("default_duration"),
            Key("actor_offset"),
            Key("all_ally_color"),
            Key("command"),
            Key("target_actor"),
            Key("target_location"),
        ]
    }),
    Whole("MetaGameComponent"),
    Section("PortalComponent", || {
        &[
            Whole("DeploymentData"),
            Whole("WhenTeleportedFrom"),
            Whole("WhenTeleportedTo"),
        ]
    }),
    Section("CityComponent", || &[Whole("Layout"), Key("zone_radius")]),
    Section("HQComponent", || &[Key("max_attachments")]),
    Section("MobileDeploymentComponent", || {
        &[
            Key("unpack_to_actor_ids"),
            Key("pack_health_min"),
            Key("packing_length"),
            Key("unpacking_length"),
            Key("packed_position_offset"),
            Key("packed_orientation"),
        ]
    }),
    Section("ResearchComponent", || &[Whole("ResearchItem")]),
    Section("RandomActor", || &[Key("random_actor_ids"), Key("weight")]),
];

fn turret() -> &'static [Step] {
    &[
        Key("turret_ids"),
        Key("yaw_rotation_per_sec_degrees"),
        Key("pitch_rotation_per_sec_degrees"),
        Key("yaw_rotation_range_degrees"),
        Key("pitch_rotation_range_start_degrees"),
        Key("pitch_rotation_range_end_degrees"),
        Key("yaw_start_degrees"),
        Key("pitch_start_degrees"),
        Key("offset"),
        Key("reset_time"),
        Key("can_reset"),
        Key("can_preaim"),
    ]
}

fn ability() -> &'static [Step] {
    &[
        Key("reload_time"),
        Key("priority"),
        Key("move_weight"),
        Key("use_weight"),
        Key("wait_weight"),
        Key("move_bonus"),
        Key("use_bonus"),
        Key("wait_bonus"),
        Key("spawn_position"),
        Key("spawn_bone_ids"),
        Key("idle_animation"),
        // `animation1`, `animation2` and so on.
        Prefix("animation"),
        IfHas(
            "AbilityDefinition",
            &[Section("AbilityDefinition", ability_definition)],
            &[Key("ability_IDS")],
        ),
        Key("turret_ids"),
        Key("required_properties"),
        Key("required_experience_min"),
        Key("required_experience_max"),
        Key("fuzzy_range"),
        Whole("Cost"),
        Key("cost_faction_experience"),
    ]
}

fn ability_definition() -> &'static [Step] {
    &[
        Key("ids"),
        Key("name"),
        Key("description"),
        Key("min_range"),
        Key("recharge_time"),
        Key("range"),
        Key("targets"),
        Key("icon"),
        Key("ability_type"),
        Key("area"),
        Key("mana_cost"),
        Key("impact_impulse"),
        Key("recoil_impulse"),
        Key("volley_area"),
        Key("max_targets"),
        Key("attenuation_range_min"),
        Key("attenuation_factor_max"),
        Key("impulse_area"),
        Section("Flags", || {
            &[
                Key("VORPAL"),
                Key("SPELL"),
                Key("ENCHANTMENT"),
                Key("BOMBARD"),
                Key("CENTER_ON_SOURCE"),
                Key("TARGET_LOCATION"),
                Key("HEAL"),
                Key("IGNORE_FOR_CV"),
                Key("SUMMON_MULTIPLE"),
                Key("SUMMON_UNIQUE"),
                Key("PRIMARY_ISLAND_ONLY"),
            ]
        }),
        Key("projectile_ids"),
        Section("Effect", effect),
        Whole("WhenStart"),
        Whole("WhenDo"),
        Whole("WhenEnd"),
        Whole("WhenDoPerTarget"),
        Whole("WhenDoPerSummoned"),
        Key("target_location_vfx"),
    ]
}

fn effect() -> &'static [Step] {
    &[
        Key("type"),
        When(
            "type",
            &["MAIN_DAMAGE", "ADD_DAMAGE"],
            &[
                Key("targets"),
                Key("hide_from_tooltip"),
                Key("amount"),
                Key("damage_type_IDS"),
            ],
        ),
        When(
            "type",
            &["HEAL"],
            &[
                Key("targets"),
                Key("hide_from_tooltip"),
                Key("amount"),
                Key("heal_type"),
            ],
        ),
        When(
            "type",
            &["MORALE_GAIN", "MORALE_LOSS"],
            &[Key("targets"), Key("hide_from_tooltip"), Key("amount")],
        ),
        When(
            "type",
            &["SUMMON"],
            &[
                Key("targets"),
                Key("hide_from_tooltip"),
                Key("object_ids"),
                Key("dynamic_campaign_object_ids"),
                Key("property_ids"),
                Key("controllable"),
                Key("unique_target_flags"),
            ],
        ),
        When(
            "type",
            &["CAPTURE", "DESCRIBE_ECONOMY"],
            &[Key("targets"), Key("hide_from_tooltip")],
        ),
        When("type", &["STEAL_RESOURCES"], &[Whole("ResourcesAmount")]),
        When(
            "type",
            &["ENCHANTMENT"],
            &[
                Key("targets"),
                Key("hide_from_tooltip"),
                Section("EnchantmentProperty", enchantment),
            ],
        ),
    ]
}

fn enchantment() -> &'static [Step] {
    &[
        Key("ids"),
        Key("name"),
        Key("description"),
        Section("Modifier", modifier),
        Key("enabled_target_flags"),
        Key("performer_cv_bias"),
        Key("icon"),
        Key("action_button_icon"),
        Key("required_properties"),
        Whole("WhenAdded"),
        Whole("WhenRemoved"),
        Key("pass_down_recruit"),
        Key("pass_down_denizen"),
        Key("pass_down_members"),
        Key("is_role_property"),
        Key("role_glyph"),
        Key("is_technology"),
        Key("duration"),
        Key("enchantment_type"),
    ]
}

fn modifier() -> &'static [Step] {
    &[
        Key("type"),
        When("type", &["FLAG"], &[Key("modifier_flag")]),
        When(
            "type",
            &["ADD"],
            &[Key("amount"), Key("attribute"), Key("repair")],
        ),
        When("type", &["MULTIPLY"], &[Key("amount"), Key("attribute")]),
        When(
            "type",
            &["ENCHANTMENT_IMMUNITY"],
            &[Key("enchantment_type")],
        ),
        When(
            "type",
            &["ABILITY_EFFECT"],
            &[Key("ability_type"), Section("Effect", effect)],
        ),
        When(
            "type",
            &["RESIST_DAMAGE"],
            &[Key("amount"), Key("damage_type")],
        ),
        When(
            "type",
            &["PERIODIC_DAMAGE"],
            &[Key("damage_type"), Key("amount")],
        ),
        When("type", &["PERIODIC_HEAL"], &[Key("amount")]),
        When("type", &["REVERSE_ABILITY"], &[Key("ability_definition")]),
        When("type", &["RESOURCE_PRODUCTION"], &[Whole("Production")]),
    ]
}

/// The parts a thing of `category` reads after its `ids` and `category`,
/// or none for a category whose order isn't covered.
fn parts(category: &str) -> Option<&'static [&'static [Step]]> {
    let is = |names: &[&str]| names.iter().any(|n| n.eq_ignore_ascii_case(category));
    if is(&["THING", "TEAM"]) {
        Some(&[BASE])
    } else if is(&[
        "OBJECT",
        "PORTRAIT",
        "AREA",
        "METAGAME_TERRITORY",
        "RANDOM_OBJECT",
    ]) {
        Some(&[BASE, OBJECT])
    } else if is(&[
        "ACTOR",
        "UNIT",
        "BUILDING",
        "SETTLEMENT",
        "PROJECTILE",
        "ORGANIZATION",
        "KINGDOM",
        "START_LOC",
        "WALL",
        "PLACEHOLDER",
        "MARKER",
        "SPECIAL",
        "GROUP",
        "STRUCTURE",
        "TRAILER",
        "METAGAME_ACTOR",
        "RANDOM_ACTOR",
    ]) {
        Some(&[BASE, OBJECT, ACTOR])
    } else {
        None
    }
}

/// Where an item is: the indexes of the items holding it, from the top.
type Path = Vec<usize>;

/// The items of a thing `resolved` whole, in the order the game reads
/// them, or none if its category's order isn't covered.
fn read_order(resolved: &Block) -> Option<Vec<Path>> {
    let parts = parts(resolved.value("category")?)?;
    let mut out = Vec::new();
    let first = [Key("ids"), Key("category")];
    for steps in std::iter::once(&first[..]).chain(parts.iter().copied()) {
        walk(resolved, steps, &mut Vec::new(), &mut out);
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|p| seen.insert(p.clone()));
    Some(out)
}

/// The key of a field, or none for a section.
fn field(item: &Item) -> Option<&str> {
    match item {
        Item::Field(f) => Some(&f.key),
        Item::Block(_) => None,
    }
}

/// The kind of a section, or none for a field.
fn section(item: &Item) -> Option<&str> {
    match item {
        Item::Block(b) => b.kind(),
        Item::Field(_) => None,
    }
}

/// Adds the path of every item of `block` whose key `matches`.
fn each(block: &Block, at: &Path, matches: impl Fn(&Item) -> bool, out: &mut Vec<Path>) {
    for (i, item) in block.items.iter().enumerate() {
        if matches(item) {
            out.push([&at[..], &[i]].concat());
        }
    }
}

fn walk(block: &Block, steps: &[Step], at: &mut Path, out: &mut Vec<Path>) {
    for step in steps {
        match step {
            Key(name) => each(
                block,
                at,
                |i| field(i).is_some_and(|k| k.eq_ignore_ascii_case(name)),
                out,
            ),
            Prefix(prefix) => {
                let starts = |i: &Item| {
                    field(i)
                        .and_then(|k| k.get(..prefix.len()))
                        .is_some_and(|p| p.eq_ignore_ascii_case(prefix))
                };
                each(block, at, starts, out);
            }
            Whole(kind) => each(
                block,
                at,
                |i| section(i).is_some_and(|k| k.eq_ignore_ascii_case(kind)),
                out,
            ),
            Section(kind, inner) => {
                for (i, item) in block.items.iter().enumerate() {
                    if let Item::Block(b) = item
                        && b.kind().is_some_and(|k| k.eq_ignore_ascii_case(kind))
                    {
                        at.push(i);
                        walk(b, inner(), at, out);
                        at.pop();
                    }
                }
            }
            When(field, values, inner) => {
                let value = block.value(field).map(str::trim);
                if value.is_some_and(|v| values.iter().any(|w| w.eq_ignore_ascii_case(v))) {
                    walk(block, inner, at, out);
                }
            }
            IfHas(kind, then, otherwise) => {
                let has = block
                    .blocks()
                    .any(|b| b.kind().is_some_and(|k| k.eq_ignore_ascii_case(kind)));
                walk(block, if has { then } else { otherwise }, at, out);
            }
        }
    }
}

/// What a thing `resolved` whole keeps when refused for the value at
/// `line`: everything read before the first item in its read order at that
/// line, or holding what is, found again in what's kept, until what's kept
/// reads (`refused` says why something doesn't). Everything read, if no
/// item it reads is at that line. None if its category's order isn't covered.
pub(crate) fn kept(
    resolved: &Block,
    line: Option<usize>,
    refused: impl Fn(&Block) -> Option<tgi::Error>,
) -> Option<Block> {
    let order = read_order(resolved)?;
    let mut upto = order.len();
    let mut line = line;
    loop {
        let Some(at) = line.and_then(|l| {
            (order[..upto].iter()).position(|p| item(resolved, p).is_some_and(|i| holds(i, l)))
        }) else {
            return Some(only(resolved, &order[..upto], &mut Vec::new()));
        };
        upto = at;
        let kept = only(resolved, &order[..upto], &mut Vec::new());
        match refused(&kept) {
            Some(e) => line = e.line,
            None => return Some(kept),
        }
    }
}

fn item<'a>(block: &'a Block, path: &[usize]) -> Option<&'a Item> {
    let (first, rest) = path.split_first()?;
    let item = block.items.get(*first)?;
    match (rest.is_empty(), item) {
        (true, _) => Some(item),
        (false, Item::Block(b)) => self::item(b, rest),
        (false, Item::Field(_)) => None,
    }
}

/// Whether `item` is at `line`, or is a section holding something that is.
fn holds(item: &Item, line: usize) -> bool {
    match item {
        Item::Field(f) => f.line == line,
        Item::Block(b) => b.line == line || b.items.iter().any(|i| holds(i, line)),
    }
}

/// `block` with only the items `paths` name, whole, and the sections that
/// hold them, each with only those.
fn only(block: &Block, paths: &[Path], at: &mut Path) -> Block {
    let mut out = block.clone();
    out.items.clear();
    for (i, item) in block.items.iter().enumerate() {
        at.push(i);
        if paths.iter().any(|p| p == at) {
            out.items.push(item.clone());
        } else if let Item::Block(b) = item
            && paths.iter().any(|p| p.starts_with(at))
        {
            out.items.push(Item::Block(only(b, paths, at)));
        }
        at.pop();
    }
    out
}

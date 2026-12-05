//! The kinds of event, condition and effect triggers carry out, read
//! once from the names the map gives them.

use tgmap::triggers::{Element, Trigger};

/// Declares an enum of element kinds with the name each is read from.
macro_rules! named {
    ($(#[$meta:meta])* $ty:ident { $($variant:ident = $name:literal),* $(,)? }) => {
        $(#[$meta])*
        // Named as the map names them, some of which repeat the kind.
        #[allow(clippy::enum_variant_names)]
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum $ty {
            $($variant),*
        }

        impl $ty {
            /// The kind the map names `name`, if it's one carried out.
            pub(crate) fn parse(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(Self::$variant),)*
                    _ => None,
                }
            }
        }
    };
}

named! {
    /// An event: something happening that a trigger hears of.
    Event {
        ActorCapturedByKingdom = "actor_captured_by_kingdom",
        ActorDestroysActor = "actor_destroys_actor",
        ActorEntersArea = "actor_enters_area",
        CutsceneComplete = "cutscene_complete",
        EventScriptHeard = "event_script_heard",
        KingdomBeginsConstructionOnActor = "kingdom_begins_construction_on_actor",
        KingdomFinishesConstructionOnActor = "kingdom_finishes_construction_on_actor",
        KingdomRecruitsActor = "kingdom_recruits_actor",
    }
}

named! {
    /// A condition: something a trigger tests holds before it runs.
    Condition {
        ActivationTime = "activation_time",
        ActorComparisonLife = "actor_comparison_life",
        ActorComparisonMorale = "actor_comparison_morale",
        ActorDataSelectedByKingdom = "actor_data_selected_by_kingdom",
        ActorDoesNotHaveState = "actor_does_not_have_state",
        ActorExploredToKingdom = "actor_explored_to_kingdom",
        ActorHasState = "actor_has_state",
        ActorInsideArea = "actor_inside_area",
        ActorIsDead = "actor_is_dead",
        ActorIsTypeActorData = "actor_is_type_actor_data",
        ActorOwnedByKingdom = "actor_owned_by_kingdom",
        ActorSelectedByKingdom = "actor_selected_by_kingdom",
        ActorVisibleToKingdom = "actor_visible_to_kingdom",
        DifficultyCompareDifficulty = "difficulty_compare_difficulty",
        KingdomDefaultLose = "kingdom_default_lose",
        KingdomHasCompareValuePrimaryResource = "kingdom_has_compare_value_primary_resource",
        KingdomHasNoSettlements = "kingdom_has_no_settlements",
        KingdomHasTechnology = "kingdom_has_technology",
        ObjectiveFailed = "objective_failed",
        ObjectiveSucceeded = "objective_succeeded",
        True = "true",
        ValueCompareValue = "value_compare_value",
    }
}

named! {
    /// An effect: something a trigger does when it runs.
    Effect {
        AbilityUsedByKingdomFromLocationAtLocation = "ability_used_by_kingdom_from_location_at_location",
        ActorCreateNamed = "actor_create_named",
        ActorCreateTransportedNamed = "actor_create_transported_named",
        ActorGainsExperience = "actor_gains_experience",
        ActorGainsTechnology = "actor_gains_technology",
        ActorLosesTechnology = "actor_loses_technology",
        ActorModifyMorale = "actor_modify_morale",
        ActorMovesToLocation = "actor_moves_to_location",
        ActorPerformsAnimation = "actor_performs_animation",
        ActorPerformsCommandAtLocation = "actor_performs_command_at_location",
        ActorPerformsCommandOnActor = "actor_performs_command_on_actor",
        ActorSetExperienceMax = "actor_set_experience_max",
        ActorTransferControlToKingdom = "actor_transfer_control_to_kingdom",
        ActorsLock = "actors_lock",
        ActorsUnlock = "actors_unlock",
        BuildingCreateNamed = "building_create_named",
        CameraPansToCameraOverTime = "camera_pans_to_camera_over_time",
        CameraPansToCameraOverTimeInRealtime = "camera_pans_to_camera_over_time_in_realtime",
        CameraReturnsToDefaultOverTime = "camera_returns_to_default_over_time",
        ChangeWeather = "change_weather",
        DecrVariable = "decr_variable",
        DisplayBannerTextFade = "display_banner_text_fade",
        EffectUiScriptListen = "effect_ui_script_listen",
        FlashActor = "flash_actor",
        FlashUiButton = "flash_ui_button",
        GameSpeedSet = "game_speed_set",
        GameCounterHide = "game_counter_hide",
        GameCounterShow = "game_counter_show",
        GlobalAdjustSunDimmer = "global_adjust_sun_dimmer",
        GlobalSetSunColors = "global_set_sun_colors",
        GlobalToggleCutsceneMode = "global_toggle_cutscene_mode",
        GlobalToggleLetterbox = "global_toggle_letterbox",
        GlobalToggleScreenfade = "global_toggle_screenfade",
        IncrVariable = "incr_variable",
        KingdomActorsInAreaMoveToLocation = "kingdom_actors_in_area_move_to_location",
        KingdomDisplayMessage = "kingdom_display_message",
        KingdomEnableDefaultVictoryCondition = "kingdom_enable_default_victory_condition",
        KingdomGainsHero = "kingdom_gains_hero",
        KingdomGainsObjective = "kingdom_gains_objective",
        KingdomGainsTechnology = "kingdom_gains_technology",
        KingdomGainsValuePrimaryResource = "kingdom_gains_value_primary_resource",
        KingdomLosesHero = "kingdom_loses_hero",
        KingdomLosesObjective = "kingdom_loses_objective",
        KingdomLosesTechnology = "kingdom_loses_technology",
        KingdomMissionLost = "kingdom_mission_lost",
        KingdomMissionWon = "kingdom_mission_won",
        ObjectDestroyed = "object_destroyed",
        ObjectRemoved = "object_removed",
        ObjectiveCompleteForKingdom = "objective_complete_for_kingdom",
        ObjectiveFailedForKingdom = "objective_failed_for_kingdom",
        ObjectiveIncompleteForKingdom = "objective_incomplete_for_kingdom",
        OrganizationCreateNamed = "organization_create_named",
        PlayCutscene = "play_cutscene",
        PlaySound = "play_sound",
        PlaySoundAtLocation = "play_sound_at_location",
        PlaySpeech = "play_speech",
        SaiDisabledForActor = "sai_disabled_for_actor",
        SaiDisabledForKingdom = "sai_disabled_for_kingdom",
        SaiEnabledForActor = "sai_enabled_for_actor",
        SaiEnabledForKingdom = "sai_enabled_for_kingdom",
        SetVariable = "set_variable",
        TeamCommandFlareOnActor = "team_command_flare_on_actor",
        TeamCommandFlareOnPosition = "team_command_flare_on_position",
        TriggerActive = "trigger_active",
        TriggerDeactive = "trigger_deactive",
        UnitCreateNamed = "unit_create_named",
        VfxAtLocation = "vfx_at_location",
        VfxAtLocationWithRotation = "vfx_at_location_with_rotation",
    }
}

/// The kinds of a trigger's events, conditions and effects, in its order:
/// none for one not carried out.
#[derive(Debug, Clone, Default)]
pub(crate) struct Kinds {
    pub(crate) events: Vec<Option<Event>>,
    pub(crate) conditions: Vec<Option<Condition>>,
    pub(crate) effects: Vec<Option<Effect>>,
}

impl Kinds {
    pub(crate) fn of(trigger: &Trigger) -> Kinds {
        Kinds {
            events: read(trigger, &trigger.events, Event::parse),
            conditions: read(trigger, &trigger.conditions, Condition::parse),
            effects: read(trigger, &trigger.effects, Effect::parse),
        }
    }
}

/// The kind of each of `elements` of `trigger`, as `parse` reads it.
fn read<K>(
    trigger: &Trigger,
    elements: &[Element],
    parse: fn(&str) -> Option<K>,
) -> Vec<Option<K>> {
    let kind = |e: &Element| {
        let kind = parse(&e.name);
        if kind.is_none() {
            log::debug!("trigger {}: {} isn't carried out", trigger.name, e.name);
        }
        kind
    };
    elements.iter().map(kind).collect()
}

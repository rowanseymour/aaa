//! The weathers a map can have falling, and the wind that blows them: see
//! the effects spec's Weather topic.

use std::collections::HashMap;
use std::sync::Arc;

use crate::{GameData, Id, defs, scoped};

/// A weather, as `Templates/template_weather.tgi` describes its fields.
#[derive(Debug, Clone, PartialEq)]
pub struct Weather {
    /// The archive path of the model each copy falling is.
    pub model: String,
    pub density: f32,
    pub fall_height: f32,
    /// In degrees.
    pub fall_angle_range: f32,
    pub fall_speed: f32,
    /// How much of the wind it takes, as a fraction.
    pub wind: f32,
}

/// The drift of a biome's cloud shadows, as its `[CloudInfo]` gives it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Wind {
    /// The way it blows, each axis already divided by the clouds' scale.
    pub direction: [f32; 2],
    /// Its slowest and fastest.
    pub speeds: [f32; 2],
    /// The most its speed changes in a second.
    pub change: f32,
}

impl Wind {
    fn of(c: &defs::CloudInfo) -> Wind {
        let [x, y] = c.cloud_movement_direction.unwrap_or([0.0; 2]);
        let length = (x * x + y * y).sqrt();
        let [x, y] = match length > 0.0 {
            true => [x / length, y / length],
            false => [1.0, 0.0],
        };
        let [sx, sy] = c.cloud_scale.unwrap_or([1.0; 2]);
        let over = |v: f32, s: f32| if s != 0.0 { v / s } else { 0.0 };
        let max = c.cloud_max_velocity.unwrap_or(0.0);
        Wind {
            direction: [over(x, sx), over(y, sy)],
            speeds: [c.cloud_min_velocity.unwrap_or(max).min(max), max],
            change: c.cloud_max_delta_velocity_per_sec.unwrap_or(0.0).max(0.0),
        }
    }
}

impl GameData {
    /// Every weather, by id.
    pub fn weathers(&self) -> Arc<HashMap<Id, Weather>> {
        self.kept("weathers", || {
            let files =
                self.parse_tgis(|n| n.starts_with("weather/") || n.starts_with("templates/"));
            weathers(&scoped(&files))
        })
    }

    /// The wind of `biome`; none for a biome with no clouds.
    pub fn wind(&self, biome: &str) -> Wind {
        let files = self.parse_tgis(|n| n.starts_with("terrain/") || n.starts_with("templates/"));
        (scoped(&files).iter())
            .flat_map(|f| f.read::<defs::Biome>("Biome"))
            .find(|b| {
                b.ids
                    .as_ref()
                    .is_some_and(|id| id.as_str().eq_ignore_ascii_case(biome))
            })
            .and_then(|b| b.cloud_info.as_ref().map(Wind::of))
            .unwrap_or_default()
    }
}

fn weathers(files: &[crate::Scoped]) -> HashMap<Id, Weather> {
    let mut out = HashMap::new();
    for scope in files {
        let dir = scope.file.rsplit_once('/').map_or("", |(d, _)| d);
        for w in scope.read::<defs::Weather>("Weather") {
            let (Some(id), Some(resource)) = (w.ids, w.resource) else {
                continue;
            };
            let weather = Weather {
                model: format!("{dir}/{}", resource.trim_start_matches('/')),
                density: w.density.unwrap_or(0.0).max(0.0),
                fall_height: w.fall_height.unwrap_or(0.0),
                fall_angle_range: w.fall_angle_range.unwrap_or(0.0),
                fall_speed: w.fall_speed.unwrap_or(0.0),
                wind: w.wind_affect_percentage.unwrap_or(0.0) / 100.0,
            };
            out.entry(id).or_insert(weather);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_weather_reads_its_model_from_its_own_folder() {
        let parsed = Arc::new(tgi::parse(
            "[template Weather]\n{\n\tstring IDS\n\tstring resource\n\tfixed density\n\
             \tfixed fall_height\n\tfixed fall_angle_range\n\tfixed fall_speed\n\
             \tfixed wind_affect_percentage\n}\n\
             [Weather template=Weather]\n{\n\tids = rain_heavy\n\tresource = rain/RainHeavy.nif\n\
             \tdensity = 2\n\tfall_height = 30\n\tfall_angle_range = 5\n\tfall_speed = 40\n\
             \twind_affect_percentage = 100\n}\n",
        ));
        let files = [("weather/rain.tgi".to_string(), parsed)];
        let read = weathers(&scoped(&files));
        let rain = &read[&Id::from("RAIN_HEAVY")];
        assert_eq!(rain.model, "weather/rain/RainHeavy.nif");
        assert_eq!(
            (rain.density, rain.fall_height, rain.fall_speed),
            (2.0, 30.0, 40.0)
        );
        assert_eq!((rain.fall_angle_range, rain.wind), (5.0, 1.0));
    }

    #[test]
    fn the_wind_is_the_clouds_drift_over_their_scale() {
        let parsed = tgi::parse(
            "[template CloudInfo]\n{\n\tpoint2 cloud_scale = 50.0, 50.0\n\
             \tpoint2 cloud_movement_direction = -1, -0.5\n\tfloat cloud_min_velocity = 0.5\n\
             \tfloat cloud_max_velocity = 0.5\n\tfloat cloud_max_delta_velocity_per_sec = 0.0\n}\n\
             [template Biome]\n{\n\tstring IDS\n\t[CloudInfo template=CloudInfo]\n}\n\
             [Biome template=Biome]\n{\n\tIDS = desert\n\t[CloudInfo]\n\t{\n\
             \t\tcloud_scale = 128.0, 128.0\n\t\tcloud_movement_direction = 1, 0.5\n\
             \t\tcloud_max_delta_velocity_per_sec = 0.02\n\t\tcloud_min_velocity = 0.3\n\
             \t\tcloud_max_velocity = 0.6\n\t}\n}\n",
        );
        let templates = tgi::Templates::new([&parsed.root]);
        let biome: defs::Biome = templates
            .deserialize(parsed.root.blocks_of("Biome").next().unwrap())
            .unwrap();
        let wind = Wind::of(biome.cloud_info.as_ref().unwrap());
        let long = 1.25f32.sqrt();
        assert!((wind.direction[0] - 1.0 / long / 128.0).abs() < 1e-6);
        assert!((wind.direction[1] - 0.5 / long / 128.0).abs() < 1e-6);
        assert_eq!((wind.speeds, wind.change), ([0.3, 0.6], 0.02));
        let still = defs::CloudInfo {
            cloud_scale: Some([1.0; 2]),
            cloud_movement_direction: Some([0.0; 2]),
            cloud_min_velocity: None,
            cloud_max_velocity: Some(1.0),
            cloud_max_delta_velocity_per_sec: None,
        };
        assert_eq!(
            Wind::of(&still).direction,
            [1.0, 0.0],
            "none counts as along x"
        );
    }
}

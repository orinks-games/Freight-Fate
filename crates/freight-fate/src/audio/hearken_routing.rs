//! Physical sound sources and the buses that follow the listener.
use super::*;

/// The bus a non-traffic loop rides: radio, turbo spool, and exterior
/// weather, road, and traffic beds carry their own cab-glass inserts.
pub(in crate::audio) fn loop_bus(channel: u32) -> Bus {
    if matches!(
        channel,
        CH_ALERT | crate::audio::CH_LANE_GUIDE | crate::audio::CH_EDGE
    ) {
        crate::audio::hearken_powertrain::DRIVER_BUS
    } else if channel == crate::audio::CH_HORN {
        crate::audio::hearken_powertrain::HORN_BUS
    } else if channel == crate::audio::CH_JAKE {
        crate::audio::hearken_powertrain::JAKE_BUS
    } else if matches!(
        channel,
        crate::audio::CH_REEFER
            | crate::audio::CH_REEFER_COMPRESSOR
            | crate::audio::CH_REEFER_ENGAGE
            | crate::audio::CH_APU
            | crate::audio::CH_APU_TRANSITION
            | crate::audio::CH_DIFF
            | crate::audio::CH_SURGE
    ) {
        crate::audio::hearken_powertrain::REAR_BUS
    } else if matches!(
        channel,
        crate::audio::CH_CAB_FAN | crate::audio::CH_CAB_WINDOW | CH_RAIN_GLASS
    ) {
        crate::audio::hearken_powertrain::INTERIOR_BUS
    } else if channel == CH_RADIO_FX {
        RADIO_BUS
    } else if channel == crate::audio::CH_TURBO {
        SPOOL_BUS
    } else if channel == crate::audio::CH_CAB_WIND {
        CAB_RUSH_BUS
    } else if matches!(channel, crate::audio::CH_AIR | crate::audio::CH_BRAKE) {
        AIR_DETAIL_BUS
    } else if matches!(
        channel,
        CH_ROAD
            | CH_TREAD_HUM
            | crate::audio::CH_SLIPSTREAM
            | CH_TIRE_SPRAY
            | CH_TIRE_MATERIAL
            | CH_ROAD_SONG
            | CH_BRIDGE_DECK
            | CH_TRAFFIC_BED
            | CH_WEATHER
            | CH_WEATHER_B
    ) {
        EXTERIOR_BUS
    } else {
        bus_of(loop_category(channel))
    }
}

/// Exterior location beds follow the glass only while played inside the cab.
pub(super) fn cab_location_bed(channel: u32, key: &str) -> bool {
    match channel {
        crate::audio::CH_AMBIENT => matches!(
            key,
            "ambient/truck_stop"
                | "ambient/warehouse"
                | "poi/rest_stop_night"
                | "poi/weigh_station_lane"
                | "poi/facility_gate"
        ),
        crate::audio::CH_SCALE => key == "poi/weigh_station_lane",
        _ => false,
    }
}

/// Held reference samples keep the alert watchdog and use the live cue's mix and bus.
pub(super) fn loop_mix_channel(channel: u32, key: &str) -> u32 {
    if channel != CH_ALERT {
        return channel;
    }
    match key {
        "vehicle/road" => CH_ROAD,
        "vehicle/tread_hum" => CH_TREAD_HUM,
        "vehicle/slipstream" => crate::audio::CH_SLIPSTREAM,
        "vehicle/tire_spray" => CH_TIRE_SPRAY,
        "vehicle/concrete_roll" | "vehicle/grooved_roll" | "vehicle/gravel_roll" => {
            CH_TIRE_MATERIAL
        }
        ff_core::sim::turbo::TURBO_SPOOL_KEY => crate::audio::CH_TURBO,
        key if key.starts_with("cab/rain_glass_") => CH_RAIN_GLASS,
        key if key.starts_with("weather/") => CH_WEATHER,
        _ => channel,
    }
}

// Keep navigation and dashboard signals out of the exterior scene. Menu
// navigation, listening previews and physical incidents have their own paths.
fn driver_only(key: &str) -> bool {
    key.starts_with("guide/")
        || key.starts_with("cab/switch_")
        || key.starts_with("controls/")
        || (key.starts_with("events/") && key != "events/police_siren")
        || key.starts_with("vehicle/lane_")
        || key.starts_with("vehicle/edge_")
        || key.starts_with("vehicle/turn_signal")
        || key.starts_with("vehicle/bar_")
        || key.starts_with("vehicle/curve_")
        || ff_core::models::freight_handling::is_freight_handling_cue(key)
        || matches!(
            key,
            "vehicle/signal_tone"
                | "vehicle/overspeed_chime"
                | "vehicle/low_air_buzzer"
                | "vehicle/brake_set"
                | "vehicle/brake_release"
                | "cab/splitter_click"
        )
}

/// Radio, turbo releases, and exterior weather, road-surface, and traffic cues
/// carry their own filters on dedicated buses.
pub(in crate::audio) fn one_shot_bus(key: &str, category: Category) -> Bus {
    if output::is_listening_preview(key) {
        Bus::EFFECTS
    } else if key == "vehicle/horn" || key.starts_with("vehicle/horn_") {
        crate::audio::hearken_powertrain::HORN_BUS
    } else if driver_only(key) {
        crate::audio::hearken_powertrain::DRIVER_BUS
    } else if key.starts_with("vehicle/reefer_") || key.starts_with("vehicle/apu_") {
        crate::audio::hearken_powertrain::REAR_BUS
    } else if key.starts_with("cab/wiper_")
        || key.starts_with("cab/window_")
        || key == "cab/ac_clutch"
    {
        crate::audio::hearken_powertrain::INTERIOR_BUS
    } else if key.starts_with("radio/") {
        RADIO_BUS
    } else if key == ff_core::sim::turbo::TURBO_BLOWOFF_KEY {
        RELEASE_BUS
    } else if matches!(
        key,
        "vehicle/air_dryer_purge_cab" | "vehicle/air_dryer_purge" | "vehicle/brake_air"
    ) {
        AIR_DETAIL_BUS
    } else if matches!(
        key.strip_prefix("vehicle/shift_cab_").map(str::as_bytes),
        Some([b'0', b'1'..=b'8'])
    ) {
        AUTO_SHIFT_BUS
    } else if key.starts_with("traffic/") {
        TRAFFIC_PASS_BUS
    } else if key.starts_with("weather/") || category == Category::Road {
        EXTERIOR_BUS
    } else {
        bus_of(category)
    }
}

/// The bus a category rides. Player levels are computed before the pool;
/// only selected world buses also carry viewpoint balance.
pub(in crate::audio) fn bus_of(category: Category) -> Bus {
    match category {
        Category::Engine => Bus("engine"),
        Category::Weather => Bus("weather"),
        Category::Outside => Bus("outside"),
        Category::RoadNoise => Bus("road_noise"),
        Category::Road => Bus("road"),
        Category::Ui => Bus::UI,
        Category::Siren => Bus("siren"),
        Category::Sfx => Bus::EFFECTS,
    }
}

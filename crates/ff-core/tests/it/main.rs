//! Every integration test in this crate, in ONE binary.
//!
//! Cargo links and runs a separate binary for each `tests/*.rs`, and runs
//! those binaries one after another. Collapsing them here means one link
//! and one process, with the tests running as parallel threads inside it.
//! Files live in `tests/it/`, which cargo does not auto-discover, so this
//! file is the only target and the `mod` lines below are what includes
//! them. A new test file needs a line here.
//!
//! TWO FILES ARE DELIBERATELY NOT HERE. data_baked and data_map_correction
//! each point the whole process at a different baked data root through
//! FREIGHT_FATE_DATA_ROOT, and the loader caches what it finds, so in one
//! process whichever ran first decided what the other one saw. They keep a
//! binary each, which is what process-global state costs.

mod alaska_highway_runs;
mod data_support;
mod sim_named_bridges;
mod sim_northern_clocks;
mod sim_stray_posting;
mod sim_support;
mod sim_town_pass;
mod sim_town_pass_baseline;
mod sim_town_runs_inventory;

mod canadian_border_share;
mod canadian_start;
mod carrier_slice3;
mod carrier_spread;
mod data_alabama_mississippi_south_carolina;
mod data_appalachia_mid_south;
mod data_border_yards;
mod data_canada;
mod data_city_keys;
mod data_counties;
mod data_curve_management;
mod data_domestic_routes;
mod data_exit_signs;
mod data_exit_ways;
mod data_facility_approaches;
mod data_facility_endpoints;
mod data_false_bends;
mod data_florida_georgia;
mod data_gameplay_layer_meta;
mod data_great_lakes;
mod data_interchanges;
mod data_lane_data;
mod data_leg_road_agreement;
mod data_limit_artifacts;
mod data_local_approaches;
mod data_local_geometry;
mod data_low_clearances;
mod data_mountain_northwest;
mod data_nj_truck_routes;
mod data_northeast;
mod data_olympic_peninsula;
mod data_pavement;
mod data_place_names;
mod data_rail;
mod data_rail_batches;
mod data_regions;
mod data_route_doubling_back;
mod data_service_plazas;
mod data_south_central;
mod data_south_jersey;
mod data_southwest_california;
mod data_stop_access;
mod data_stop_bounds;
mod data_stop_exits;
mod data_street_chain;
mod data_street_turns;
mod data_surface_streets;
mod data_texas_louisiana;
mod data_upper_midwest;
mod data_village_sides;
mod data_water_crossings;
mod data_world;
mod data_world_overlay;
mod economy;
mod models_country_words;
mod models_posted_route;
mod profile_integrity_export;
mod radio_canada;
mod radio_clip_durations;
mod sim_bends_hold_their_advisory;
mod sim_billboard_facing;
mod sim_billboard_law;
mod sim_billboard_placement;
mod sim_border_destination_exit;
mod sim_chain_law;
mod sim_congestion;
mod sim_destination_arrival;
mod sim_enforcement_presence;
mod sim_enforcement_vocabulary;
mod sim_exit_decompression;
mod sim_facility_approaches;
mod sim_hazard_retired;
mod sim_interchanges;
mod sim_lane_straighten;
mod sim_limit_baseline;
mod sim_limit_lookahead;
mod sim_live_road_reports;
mod sim_maxspeed;
mod sim_multilane_speech;
mod sim_passed_city;
mod sim_province_limits;
mod sim_real_construction_zones;
mod sim_river_crossings;
mod sim_route_restrictions;
mod sim_scale_check_in_guidance;
mod sim_speech_clocks;
mod sim_steer_build;
mod sim_street_detail;
mod sim_three_digit_directions;
mod sim_through_town;
mod sim_town_limits;
mod sim_traffic_bubble;
mod sim_traffic_manager;
mod sim_trains;
mod sim_trains_activation;
mod sim_trains_signal_place;
mod sim_trip_cues;
mod sim_trip_properties;
mod sim_trip_resume;
mod sim_troopers;
mod sim_vehicle_access;
mod sim_weather_service;
mod sim_weigh_station_transponder;
mod sim_work_zone_exits_stay_open;
mod sim_work_zone_merge;

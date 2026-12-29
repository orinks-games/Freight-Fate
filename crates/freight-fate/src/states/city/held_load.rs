//! The load a driver was told to sleep for.
//!
//! The board's hours warning says "Enter again accepts anyway, or sleep
//! first". A 10-hour sleep usually crosses midnight, a new market day
//! rebuilds the board, and the load the driver picked used to vanish with
//! the old one. The warned load is remembered beside the cached board and
//! carried onto the next board built in the same city, once.

use serde_json::{Map, Value};

use ff_core::data::world::World;
use ff_core::models::jobs::tour::PlannedTourState;
use ff_core::models::jobs::{job_from_payload, job_payload, normalize_job_cities, plan_hos, Job};
use ff_core::models::profile::Profile;

use crate::states::city_pickup::job_origin_exists;

use super::farthest_slot;

/// Cache field: `{"city": ..., "job": payload}` for the load awaiting a rest.
const HELD: &str = "held_for_rest";
/// Cache field: the board index the held load landed at after a rebuild.
const HELD_INDEX: &str = "held_index";

/// Changing qualifications or equipment invalidates generated offers, but
/// does not decline a booked second leg or the load held for a rest.
pub(crate) fn refresh_offers(p: &mut Profile) {
    if let Some(Value::Object(mut cache)) = p.dispatch_board_cache.take() {
        cache.retain(|key, _| key == TOUR || key == HELD);
        if !cache.is_empty() {
            p.dispatch_board_cache = Some(Value::Object(cache));
        }
    }
}

/// Remember `job` as the load the driver was warned off for hours, so the
/// board rebuilt after their rest still offers it.
pub(crate) fn hold_for_rest(p: &mut Profile, job: &Job) {
    let mut held = Map::new();
    held.insert("city".into(), Value::from(p.current_city.clone()));
    held.insert("job".into(), Value::Object(job_payload(job)));
    let cache = p
        .dispatch_board_cache
        .get_or_insert_with(|| Value::Object(Map::new()));
    if let Some(cache) = cache.as_object_mut() {
        cache.insert(HELD.into(), Value::Object(held));
    }
}

/// The held load, if it was held on this city's board and its pickup still
/// exists in the world.
pub(crate) fn held_load(p: &Profile, world: &World) -> Option<Job> {
    let held = p
        .dispatch_board_cache
        .as_ref()?
        .as_object()?
        .get(HELD)?
        .as_object()?;
    let city = held.get("city")?.as_str()?;
    if world.resolve_city_key(city) != world.resolve_city_key(&p.current_city) {
        return None;
    }
    let mut job = job_from_payload(held.get("job")?.as_object()?)?;
    normalize_job_cities(&mut job, world);
    if !job_origin_exists(&job, world) {
        return None;
    }
    // The offer was written on the tired clock. Its deadline stays (it only
    // errs generous), but the line about a forced rest is re-judged on the
    // hours the driver has now, the way the board judged it when posted.
    if job.deadline_covers_rest {
        let route = job.posted_route(world);
        let plan = plan_hos(job.distance_mi, route.as_ref(), Some(world), Some(&p.hos));
        job.deadline_covers_rest =
            plan.sleeps > plan_hos(job.distance_mi, route.as_ref(), Some(world), None).sleeps;
        job.deadline_rest_canadian = job.deadline_covers_rest && plan.eight_hour_nights();
    }
    Some(job)
}

/// Put the held load on a freshly built board and record where it landed
/// in the new cache. It takes the row of the farthest load from this city,
/// as a relayed load does, so the board keeps the size the driver's level
/// and standing earn. A relayed load (from another city) and the playtest
/// lever's forced load (`keep`) keep their rows.
pub(crate) fn carry_onto_board(
    fresh: &mut Vec<Job>,
    held: Job,
    cache: &mut Map<String, Value>,
    keep: impl Fn(&Job) -> bool,
) {
    let payload = Value::Object(job_payload(&held));
    let same = |job: &Job| Value::Object(job_payload(job)) == payload;
    if !fresh.iter().any(same) {
        let origin = held.origin.clone();
        match farthest_slot(fresh, |job| {
            job.origin == origin && job.tour_leg_number != 2 && !keep(job)
        }) {
            Some(slot) => fresh[slot] = held,
            None => fresh.push(held),
        }
    }
    if let Some(index) = fresh.iter().position(same) {
        cache.insert(HELD_INDEX.into(), Value::from(index as i64));
    }
}

/// Board index of the load carried over from before the driver's rest.
pub(crate) fn held_index(p: &Profile) -> Option<usize> {
    let index = p
        .dispatch_board_cache
        .as_ref()?
        .as_object()?
        .get(HELD_INDEX)?
        .as_i64()?;
    usize::try_from(index).ok()
}

/// Cache field: `{"city": ..., "job": payload}` for the planned tour's second leg.
const TOUR: &str = ff_core::models::jobs::tour::TOUR_SECOND_LEG_KEY;
/// Cache field: the board index the planned tour's second leg landed at.
const TOUR_INDEX: &str = "tour_index";

/// Stage the follow-on leg of a planned two-load tour for the destination's board.
pub(crate) fn stage_tour_continuation(p: &mut Profile, world: &World, next_job: &Job) {
    let mut staged = next_job.clone();
    normalize_job_cities(&mut staged, world);
    PlannedTourState::SecondLegWaiting.write_job(&mut staged);
    let mut entry = Map::new();
    entry.insert(
        "city".into(),
        Value::from(world.resolve_city_key(&p.current_city)),
    );
    entry.insert("job".into(), Value::Object(job_payload(&staged)));
    let cache = p
        .dispatch_board_cache
        .get_or_insert_with(|| Value::Object(Map::new()));
    if let Some(cache) = cache.as_object_mut() {
        cache.insert(TOUR.into(), Value::Object(entry));
    }
}

/// Remove any staged second leg (e.g. when abandoning or replacing a tour).
pub(crate) fn clear_tour_continuation(p: &mut Profile) {
    if let Some(cache) = p
        .dispatch_board_cache
        .as_mut()
        .and_then(Value::as_object_mut)
    {
        cache.remove(TOUR);
        cache.remove(TOUR_INDEX);
    }
}

/// The staged follow-on leg of a planned tour, if it ships from the parked city
/// and its pickup still exists in the world.
pub(crate) fn tour_load(p: &Profile, world: &World) -> Option<Job> {
    let entry = p
        .dispatch_board_cache
        .as_ref()?
        .as_object()?
        .get(TOUR)?
        .as_object()?;
    let city = entry.get("city")?.as_str()?;
    let here = world.resolve_city_key(&p.current_city);
    if world.resolve_city_key(city) != here {
        return None;
    }
    let mut job = job_from_payload(entry.get("job")?.as_object()?)?;
    normalize_job_cities(&mut job, world);
    PlannedTourState::SecondLegWaiting.write_job(&mut job);
    if job.origin != here || !job_origin_exists(&job, world) {
        return None;
    }
    Some(job)
}

/// Place a staged tour leg onto the freshly built destination board and record
/// both its slot and the preserved `tour_second_leg` entry in `cache`.
pub(crate) fn carry_tour_onto_board(
    fresh: &mut Vec<Job>,
    mut tour_job: Job,
    cache: &mut Map<String, Value>,
    keep: impl Fn(&Job) -> bool,
) {
    PlannedTourState::SecondLegWaiting.write_job(&mut tour_job);
    let payload = Value::Object(job_payload(&tour_job));
    let same = |job: &Job| Value::Object(job_payload(job)) == payload;
    let origin = tour_job.origin.clone();
    if !fresh.iter().any(same) {
        match farthest_slot(fresh, |job| job.origin == origin && !keep(job)) {
            Some(slot) => fresh[slot] = tour_job,
            None => fresh.push(tour_job),
        }
    }
    if let Some(index) = fresh.iter().position(same) {
        cache.insert(TOUR_INDEX.into(), Value::from(index as i64));
        let mut entry = Map::new();
        entry.insert("city".into(), Value::from(origin));
        entry.insert("job".into(), payload);
        cache.insert(TOUR.into(), Value::Object(entry));
    }
}

/// Board index of the planned tour continuation leg, when present.
pub(crate) fn tour_index(p: &Profile) -> Option<usize> {
    let index = p
        .dispatch_board_cache
        .as_ref()?
        .as_object()?
        .get(TOUR_INDEX)?
        .as_i64()?;
    usize::try_from(index).ok()
}

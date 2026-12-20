//! Structured 40-level career ladders: the owner-operator arc and the
//! parallel company/fleet arc (port of `freight_fate/models/career_ladder.py`).

use serde::Serialize;

use crate::models::country_words::CountryWords;

pub const STARTER_CARRIER_NAME: &str = "Northstar Freight Lines";
pub const MAX_CAREER_LEVEL: i64 = 40;

/// One rung of the ladder. A static catalogue entry, so it serialises but is
/// never read back from a save.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CareerRank {
    pub level: i64,
    pub title: &'static str,
    pub stage: &'static str,
    pub unlock: &'static str,
    pub status: &'static str,
}

const fn rank(
    level: i64,
    title: &'static str,
    stage: &'static str,
    unlock: &'static str,
    status: &'static str,
) -> CareerRank {
    CareerRank {
        level,
        title,
        stage,
        unlock,
        status,
    }
}

pub const CAREER_RANKS: [CareerRank; 40] = [
    rank(
        1,
        "Yard Trainee",
        "Company driver",
        "Starter company tractor and short regional dispatches.",
        "Learning company procedures with carrier-paid equipment.",
    ),
    rank(
        2,
        "New Hire Company Driver",
        "Company driver",
        "Refrigerated and flatbed securement certificates from carrier training.",
        "Running short freight with company dispatch and company equipment.",
    ),
    rank(
        3,
        "Solo Company Driver",
        "Company driver",
        "Heavy-haul freight certificate.",
        "Trusted for solo regional work and heavier freight.",
    ),
    rank(
        4,
        "Regional Company Driver",
        "Company driver",
        "High-value freight certificate, and dispatch moves you up to the \
         regional fleet: a few newer spare tractors, with the one that suits \
         each load assigned to you.",
        "Working broader lanes while the carrier still owns the business risk.",
    ),
    rank(
        5,
        "Regional Regular",
        "Company driver",
        "One extra assigned-load decline per promotion, and broader regional lane variety.",
        "A dependable company driver, still on assigned carrier equipment.",
    ),
    rank(
        6,
        "Experienced Company Driver",
        "Company driver",
        "The dispatch board now shows six offers per visit.",
        "Building miles, reputation, and savings on carrier equipment.",
    ),
    rank(
        7,
        "Long-Haul Company Driver",
        "Company driver",
        "Long-haul dispatch becomes routine, with haul-length limits still growing every level.",
        "Trusted for longer routes with company tractor and trailer support.",
    ),
    rank(
        8,
        "Heavy Freight Driver",
        "Company driver",
        "Dispatch now lets you choose your own loads from the board, \
         with more machinery, construction, and bulk opportunities. The \
         doubles endorsement course opens under Licenses and training.",
        "Trusted with heavier freight while the carrier covers operating costs.",
    ),
    rank(
        9,
        "High-Value Company Driver",
        "Company driver",
        "Dispatch assigns you one long-haul sleeper tractor that you drive on \
         every load, with priority access to fragile and high-value lanes.",
        "Dispatch trusts the driver with higher-consequence freight.",
    ),
    rank(
        10,
        "Lead Company Driver",
        "Company driver",
        "Senior company-driver status, the dispatch board grows to seven \
         offers per visit, and the hazmat endorsement course opens under \
         Licenses and training.",
        "A veteran company driver, still protected from tractor operating costs.",
    ),
    rank(
        11,
        "Specialized Company Driver",
        "Senior company driver",
        "Specialized freight now appears more often on your board.",
        "Credentials and careful service matter more to dispatch.",
    ),
    rank(
        12,
        "Premium Lane Driver",
        "Senior company driver",
        "The board grows to eight offers and favors premium long-haul lanes.",
        "Trusted for premium company freight without personal equipment risk.",
    ),
    rank(
        13,
        "Carrier Mentor Driver",
        "Senior company driver",
        "Dispatch upgrades your assigned tractor to a premium fleet unit.",
        "A senior company driver with reliable service history.",
    ),
    rank(
        14,
        "Business Prep Driver",
        "Senior company driver",
        "Business status now reads the full owner-operator checklist.",
        "Learning reserves and settlement risk while still on company wages.",
    ),
    rank(
        15,
        "Owner-Operator Candidate",
        "Business preparation",
        "Your savings target is now shown.",
        "Saving for the owner-operator buy-in instead of a lease-purchase deal.",
    ),
    rank(
        16,
        "Leased-On Applicant",
        "Owner-operator preparation",
        "Every owner-operator buy-in requirement appears in full.",
        "Finishing the delivery, reputation, and cash requirements.",
    ),
    rank(
        17,
        "Tractor Buy-In Candidate",
        "Owner-operator preparation",
        "First pick of the yard: dispatch assigns the carrier's best \
         tractor, and the buy-in target is active.",
        "Close to the owner-operator buy-in, but still on company wages.",
    ),
    rank(
        18,
        "Leased-On Owner-Operator",
        "Owner-operator",
        "The owner-operator buy-in opens once its other requirements are met: \
         you buy a tractor of your own and haul for the carrier as a leased-on \
         owner-operator. TWIC port card enrollment opens under Licenses and \
         training.",
        "Eligible to buy your own truck and pay its operating costs.",
    ),
    rank(
        19,
        "Settled Owner-Operator",
        "Owner-operator",
        "",
        "Learning fuel, maintenance, insurance, trailer, and settlement reserves.",
    ),
    rank(
        20,
        "Established Owner-Operator",
        "Owner-operator",
        "LCV training opens for doubles-endorsed drivers with a clean recent record.",
        "Running as a steady leased-on business with clearer upside and costs.",
    ),
    rank(
        21,
        "Authority Prep Candidate",
        "Authority preparation",
        "Authority prep reserve can unlock when the other requirements are met. \
         Liquid food loads open for tank-endorsed drivers.",
        "Studying full authority while staying focused on one-truck operations.",
    ),
    rank(
        22,
        "Direct Freight Prep",
        "Authority preparation",
        "",
        "Building reputation and working capital before direct broker freight.",
    ),
    rank(
        23,
        "Trailer Strategy Owner",
        "Authority preparation",
        "",
        "Choosing when a trailer program is enough and when ownership helps.",
    ),
    rank(
        24,
        "Authority-Ready Operator",
        "Authority preparation",
        "",
        "Getting ready to run under your own authority.",
    ),
    rank(
        25,
        "Independent Authority Operator",
        "Own authority",
        "Own authority and direct freight unlock when the other requirements are met.",
        "Direct freight is available, with insurance, compliance and billing fees.",
    ),
    rank(
        26,
        "Contract Freight Builder",
        "Established owner-operator",
        "",
        "Building repeat customers for your one truck.",
    ),
    rank(
        27,
        "Specialized Trailer Operator",
        "Established owner-operator",
        "",
        "Matching owned or leased equipment to better freight.",
    ),
    rank(
        28,
        "Premium Lane Operator",
        "Established owner-operator",
        "",
        "An established owner-operator with strong freight-market choice.",
    ),
    rank(
        29,
        "Veteran Independent Operator",
        "Established owner-operator",
        "",
        "A proven independent driver, not a fleet manager.",
    ),
    rank(
        30,
        "Freight Fate Independent",
        "Established owner-operator",
        "",
        "A complete company-driver to independent owner-operator career.",
    ),
    rank(
        31,
        "Preferred Carrier",
        "Long-service owner-operator",
        "The dispatch board grows to nine offers per visit.",
        "Brokers who have used you once call you first.",
    ),
    rank(
        32,
        "Core Carrier",
        "Long-service owner-operator",
        "",
        "On the short list shippers offer freight to first.",
    ),
    rank(
        33,
        "Contract Carrier",
        "Long-service owner-operator",
        "Lower fees: the settlement service fee on leased-on loads drops to 1.5 percent, and the factoring fee under your own authority to 3 percent.",
        "Hauling for customers who come back for more than one load.",
    ),
    rank(
        34,
        "Dedicated Carrier",
        "Long-service owner-operator",
        "",
        "A carrier customers plan their freight around.",
    ),
    rank(
        35,
        "Carrier of Choice",
        "Long-service owner-operator",
        "",
        "The carrier a customer asks for by name.",
    ),
    rank(
        36,
        "Senior Carrier Owner",
        "Long-service owner-operator",
        "Lower fees: the settlement service fee drops to 1 percent, and the factoring fee to 2.5 percent.",
        "Years of clean settlements behind one truck.",
    ),
    rank(
        37,
        "Owner-Operator Mentor",
        "Long-service owner-operator",
        "",
        "Newer owner-operators ask how you did it.",
    ),
    rank(
        38,
        "Master Carrier Owner",
        "Long-service owner-operator",
        "",
        "Nothing in the business of one truck is new to you.",
    ),
    rank(
        39,
        "Veteran Carrier Owner",
        "Long-service owner-operator",
        "Lower fees: the settlement service fee drops to 0.5 percent, and the factoring fee to 2 percent.",
        "Among the longest-serving independents on the road.",
    ),
    rank(
        40,
        "Freight Fate Carrier Owner",
        "Long-service owner-operator",
        "Top career rank.",
        "The top of the owner-operator ladder.",
    ),
];

/// Parallel ladder for drivers who stay on (or return to) company payroll.
/// Levels 1-14 match [`CAREER_RANKS`]; from 15 on the titles and goals are
/// senior company / fleet ranks instead of the owner-operator arc.
pub const COMPANY_CAREER_RANKS: [CareerRank; 40] = [
    rank(
        1,
        "Yard Trainee",
        "Company driver",
        "Starter company tractor and short regional dispatches.",
        "Learning company procedures with carrier-paid equipment.",
    ),
    rank(
        2,
        "New Hire Company Driver",
        "Company driver",
        "Refrigerated and flatbed securement certificates from carrier training.",
        "Running short freight with company dispatch and company equipment.",
    ),
    rank(
        3,
        "Solo Company Driver",
        "Company driver",
        "Heavy-haul freight certificate.",
        "Trusted for solo regional work and heavier freight.",
    ),
    rank(
        4,
        "Regional Company Driver",
        "Company driver",
        "High-value freight certificate, and dispatch moves you up to the \
         regional fleet: a few newer spare tractors, with the one that suits \
         each load assigned to you.",
        "Working broader lanes while the carrier still owns the business risk.",
    ),
    rank(
        5,
        "Regional Regular",
        "Company driver",
        "One extra assigned-load decline per promotion, and broader regional lane variety.",
        "A dependable company driver, still on assigned carrier equipment.",
    ),
    rank(
        6,
        "Experienced Company Driver",
        "Company driver",
        "The dispatch board now shows six offers per visit.",
        "Building miles, reputation, and savings on carrier equipment.",
    ),
    rank(
        7,
        "Long-Haul Company Driver",
        "Company driver",
        "Long-haul dispatch becomes routine, with haul-length limits still growing every level.",
        "Trusted for longer routes with company tractor and trailer support.",
    ),
    rank(
        8,
        "Heavy Freight Driver",
        "Company driver",
        "Dispatch now lets you choose your own loads from the board, \
         with more machinery, construction, and bulk opportunities. The \
         doubles endorsement course opens under Licenses and training.",
        "Trusted with heavier freight while the carrier covers operating costs.",
    ),
    rank(
        9,
        "High-Value Company Driver",
        "Company driver",
        "Dispatch assigns you one long-haul sleeper tractor that you drive on \
         every load, with priority access to fragile and high-value lanes.",
        "Dispatch trusts the driver with higher-consequence freight.",
    ),
    rank(
        10,
        "Lead Company Driver",
        "Company driver",
        "Senior company-driver status, the dispatch board grows to seven \
         offers per visit, and the hazmat endorsement course opens under \
         Licenses and training.",
        "A veteran company driver, still protected from tractor operating costs.",
    ),
    rank(
        11,
        "Specialized Company Driver",
        "Senior company driver",
        "Specialized freight now appears more often on your board.",
        "Credentials and careful service matter more to dispatch.",
    ),
    rank(
        12,
        "Premium Lane Driver",
        "Senior company driver",
        "The board grows to eight offers and favors premium long-haul lanes.",
        "Trusted for premium company freight without personal equipment risk.",
    ),
    rank(
        13,
        "Carrier Mentor Driver",
        "Senior company driver",
        "Dispatch upgrades your assigned tractor to a premium fleet unit.",
        "A senior company driver with reliable service history.",
    ),
    rank(
        14,
        "Business Prep Driver",
        "Senior company driver",
        "Business status now reads the full owner-operator checklist.",
        "Learning reserves and settlement risk while still on company wages.",
    ),
    rank(
        15,
        "Dedicated Company Driver",
        "Career company driver",
        "Senior company lanes stay open without the owner-operator prep track.",
        "Choosing carrier equipment as a long-term career, not a waiting room.",
    ),
    rank(
        16,
        "Fleet Senior Driver",
        "Career company driver",
        "Dispatch favors you with steadier premium freight on company trucks.",
        "A senior company driver with a settled place on the fleet.",
    ),
    rank(
        17,
        "Lead Fleet Driver",
        "Career company driver",
        "First pick of the yard: dispatch assigns the carrier's best tractor \
         for a company driver who stayed on the payroll.",
        "Top of the assigned-fleet ladder while the carrier still owns the risk.",
    ),
    rank(
        18,
        "Company Fleet Captain",
        "Career company driver",
        "Top fleet standing: first pick of company freight.",
        "A career company driver at the buy-in fork who kept the safer seat.",
    ),
    rank(
        19,
        "Veteran Company Hauler",
        "Career company driver",
        "",
        "Miles and reputation keep growing on carrier equipment.",
    ),
    rank(
        20,
        "Senior Fleet Regular",
        "Career company driver",
        "LCV training opens for doubles-endorsed drivers with a clean recent record.",
        "A dependable senior company driver with nothing left to prove on risk.",
    ),
    rank(
        21,
        "Carrier Elite Driver",
        "Elite company driver",
        "Liquid food loads open for tank-endorsed drivers.",
        "Running the freight the carrier trusts only its best drivers with.",
    ),
    rank(
        22,
        "Premium Company Lane Driver",
        "Elite company driver",
        "",
        "An elite company driver with first call on the most valuable freight.",
    ),
    rank(
        23,
        "Master Company Driver",
        "Elite company driver",
        "",
        "Credentials, service, and seniority carry equal weight with dispatch.",
    ),
    rank(
        24,
        "Distinguished Fleet Driver",
        "Elite company driver",
        "",
        "A distinguished company driver still protected from equipment risk.",
    ),
    rank(
        25,
        "Senior Fleet Mentor",
        "Lifetime company driver",
        "",
        "Teaching by example while still driving company freight.",
    ),
    rank(
        26,
        "Carrier Lifetime Driver",
        "Lifetime company driver",
        "",
        "A career measured in clean company miles, not ownership.",
    ),
    rank(
        27,
        "Elite Specialized Company Driver",
        "Lifetime company driver",
        "",
        "Matching credentials to the carrier's hardest work.",
    ),
    rank(
        28,
        "Top-Seniority Company Driver",
        "Lifetime company driver",
        "",
        "Nothing on the board is above your standing.",
    ),
    rank(
        29,
        "Company Career Veteran",
        "Lifetime company driver",
        "",
        "A proven company driver at the top of the carrier ladder.",
    ),
    rank(
        30,
        "Freight Fate Company Driver",
        "Lifetime company driver",
        "",
        "A complete company-driver career without taking the owner-operator seat.",
    ),
    rank(
        31,
        "Driver Trainer",
        "Long-service company driver",
        "The dispatch board grows to nine offers per visit.",
        "The carrier puts its new hires with you.",
    ),
    rank(
        32,
        "Lead Driver Trainer",
        "Long-service company driver",
        "",
        "You train the drivers who train the new hires.",
    ),
    rank(
        33,
        "Road Test Examiner",
        "Long-service company driver",
        "Experience pay: your carrier adds 1 percent of the load to every settlement.",
        "The carrier trusts you to judge who is ready for a truck.",
    ),
    rank(
        34,
        "Safety Committee Driver",
        "Long-service company driver",
        "",
        "A driver's seat on the carrier's safety committee.",
    ),
    rank(
        35,
        "Driver Council Member",
        "Long-service company driver",
        "",
        "You speak for the drivers when the carrier sets its rules.",
    ),
    rank(
        36,
        "Driver Council Chair",
        "Long-service company driver",
        "Experience pay rises to 2 percent of the load.",
        "Leading the drivers' council.",
    ),
    rank(
        37,
        "Road Team Driver",
        "Long-service company driver",
        "",
        "One of the drivers the carrier sends to speak for it.",
    ),
    rank(
        38,
        "Road Team Captain",
        "Long-service company driver",
        "",
        "Leading the carrier's road team.",
    ),
    rank(
        39,
        "Senior Road Team Captain",
        "Long-service company driver",
        "Experience pay rises to 3 percent of the load.",
        "The longest-serving captain on the road team.",
    ),
    rank(
        40,
        "Freight Fate Road Captain",
        "Long-service company driver",
        "Top company-driver career rank.",
        "The top of the company-driver ladder.",
    ),
];

/// First level whose default [`CAREER_RANKS`] title is the leased-on
/// owner-operator rank. Company drivers at or past this level use
/// [`COMPANY_CAREER_RANKS`] unless they take the owner-operator path.
/// Kept in lockstep with `business::OWNER_OPERATOR_LEVEL`.
pub const COMPANY_RANK_FORK_LEVEL: i64 = 18;

pub fn rank_for_level(level: i64) -> &'static CareerRank {
    let clamped = level.clamp(1, MAX_CAREER_LEVEL);
    &CAREER_RANKS[(clamped - 1) as usize]
}

pub fn next_rank_for_level(level: i64) -> Option<&'static CareerRank> {
    if level >= MAX_CAREER_LEVEL {
        return None;
    }
    Some(rank_for_level(level + 1))
}

pub fn company_rank_for_level(level: i64) -> &'static CareerRank {
    let clamped = level.clamp(1, MAX_CAREER_LEVEL);
    &COMPANY_CAREER_RANKS[(clamped - 1) as usize]
}

pub fn next_company_rank_for_level(level: i64) -> Option<&'static CareerRank> {
    if level >= MAX_CAREER_LEVEL {
        return None;
    }
    Some(company_rank_for_level(level + 1))
}

/// Company payroll titles when the driver declined the buy-in, or is still on
/// carrier wages at or past the owner-operator fork (returned / repossessed /
/// never bought in). Owner-operators keep [`CAREER_RANKS`].
pub fn uses_company_career_ranks(
    level: i64,
    business_status: &str,
    owner_operator_declined: bool,
) -> bool {
    use crate::models::business_constants::is_owner_operator;
    if is_owner_operator(business_status) {
        return false;
    }
    if owner_operator_declined {
        return true;
    }
    level >= COMPANY_RANK_FORK_LEVEL
}

pub fn display_rank_for_level(
    level: i64,
    business_status: &str,
    owner_operator_declined: bool,
) -> &'static CareerRank {
    if uses_company_career_ranks(level, business_status, owner_operator_declined) {
        company_rank_for_level(level)
    } else {
        rank_for_level(level)
    }
}

impl CareerRank {
    /// What this rank opens, in the career's words. A Canadian career is
    /// never offered the doubles course, so its level 8 line drops it.
    pub fn unlock_in(&self, words: CountryWords) -> &'static str {
        if !words.is_canadian() {
            return self.unlock;
        }
        if self.unlock.contains("doubles endorsement course opens") {
            "Dispatch now lets you choose your own loads from the board, with more machinery, \
             construction, and bulk opportunities."
        } else if self.unlock.contains("hazmat endorsement course opens") {
            "Senior company-driver status, the dispatch board grows to seven offers per visit, \
             and the dangerous goods course opens under Licenses and training."
        } else if self.unlock.contains("TWIC port card enrollment opens") {
            "The owner-operator buy-in opens once its other requirements are met: you buy a \
             tractor of your own and haul for the carrier as a leased-on owner-operator. Port \
             pass enrollment opens under Licenses and training."
        } else {
            self.unlock
        }
    }
}

/// The spoken level-up line for one rank. A rank that opens nothing says its
/// level and title and stops: the game does not invent an unlock sentence.
pub fn level_up_line(gained_level: i64, rank: &CareerRank) -> String {
    level_up_line_in(gained_level, rank, CountryWords::Us)
}

/// [`level_up_line`] in the career's words.
pub fn level_up_line_in(gained_level: i64, rank: &CareerRank, words: CountryWords) -> String {
    let unlock = rank.unlock_in(words);
    if unlock.is_empty() {
        format!(
            "Level up! You are now level {gained_level}: {}.",
            rank.title
        )
    } else {
        format!(
            "Level up! You are now level {gained_level}: {}. Unlock: {unlock}",
            rank.title
        )
    }
}

/// Drop an unlock a career based in `base_country` is never offered from
/// its level-up lines: a Canadian career is offered neither doubles nor LCV
/// (`credentials::course_offered_to`), so its level 20 line says the level
/// and title only.
pub fn drop_unoffered_unlocks(
    messages: &mut [String],
    from_level: i64,
    to_level: i64,
    base_country: &str,
) {
    if base_country != "CA" || from_level >= to_level {
        return;
    }
    for level in (from_level + 1)..=to_level {
        for rank in [rank_for_level(level), company_rank_for_level(level)] {
            if !rank.unlock.contains("LCV") {
                continue;
            }
            let from = level_up_line(level, rank);
            let to = format!("Level up! You are now level {level}: {}.", rank.title);
            for message in messages.iter_mut() {
                if let Some(rest) = message.strip_prefix(&from) {
                    *message = format!("{to}{rest}");
                }
            }
        }
    }
}

/// Rewrite level-up lines so a company-path driver hears company titles.
pub fn relabel_level_up_announcements(
    messages: &mut [String],
    from_level: i64,
    to_level: i64,
    use_company_ranks: bool,
) {
    if !use_company_ranks || from_level >= to_level {
        return;
    }
    for level in (from_level + 1)..=to_level {
        let oo = rank_for_level(level);
        let company = company_rank_for_level(level);
        if oo.title == company.title && oo.unlock == company.unlock {
            continue;
        }
        let from = level_up_line(level, oo);
        let to = level_up_line(level, company);
        for message in messages.iter_mut() {
            if let Some(rest) = message.strip_prefix(&from) {
                *message = format!("{to}{rest}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! Ported from the ladder cases of `tests/test_career_unlocks.py`,
    //! `tests/test_business_arc.py` and `tests/test_models.py`.

    use super::*;

    #[test]
    fn test_every_rank_describes_a_real_unlock() {
        assert_eq!(CAREER_RANKS.len() as i64, MAX_CAREER_LEVEL);
        assert_eq!(COMPANY_CAREER_RANKS.len() as i64, MAX_CAREER_LEVEL);
        assert_eq!(MAX_CAREER_LEVEL, 40);
        // Levels 1 to 18 each open something; from 19 on a rank may open
        // nothing, and then its unlock is empty rather than invented.
        for rank in CAREER_RANKS.iter().chain(COMPANY_CAREER_RANKS.iter()) {
            if rank.level < 19 || rank.level == MAX_CAREER_LEVEL {
                assert!(!rank.unlock.trim().is_empty(), "level {}", rank.level);
            }
            assert_eq!(rank.unlock, rank.unlock.trim());
            assert!(!rank.status.trim().is_empty());
        }
    }

    #[test]
    fn test_fleet_tier_boundaries_are_named_in_the_ladder() {
        // Dispatch upgrades the assigned tractor at these ranks; the level-up
        // announcement reads the unlock text, so the text must say so.
        for level in [4usize, 9, 13, 17] {
            assert!(CAREER_RANKS[level - 1]
                .unlock
                .to_lowercase()
                .contains("tractor"));
        }
    }

    #[test]
    fn test_forty_level_ladder_has_business_arc_titles() {
        assert_eq!(CAREER_RANKS.len(), 40);
        let levels: Vec<i64> = CAREER_RANKS.iter().map(|r| r.level).collect();
        assert_eq!(levels, (1..=40).collect::<Vec<i64>>());
        let company: Vec<i64> = COMPANY_CAREER_RANKS.iter().map(|r| r.level).collect();
        assert_eq!(company, levels);
        assert_eq!(CAREER_RANKS[0].title, "Yard Trainee");
        assert_eq!(CAREER_RANKS[4].title, "Regional Regular");
        assert_eq!(CAREER_RANKS[14].title, "Owner-Operator Candidate");
        assert_eq!(CAREER_RANKS[17].title, "Leased-On Owner-Operator");
        assert_eq!(CAREER_RANKS[24].title, "Independent Authority Operator");
        assert_eq!(CAREER_RANKS[29].title, "Freight Fate Independent");
        assert_eq!(CAREER_RANKS[30].title, "Preferred Carrier");
        assert_eq!(CAREER_RANKS[39].title, "Freight Fate Carrier Owner");
        assert!(CAREER_RANKS[29].unlock.is_empty());
        assert!(COMPANY_CAREER_RANKS[29].unlock.is_empty());
    }

    #[test]
    fn test_level_thresholds() {
        // The rank half of tests/test_models.py::test_level_thresholds; the
        // level_for_xp half belongs to models::career.
        assert_eq!(rank_for_level(20).title, "Established Owner-Operator");
        assert_eq!(
            rank_for_level(MAX_CAREER_LEVEL).title,
            "Freight Fate Carrier Owner"
        );
    }

    #[test]
    fn rank_lookup_clamps_and_next_rank_stops_at_the_top() {
        assert_eq!(rank_for_level(0).level, 1);
        assert_eq!(rank_for_level(-5).level, 1);
        assert_eq!(rank_for_level(99).level, 40);
        assert_eq!(next_rank_for_level(1).unwrap().level, 2);
        assert_eq!(next_rank_for_level(39).unwrap().level, 40);
        assert!(next_rank_for_level(40).is_none());
        assert!(next_rank_for_level(41).is_none());
        assert!(next_company_rank_for_level(40).is_none());
        assert_eq!(STARTER_CARRIER_NAME, "Northstar Freight Lines");
    }

    #[test]
    fn the_long_unlock_lines_kept_their_spaces_across_the_joins() {
        assert!(CAREER_RANKS[3]
            .unlock
            .contains("up to the regional fleet: a few newer spare tractors, with"));
        assert!(CAREER_RANKS[7]
            .unlock
            .contains("from the board, with more machinery"));
        assert!(CAREER_RANKS[8]
            .unlock
            .contains("you drive on every load, with priority"));
        assert!(CAREER_RANKS[16]
            .unlock
            .contains("carrier's best tractor, and the"));
        assert!(CAREER_RANKS[17]
            .unlock
            .contains("leased-on owner-operator. TWIC port card"));
    }

    #[test]
    fn company_ladder_diverges_from_owner_operator_titles_past_prep() {
        assert_eq!(COMPANY_CAREER_RANKS.len(), 40);
        assert_eq!(COMPANY_RANK_FORK_LEVEL, 18);
        for level in 1..=14 {
            assert_eq!(
                company_rank_for_level(level).title,
                rank_for_level(level).title,
                "level {level} should match on both ladders"
            );
        }
        assert_eq!(company_rank_for_level(15).title, "Dedicated Company Driver");
        assert_eq!(company_rank_for_level(18).title, "Company Fleet Captain");
        assert_eq!(company_rank_for_level(25).title, "Senior Fleet Mentor");
        assert_eq!(
            company_rank_for_level(30).title,
            "Freight Fate Company Driver"
        );
        assert_ne!(company_rank_for_level(18).title, rank_for_level(18).title);
        assert_ne!(company_rank_for_level(30).title, rank_for_level(30).title);
        assert_eq!(company_rank_for_level(31).title, "Driver Trainer");
        assert_eq!(
            company_rank_for_level(40).title,
            "Freight Fate Road Captain"
        );
        for level in 31..=40 {
            assert_eq!(rank_for_level(level).stage, "Long-service owner-operator");
            assert_eq!(
                company_rank_for_level(level).stage,
                "Long-service company driver"
            );
        }
        assert!(COMPANY_CAREER_RANKS[16]
            .unlock
            .to_lowercase()
            .contains("tractor"));
    }

    #[test]
    fn display_rank_follows_business_path_and_declined_choice() {
        use crate::models::business_constants::{
            COMPANY_DRIVER, INDEPENDENT_AUTHORITY, LEASED_OWNER_OPERATOR,
        };
        assert!(!uses_company_career_ranks(16, COMPANY_DRIVER, false));
        assert_eq!(
            display_rank_for_level(16, COMPANY_DRIVER, false).title,
            "Leased-On Applicant"
        );
        assert!(uses_company_career_ranks(16, COMPANY_DRIVER, true));
        assert_eq!(
            display_rank_for_level(16, COMPANY_DRIVER, true).title,
            "Fleet Senior Driver"
        );
        assert!(uses_company_career_ranks(20, COMPANY_DRIVER, false));
        assert_eq!(
            display_rank_for_level(20, COMPANY_DRIVER, false).title,
            "Senior Fleet Regular"
        );
        assert!(!uses_company_career_ranks(20, LEASED_OWNER_OPERATOR, true));
        assert_eq!(
            display_rank_for_level(20, LEASED_OWNER_OPERATOR, true).title,
            "Established Owner-Operator"
        );
        assert!(!uses_company_career_ranks(30, INDEPENDENT_AUTHORITY, false));
        assert_eq!(
            display_rank_for_level(30, INDEPENDENT_AUTHORITY, false).title,
            "Freight Fate Independent"
        );
    }

    #[test]
    fn relabel_rewrites_only_company_path_level_ups() {
        let mut messages = vec![format!(
            "Level up! You are now level 18: Leased-On Owner-Operator. Unlock: {}",
            CAREER_RANKS[17].unlock
        )];
        relabel_level_up_announcements(&mut messages, 17, 18, true);
        assert!(
            messages[0].contains("Company Fleet Captain"),
            "{}",
            messages[0]
        );
        assert!(
            !messages[0].contains("Leased-On Owner-Operator"),
            "{}",
            messages[0]
        );
    }

    #[test]
    fn a_rank_that_opens_nothing_says_its_level_and_title_and_stops() {
        assert_eq!(
            level_up_line(32, rank_for_level(32)),
            "Level up! You are now level 32: Core Carrier."
        );
        assert_eq!(
            level_up_line(31, rank_for_level(31)),
            "Level up! You are now level 31: Preferred Carrier. Unlock: The dispatch board \
             grows to nine offers per visit."
        );
        assert_eq!(
            level_up_line(30, rank_for_level(30)),
            "Level up! You are now level 30: Freight Fate Independent."
        );
    }

    #[test]
    fn a_canadian_career_hears_no_lcv_unlock_at_level_20() {
        for rank in [rank_for_level(20), company_rank_for_level(20)] {
            let mut messages = vec![
                level_up_line(19, rank_for_level(19)),
                format!("{} Keep going.", level_up_line(20, rank)),
            ];
            let us = messages.clone();
            drop_unoffered_unlocks(&mut messages, 18, 20, "US");
            assert_eq!(messages, us);
            drop_unoffered_unlocks(&mut messages, 18, 20, "CA");
            assert_eq!(messages[0], us[0]);
            assert_eq!(
                messages[1],
                format!(
                    "Level up! You are now level 20: {}. Keep going.",
                    rank.title
                )
            );
        }
    }

    #[test]
    fn relabel_swaps_an_unlock_free_line_for_the_company_title() {
        let mut messages = vec![
            level_up_line(32, rank_for_level(32)),
            level_up_line(33, rank_for_level(33)),
        ];
        relabel_level_up_announcements(&mut messages, 31, 33, true);
        assert_eq!(
            messages[0],
            "Level up! You are now level 32: Lead Driver Trainer."
        );
        assert_eq!(
            messages[1],
            "Level up! You are now level 33: Road Test Examiner. Unlock: Experience pay: \
             your carrier adds 1 percent of the load to every settlement."
        );
    }

    #[test]
    fn levels_nineteen_to_thirty_speak_only_what_opens() {
        // Alpha test, 2026-11: levels 19 to 30 promised settlements, lanes
        // and prestige freight that nothing in the game changes. A rank
        // keeps a line only for what opens there: LCV training and turnpike
        // doubles at 20 (`credentials`, `jobs::catalog`), liquid food at 21
        // (`jobs::catalog`), authority prep at 21 and activation at 25
        // (`business`).
        let speaks = |ranks: &[CareerRank]| -> Vec<i64> {
            ranks[18..30]
                .iter()
                .filter(|rank| !rank.unlock.is_empty())
                .map(|rank| rank.level)
                .collect()
        };
        assert_eq!(speaks(&CAREER_RANKS), vec![20, 21, 25]);
        assert_eq!(speaks(&COMPANY_CAREER_RANKS), vec![20, 21]);
        assert!(CAREER_RANKS[19].unlock.contains("LCV training"));
        assert_eq!(CAREER_RANKS[19].unlock, COMPANY_CAREER_RANKS[19].unlock);
        assert!(CAREER_RANKS[20].unlock.contains("Liquid food"));
        assert!(COMPANY_CAREER_RANKS[20].unlock.contains("Liquid food"));
    }
}

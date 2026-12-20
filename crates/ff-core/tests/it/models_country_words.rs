//! A career based in Canada hears Canadian licence, training, port and
//! police words; a US career hears every line it always did.

use ff_core::models::career::{x_combination_announcement, Career, X_COMBINATION_ANNOUNCEMENT};
use ff_core::models::career_ladder::{level_up_line, level_up_line_in, CAREER_RANKS};
use ff_core::models::country_words::CountryWords;
use ff_core::models::credentials::{credential, CREDENTIALS};
use ff_core::models::enforcement::{career_ended_text, licence_name};
use ff_core::models::profile::Profile;

fn profile_at(carrier: &str, terminal: &str) -> Profile {
    let mut profile = Profile::new();
    profile.carrier_key = carrier.to_string();
    profile.home_terminal_city = terminal.to_string();
    profile.home_city = terminal.to_string();
    profile
}

#[test]
fn a_canadian_career_takes_its_licence_from_the_home_terminal_province() {
    let toronto = profile_at("longspur_transport", "toronto_on_ca");
    assert_eq!(toronto.home_words(), CountryWords::CanadaOntario);
    assert_eq!(licence_name(&toronto), Some("AZ licence"));

    let vancouver = profile_at("longspur_transport", "vancouver_bc_ca");
    assert_eq!(vancouver.home_words(), CountryWords::Canada);
    assert_eq!(licence_name(&vancouver), Some("Class 1 licence"));
}

#[test]
fn a_us_career_keeps_the_cdl() {
    let chicago = profile_at("", "chicago_il_us");
    assert_eq!(chicago.home_words(), CountryWords::Us);
    assert_eq!(licence_name(&chicago), None);
}

#[test]
fn canadian_credential_words() {
    let words = CountryWords::Canada;
    let hazmat = credential("hazmat").expect("hazmat");
    let tank = credential("tank").expect("tank");
    let twic = credential("twic").expect("twic");
    let doubles = credential("doubles_triples").expect("doubles");
    assert_eq!(hazmat.gate_label_in(words), "dangerous goods certificate");
    assert_eq!(tank.gate_label_in(words), "tank training");
    assert_eq!(doubles.gate_label_in(words), "doubles training");
    assert_eq!(twic.gate_label_in(words), "port pass");
    assert_eq!(
        twic.announcement_in(words),
        "Your port pass is approved. Container freight out of the port terminals is now available."
    );
    assert!(hazmat
        .wait_help_in(words)
        .starts_with(" The training takes about"));
    assert!(twic
        .wait_help_in(words)
        .starts_with(" The security clearance takes about"));
    assert_eq!(
        twic.pending_row_in(words, 3),
        "Port pass: security clearance in progress, about 3 days left"
    );
    assert_eq!(
        x_combination_announcement(words),
        "You now hold tank training and the dangerous goods certificate. Bulk fuel freight is open."
    );
    assert_eq!(
        tank.already_held_line(words),
        "You already have tank training."
    );
    assert_eq!(
        hazmat.already_held_line(words),
        "You already hold the dangerous goods certificate."
    );
    assert_eq!(
        doubles.required_first_line(words),
        "Requires doubles training first."
    );
    assert_eq!(
        tank.course_complete_line(words, 940.0),
        "Course complete: 2,400 dollars, and you finished tank training. Matching freight is \
         unlocked. You have 940 dollars left."
    );
    assert!(hazmat
        .unlocks_in(words)
        .starts_with("placarded hazardous materials"));
    assert_eq!(
        career_ended_text(CountryWords::CanadaOntario),
        "Your AZ licence is disqualified for life, so this career cannot drive again. Close out \
         this career removes the save."
    );
}

#[test]
fn canadian_grant_reminders_are_whole_sentences() {
    let mut career = Career::new();
    career.unacknowledged_grants = vec!["tank".into(), "doubles_triples".into(), "hazmat".into()];
    assert_eq!(
        career.take_unacknowledged_grants_in(CountryWords::Canada),
        [
            "Reminder: your tank training is done.",
            "Reminder: your doubles training is done.",
            "Reminder: you hold a new dangerous goods certificate.",
        ]
    );
}

/// Every US line is the line a US career heard before Canadian words.
#[test]
fn us_words_change_nothing() {
    let us = CountryWords::Us;
    for cred in CREDENTIALS {
        assert_eq!(cred.gate_label_in(us), cred.gate_label, "{}", cred.key);
        assert_eq!(cred.label_in(us), cred.label, "{}", cred.key);
        assert_eq!(cred.unlocks_in(us), cred.unlocks, "{}", cred.key);
        assert_eq!(cred.announcement_in(us), cred.announcement, "{}", cred.key);
    }
    for (index, rank) in CAREER_RANKS.iter().enumerate() {
        let level = index as i64 + 1;
        assert_eq!(
            level_up_line_in(level, rank, us),
            level_up_line(level, rank)
        );
        assert_eq!(rank.unlock_in(us), rank.unlock);
    }
    for cred in CREDENTIALS {
        let gate_label = cred.gate_label;
        assert_eq!(
            cred.already_held_line(us),
            format!("You already hold the {gate_label}.")
        );
        assert_eq!(
            cred.required_first_line(us),
            format!("Requires the {gate_label} first.")
        );
    }
    let tank = credential("tank").expect("tank");
    assert_eq!(
        tank.course_complete_line(us, 940.0),
        "Course complete: 2,400 dollars, and you earned the tank vehicle endorsement. Matching \
         freight is unlocked. You have 940 dollars left."
    );
    assert_eq!(x_combination_announcement(us), X_COMBINATION_ANNOUNCEMENT);
    assert_eq!(
        career_ended_text(us),
        "Your CDL is disqualified for life, so this career cannot drive again. Close out this \
         career removes the save."
    );
    let mut career = Career::new();
    career.unacknowledged_grants = vec!["tank".into()];
    assert_eq!(
        career.take_unacknowledged_grants_in(us),
        ["Reminder: you hold a new tank vehicle endorsement."]
    );
}

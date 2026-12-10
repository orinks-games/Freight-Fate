use super::*;

#[test]
fn tokens_keep_the_class() {
    assert_eq!(
        ref_tokens("I 94;US 41"),
        vec![Token::Num('I', "94".into()), Token::Num('U', "41".into())]
    );
    assert_eq!(ref_tokens("I-94"), vec![Token::Num('I', "94".into())]);
    assert_eq!(
        ref_tokens("Hwy 401 / A-20"),
        vec![Token::Num('S', "401".into()), Token::Num('S', "20".into())]
    );
    assert_eq!(ref_tokens("401"), vec![Token::Num('S', "401".into())]);
    assert!(ref_tokens("Alaska Highway").is_empty());
    assert_eq!(name_parts("Seward Highway / Sterling Highway").len(), 2);
    assert!(name_parts("I-94").is_empty());
}

fn road(route_ref: &str, coords: Vec<(f64, f64)>) -> Road {
    Road {
        id: 0,
        managed: managed_road(WayTags {
            route_ref,
            toll: if route_ref.contains("TEXpress") {
                "yes"
            } else {
                ""
            },
            ..WayTags::default()
        }),
        route_ref: route_ref.into(),
        name: String::new(),
        highway: "motorway".into(),
        digits: digit_groups(route_ref)
            .into_iter()
            .map(str::to_string)
            .collect(),
        names: route_ref.to_lowercase(),
        coords,
    }
}

#[test]
fn express_and_toll_lanes_are_managed_roadways() {
    let m = |route_ref: &str, name: &str, hov: &str, toll: &str| {
        managed_road(WayTags {
            route_ref,
            name,
            hov,
            toll,
            closed: false,
        })
    };
    assert!(m("I 30 TEXpress", "I 30 TEXpress", "", "yes"));
    assert!(m("I 35E TEXP", "35Express", "", "yes"));
    assert!(m("I 10 Toll", "Katy Tollway", "", "yes"));
    assert!(m("I 25 EXPR", "", "", "yes"));
    assert!(m("I 10 HOV", "", "", ""));
    assert!(m("", "LBJ TEXpress", "", "yes"));
    assert!(m("", "", "designated", ""));
    assert!(m("", "US 59 (Eastex Freeway) HOV/HOT lane", "", ""));
    assert!(m("", "Express Toll Lanes", "", ""));
    // A suffix or a name alone: free express roadways open to trucks.
    assert!(!m("I 80 Expr", "", "", ""));
    assert!(!m("I 78 EXPR", "", "", ""));
    assert!(!m("401", "Highway 401 Express", "", ""));
    assert!(!m("I 86;NY 17", "Southern Tier Expressway", "", ""));
    assert!(!m(
        "I 88;IL 110",
        "Ronald Reagan Memorial Tollway",
        "",
        "yes"
    ));
    assert!(!m("I 90", "New York State Thruway", "", "yes"));
    assert!(!m("I 35E", "Stemmons Freeway", "", ""));
    assert!(!m(
        "I 95;NJTP",
        "New Jersey Turnpike Express Roadway",
        "",
        "yes"
    ));
    assert!(managed_road(WayTags {
        route_ref: "I 5 Express",
        closed: true,
        ..WayTags::default()
    }));
}

#[test]
fn a_leg_on_express_lanes_is_held() {
    // I-30's general lanes and its TEXpress lanes 15 m apart; the line
    // rides the express lanes from mile 4 to mile 6.
    let mi = |m: f64| 32.7 + m / 69.05;
    let off = 15.0 / 111_320.0 / 32.7f64.to_radians().cos();
    let line = LegLine::new(
        (0..=100)
            .map(|i| {
                let m = i as f64 / 10.0;
                let lon = if (4.0..=6.0).contains(&m) {
                    -97.0 + off
                } else {
                    -97.0
                };
                (mi(m), lon)
            })
            .collect(),
    );
    let roads = vec![
        road("I 30", vec![(mi(0.0), -97.0), (mi(10.0), -97.0)]),
        road(
            "I 30 TEXpress",
            vec![(mi(3.9), -97.0 + off), (mi(6.1), -97.0 + off)],
        ),
    ];
    let cells = geo::corridor_cells(std::iter::once(&line));
    let tokens: HashSet<Token> = ref_tokens("I-30").into_iter().collect();
    let index = Index::build(roads, &cells, &tokens);
    let runs = audit_leg(&index, "a:b", "I-30", 10.0, &line);
    let managed: Vec<&RunOff> = runs.iter().filter(|r| r.managed).collect();
    assert_eq!(managed.len(), 1, "{runs:?}");
    assert!((managed[0].from_mi - 4.0).abs() < 0.3, "{runs:?}");
    assert!(!runs.iter().any(|r| r.detour()), "{runs:?}");
    let (lines, ok) = check(&runs, "");
    assert!(!ok, "{lines:?}");
    let (lines, ok) = check(&runs, &baseline_line(managed[0]));
    assert!(ok, "{lines:?}");
}

#[test]
fn a_parallel_road_is_a_detour_run() {
    // A 20-mile road due north. I-94 runs beside it 40 m off for the
    // first and last five miles; the middle ten miles ride US 41 with
    // I-94 2 km away.
    let mi = |m: f64| 42.0 + m / 69.05;
    let line = LegLine::new((0..=200).map(|i| (mi(i as f64 / 10.0), -88.0)).collect());
    // Ways carry a node every few hundred metres, as mapped roads do.
    let i94 = |a: f64, b: f64, off: f64| {
        let n = ((b - a) * 5.0) as usize;
        let pts = (0..=n)
            .map(|k| (mi(a + (b - a) * k as f64 / n as f64), -88.0 + off))
            .collect();
        road("I 94", pts)
    };
    let roads = vec![
        i94(0.0, 5.0, 0.0005),
        i94(5.0, 15.0, 0.025),
        i94(15.0, 20.0, 0.0005),
        road("US 41", vec![(mi(5.0), -88.0003), (mi(15.0), -88.0003)]),
    ];
    let cells = geo::corridor_cells(std::iter::once(&line));
    let tokens: HashSet<Token> = ref_tokens("I-94").into_iter().collect();
    let index = Index::build(roads, &cells, &tokens);
    let runs = audit_leg(&index, "a:b", "I-94", 20.0, &line);
    assert_eq!(runs.len(), 1, "{runs:?}");
    let r = &runs[0];
    assert!(
        (r.from_mi - 5.0).abs() < 0.3 && (r.to_mi - 15.0).abs() < 0.3,
        "{r:?}"
    );
    assert_eq!(r.nearest[0].0, "US 41");
    assert!(r.detour() && r.interstate(), "{r:?}");
    let (lines, ok) = check(&runs, "");
    assert!(!ok, "{lines:?}");
    let (_, ok) = check(&runs, &baseline_line(r));
    assert!(ok);
}

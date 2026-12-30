//! What `rail-layer` prints and writes about a Locomotive export it read:
//! the counts by kind, and the tables beside the run (split from
//! `layer.rs`).

use std::path::Path;

pub(super) fn print_locomotive(dir: &Path, r: &super::locomotive::Report) {
    let mut traffic: Vec<_> = r.traffic.iter().collect();
    traffic.sort();
    println!(
        "  1.3.0: {} level crossings with a DOT number, {} with a warning the tags settle, {} \
         with an OpenStreetMap node; federal rows paired with the map's level crossing: {} by \
         DOT number, {} by place; warning disagrees at {} (federal kept)",
        r.dot_numbers,
        r.warning_tagged,
        r.osm_nodes,
        r.linked_by_number,
        r.linked_by_place,
        r.warning_disagrees.len()
    );
    let mut left: Vec<_> = r.left_out.iter().collect();
    left.sort();
    println!(
        "{}: {}; {} segments by traffic {traffic:?}; {} crossings kept, {} of them may block a \
         road; left out {left:?}",
        dir.display(),
        r.source,
        r.segments,
        r.crossings,
        r.may_block
    );
    if !r.unread_traffic.is_empty() {
        let mut w: Vec<_> = r.unread_traffic.iter().collect();
        w.sort();
        println!("  traffic words this reader does not know, read as no trains: {w:?}");
    }
    println!(
        "  level records the export marks suspect, listed as conflicts: {}",
        r.suspect
    );
    if r.federal_linked + r.federal_unlinked > 0 {
        println!(
            "  federal crossings: {} linked onto the track, {} with no track within 60 m; {} \
             Locomotive crossings replaced by them; {} unknown lines given trains by a federal \
             count",
            r.federal_linked, r.federal_unlinked, r.federal_replaced, r.raised_by_federal
        );
        println!(
            "  Locomotive tracks no federal row counts and no federal line in service runs \
             with, so no trains on its word alone: {}",
            r.locomotive_alone
        );
    }
    if r.federal_outside_crossings + r.federal_outside_segments > 0 {
        println!(
            "  outside the export's squares, federal only: {} lines and {} crossings",
            r.federal_outside_segments, r.federal_outside_crossings
        );
    }
    let over = r.level_on_structure.iter().filter(|l| l.1).count();
    let mut fed: Vec<_> = r.level_on_structure_federal.iter().collect();
    fed.sort();
    println!(
        "  \"level\" records on their track's bridge or tunnel, made separations: {} ({over} \
         on a bridge, {} in a tunnel); the federal record within 60 m says {fed:?}",
        r.level_on_structure.len(),
        r.level_on_structure.len() - over
    );
    let mut kinds: Vec<_> = r.kinds.iter().collect();
    kinds.sort();
    println!(
        "  crossing records by kind {kinds:?}; {} level records stand within 20 m of a \
         separation record (listed, neither blocks)",
        r.level_vs_separation.len()
    );
    if r.federal_lines > 0 {
        println!(
            "  federal lines: {} tracks run with one; traffic disagrees on {}",
            r.federal_lines,
            r.traffic_disagrees.len()
        );
    }
    println!("  credit: {}", r.credit);
}

/// The Locomotive reader's lists, for the evidence folder.
pub(super) fn locomotive_tables(r: &super::locomotive::Report) -> String {
    let mut t = String::from("kind\tid\tours\tfederal\tfederal_id\twon\n");
    for (id, ours, fed, fid, won) in &r.traffic_disagrees {
        t.push_str(&format!("traffic\t{id}\t{ours}\t{fed}\t{fid}\t{won}\n"));
    }
    for (level, sep) in &r.level_vs_separation {
        t.push_str(&format!(
            "level beside a separation\t{level}\t{sep}\t\t\t\n"
        ));
    }
    for (id, over, lat, lon) in &r.level_on_structure {
        t.push_str(&format!(
            "level on {}\t{id}\t{lat:.6},{lon:.6}\t\t\t\n",
            if *over { "bridge" } else { "tunnel" }
        ));
    }
    for (fid, mid, fed, map) in &r.warning_disagrees {
        t.push_str(&format!("warning\t{fid}\t{map}\t{fed}\t{mid}\tfederal\n"));
    }
    t
}

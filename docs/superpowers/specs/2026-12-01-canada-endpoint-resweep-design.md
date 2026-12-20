# Canadian endpoint re-sweep and French and Canadian matcher words

Short design, approved by Daniel on 2026-12-01. Branch
`data/canada-endpoint-resweep` off `feat/career-2.0`.

## Intent

More Canadian facilities should stand at a real mapped site, so more
deliveries end on a real street chain instead of the made-up approach.
Today 437 of 1,240 Canadian facilities are at a real site (Quebec 43 of
110, Ontario 155 of 386). The site matcher reads English trade words and
US company names only, so "entrepot", "usine", Loblaw, Sobeys and Canada
Post find nothing.

Widening the matcher is only safe if a re-run cannot disturb the rows
already kept. `cargo tools facility-endpoints` rebuilds every row of the
cities it owns, so one new word can reshuffle which object every facility
in a city takes. The Python tool re-judged instead; that merge was left
out of the Rust port (ROADMAP, 2026-11-29).

## Goals

1. `facility-endpoints` re-judges existing rows by default:
   - an estimated row is never touched;
   - a sourced row stays, byte for byte apart from the verdict, when its
     own object still passes the screen, still states the facility's trade
     under the matcher (rows carrying `match_kind`), and does not cross the
     national border. Its object is reserved;
   - a failing sourced row that wins a candidate becomes a new sourced row
     carrying `replaced: {endpoint_name, reason, accessed}`;
   - a failing sourced row with no candidate keeps its endpoint and carries
     `endpoint_screen: refused` and `endpoint_screen_reason`;
   - a fallback row that wins a candidate is filled;
   - a selected facility with no row yet is treated as an open fallback
     (the Python skipped it; that was a recorded gap).
   `--rebuild` keeps today's behaviour for a first run or a deliberate
   reset.
2. French trade words and Canadian company names in the matcher's word
   tables, accented and unaccented, chosen from evidence.
3. The Canadian data re-run: endpoints, then local approaches, local
   geometry and street chains for the sites that changed.

## Non-goals

- The 259 hand-placed sites becoming their own endpoint (owner decision
  pending).
- Road-class weighting of street chains (design call for the owner).
- The US run, the Census town judge and the kept-chain matcher.
- How a bare route number reads aloud.

## Anti-goals

- A word that fills rows by matching the wrong kind of place. Canada Post
  must match a mail processing plant, not a post office; a Loblaws
  supermarket is not a Loblaw distribution centre. The screen already
  refuses `shop=*` and `amenity=post_office`; the words must not route
  around it.
- Any change to a US row. The US rows must be byte-identical after the
  change, and the matcher's existing US tests must pass unchanged.
- A threshold or word tuned until the number looks right. Each word is
  kept on what it matched, listed in the PR.

## Approaches

1. **Port the re-sweep, then widen the words (chosen).** The re-sweep
   makes the word change additive: it can only fill fallback rows or
   replace rows that now fail. Costs one new module and a flag.
2. **Widen the words and rebuild.** No new code, but all 437 kept sites
   are re-assigned, their street chains with them, and the diff cannot be
   reviewed row by row.
3. **Hand-pin the missing sites in `cities.json`.** Exact, but it is the
   curated-pin question the owner has not ruled on, and it does not scale
   to 803 rows.

## How

- New module `endpoints_resweep.rs` holding one pure function per city
  (rows in, rows and a summary out), so the rules are tested without an
  extract. `endpoints.rs` `main` calls it unless `--rebuild`.
  `read_object_tags`, `screen_endpoint`, `match_roles`, `crosses_border`
  and the two refusal sentences already exist in Rust.
- `assign` gains a set of reserved object refs.
- `generated.resweep` records the provinces swept and the last batch's
  counts (`kept_passing`, `replaced`, `filled_fallback`,
  `refused_unreplaced`, `fallback_unfilled`, `estimated_untouched`,
  `trade_assumed`).
- Evidence for the words: a `--unmatched-report FILE` option that lists,
  for each fallback facility, the named site objects in reach that matched
  no role, with their tags. Words are picked from that list; each is added
  with a test naming a real object it should match and one it must not.
- Accents: the tables match on the lowercased name; add both spellings
  ("entrepôt|entrepot") rather than folding accents for every name, so US
  matching is untouched.

## Left to the builder

The exact word list (it comes from the report), the split of the new
module if it passes the file-size ceiling, and test names.

## Verification

`cargo test -p ff-tools`, fmt, clippy; a dry run before and after the
words showing the batch summary; the world index and bake checks; the
`data_*` and `sim_*` tests in ff-core; `cargo test-all` and the
adversarial battery before the PR is ready; one departure and one delivery
driven on a newly filled Quebec site through the agent server.

# Real crossings not yet confirmed

These are crossings at grade on a leg's own highway that only one source
shows. OpenStreetMap has a level crossing there, but Transport Canada's
Grade Crossings Inventory has no row within 300 m. Nothing is attached to
the map at these places: a crossing blocks only when two sources agree.
Each one goes in when a second source confirms it.

| Place | Leg and mile | Highway | Track | OpenStreetMap | Found |
|---|---|---|---|---|---|
| 50.28973, -107.93861 | Medicine Hat to Swift Current, mile 134.67 | Trans-Canada Highway (Hwy 1) | CPKC Empress Subdivision (federal line narn:700079) | level crossing 29 m from the leg's line; track tagged railway=rail, usage=branch | review of 55e60ed1, 2026-12-30 |
| 51.47487, -109.59962 | Hanna to Kindersley, mile 107.05; Kindersley to Hanna, mile 18.99 | Highway 7 | CPKC Oyen Subdivision (narn:701883) | level crossing 7 to 11 m from the leg's line; track tagged railway=rail, usage=branch | review of 55e60ed1, 2026-12-30 |
| 51.20367, -102.44992 | Portage la Prairie to Yorkton, mile 227.94 | Yellowhead Highway (Hwy 16, with 9 and 10) | CPKC Wynyard Subdivision (narn:706622) | level crossing 4 m from the leg's line; track tagged railway=rail, usage=main | review of 55e60ed1, 2026-12-30 |

Source for every OpenStreetMap entry: the OpenStreetMap API, read for the
review on 2026-12-30 (ODbL, © OpenStreetMap contributors). Transport Canada
inventory: open.canada.ca dataset d0f54727-6c0b-4e5a-aa04-ea1463cf9f4c,
2023 update.

## Crossings the leg drives over that fail a rule by their own place

The leg really crosses the track here, but the federal row does not pass
every rule at its own place, so nothing is attached.

| Place | Leg and mile | Federal row | Why it is not attached | Found |
|---|---|---|---|---|
| Elmer Street at the Millville Industrial Track, Vineland NJ (OpenStreetMap node 103573272) | Carneys Point to Vineland, mile 33.9 | fra:586343B, Elmer Street, lights, 1 train a day | The row names its road ELMER STREET (route field LS, a local street). The map's level crossing, OpenStreetMap node 103573272, is on Elmer Street, way 11612849 (highway=residential, one-way; no alt_name, old_name or route that adds another name). The leg's lane segments end at mile 33.8 on Landis Avenue, way 1374051785 (name Landis Avenue, alt_name West Landis Avenue, no ref), the leg's last named way. Mile 33.9 lies past it, so the leg's road there is only its own highway field, US-40, and the name ELMER STREET finds nothing to match. This is a gap in the leg's way list, not in the matching rule: the archived line's last 0.2 mi follows a street no lane segment names. | review of 54f24218, 2026-12-30 |

## Federal rows with no level crossing on the map

A federal row at grade blocks only where OpenStreetMap has a level crossing
node within 60 m of it (brief 04, from 2026-12-30). These rows have none.
Each sits on track that OpenStreetMap tags `railway=disused`, so it is
already kept as out of use and never blocks. The rule removes no crossing
that blocked. Read from the planet file of 2026-12-21.

| Place | Leg and mile | Federal row | Why it does not block |
|---|---|---|---|
| 40.59194, -99.86143 | Colby to Lexington, mile 127.75 | fra:077273J, US-283 / Smith Avenue, 1 train a day | No level crossing within 60 m; the track is way 14102655, tagged disused. |
| 40.74733, -100.72408 | North Platte to Colby, mile 26.71 | fra:077366D, US-83 / Blue Star Memorial Highway, 2 trains a day | No level crossing within 60 m; the track is way 834037791, tagged disused. |
| 41.11694, -78.73181 | Johnstown to DuBois, mile 83.62 | fra:148682Y, SR 4017 / Shaffer Road, 2 trains a day | No level crossing within 60 m; the track is way 1359777431, tagged disused. |

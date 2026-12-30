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
| Elmer Street at the Millville Industrial Track, Vineland NJ (OpenStreetMap node 103573272) | Carneys Point to Vineland, mile 33.9 | fra:586343B, Elmer Street, lights, 1 train a day | The row names Elmer Street, and the leg's road there is stored as US-40 with no Elmer Street name, so the road does not match. | review of 54f24218, 2026-12-30 |

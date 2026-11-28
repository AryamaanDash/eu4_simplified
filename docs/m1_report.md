# M1 report: Central Europe 1750 vertical slice

![A war in progress: occupation stripes, a siege bar over Krakow, the war score panel](screenshots/m1_war.png)

## What is in the slice
- **Scenario**: the 1750 map (383 provinces, 41 countries). Nine countries are simulated and
  playable: Prussia, Austria, Saxony, Bavaria, Hanover, Poland-Lithuania, Württemberg,
  Hesse-Kassel, Mecklenburg. The other 32 are inert scenery: impassable, no AI, no diplomacy.
- **Clock**: one tick per day; the economy and most AI decisions run monthly, diplomacy
  quarterly, army operations every 5 days. Five speeds (0.5 / 1 / 2 / 5 days per second and
  "as fast as possible"); the campaign stops at 1912.
- **Economy**: taxes from population × trade good × tax rate × efficiency, army upkeep with
  an over-force-limit penalty, administration cost, loans (automatic when the treasury goes
  negative), bankruptcy, manpower pools.
- **Military**: recruitment queues, marching along the province graph (terrain-weighted),
  supply limits and attrition, daily battles with frontage, artillery back rows, terrain,
  dice, morale, pursuit and retreats, occupation of open provinces and sieges of forts,
  reinforcement and morale recovery.
- **Diplomacy and war**: opinion with named terms, alliances, rivals, fabricated claims,
  declarations with or without a casus belli, calls to arms, war score (occupation, battles,
  war goal), war exhaustion, peace deals (cede provinces, gold, white peace) with an
  acceptance formula shown to the player, truces, aggressive expansion.
- **AI v0**: budgets, stationing within supply limits, alliances, claims, war declarations,
  operations (concentrate, attack weaker armies, besiege, recover, fall back), peace.
  Every decision is a scored choice with named terms (`F9` in the client;
  `sim-cli explain` headless).
- **Save/load**: versioned, zstd-compressed postcard; a definitions hash warns when the data
  files changed.
- **Client**: start screen, top bar, tabs (Province, Army, Realm, Diplomacy, Wars), peace
  negotiation with a live acceptance breakdown, request dialogs, event log, AI inspector,
  saves; political, diplomatic and military map modes; occupation stripes; army counters,
  routes, battles and sieges; borders, shading and labels update after conquests.

## Acceptance criteria (docs/plan.md §4, M1)

| # | Criterion | Result |
|---|---|---|
| 1 | `sim-cli validate` passes; map check has 0 errors | ✅ `mapgen build` validation OK; `sim-cli validate` OK |
| 2 | Same seed and commands → identical monthly hashes; save at 1760 / load / continue equals uninterrupted run | ✅ tests `same_seed_same_monthly_hashes`, `save_load_continue_equals_uninterrupted` (1760 → 1770). Cross-platform (macOS arm64 vs Linux x86_64) is a CI job that has **not run yet** (no remote) |
| 3 | 100 seeds × 50 years: 0 violations, ≥ 1 war per run, no war > 15 y, < 10% bankrupt country-decades, no > 60% owner in > 10% of seeds, not always the same winner | ✅ 0 violations; 3.79 wars/run; longest 5.7 y (median 1.1 y); 0.0% bankrupt; 0% dominated; biggest gainer Austria 52, Prussia 47, Saxony 1 |
| 4 | 50 slice years headless in < 5 s | ✅ 0.22 s (0.012 ms/tick) |
| 5 | As Prussia: raise an army, declare war on Saxony with a fabricated claim, win battles, besiege, get a province ceded; AI declares its own wars | ✅ scripted through the real command API in `scripted_prussia_can_take_a_saxon_province`: Saxony cedes land in 3 of 5 seeds (lost in 2: Austria and Poland join Saxony). AI wars begin before 1770 in 100/100 seeds. **Not yet verified by hand in the client.** |
| 6 | Fun gate (2 hours of play; ≥ 3 meaningful decisions) | ⏳ yours to judge |

Client: 59–60 fps (vsync-capped) with about 1.3 ms CPU per frame; at speed 5 it simulates
roughly 37,000 days per second.

## How the AI was tuned (from batch runs)
Each change was driven by `sim-cli batch` and `sim-cli explain` output:
1. Armies stacked in one province died of attrition → peacetime stationing within supply
   limits; recruits go where there is spare supply.
2. Austria attacked on day one → data-driven truces for 1745/1748 treaties and an
   "army not mobilized" term.
3. Treasuries ballooned → upkeep doubled (peace roughly balanced, war in deficit), savings
   fund larger armies, taxes cut only when rich and at target strength.
4. Austria won ~90% of seeds → peace demands limited to contiguous/claimed land, a scaled
   "stronger rival at our back" term, Prussian discipline (data), winners wait a year
   before dictating terms. Result: Austria 52 / Prussia 47.
5. Peace with a small war leader was impossible while its allies were large → peace is
   judged on the *individual* war score of the two signatories (EU4-like).

## Deliberate simplifications and known gaps
- No zones of control, winter, river crossings or navies yet (planned for M2).
- AE only lowers opinion; coalitions arrive in M2.
- Population, goods, terrain and forts are generated estimates (confidence C) in
  `data/history/1750/provinces.csv`; country setup values are judgement calls (B).
- The scripted acceptance test plays a simple strategy; manual play in the client has only
  been checked through screenshots so far.
- Frame-time benchmarks need a visible window (macOS throttles background windows).

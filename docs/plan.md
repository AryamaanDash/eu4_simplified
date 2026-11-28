# Grand Strategy 1750–1912: Implementation Plan

Working title: **"Age of Powers"** (placeholder). Repo: `/Users/aryamaandash/GitHub/eu4_simplified`, currently empty.

## 0. Context and decisions

You want a single-player, real-time-with-pause grand strategy game for macOS covering 1750–1912. It should be simpler than EU4, with depth coming from a few interacting systems: military, economy and diplomacy. This document is a plan for review, not code.

**Decisions you made:**
| Decision | Choice |
|---|---|
| Tech stack | Rust. A deterministic `sim` crate, plus a client built on eframe (egui on top of wgpu), with a custom wgpu map renderer |
| Licensing | Keep the game's license open. Geometry is built only from public-domain Natural Earth. 1750 ownership is authored by hand. GPL maps are used only for visual reference and are never copied |
| Campaign length | About 15–20 hours of play |
| First slice | Central Europe, 1750 |

**Assumptions (smaller defaults I chose; tell me if any are wrong):**
- Start date is 1 Jan 1750 and the game ends 1 Jan 1912. There is no win condition. At the end you get a score and a "Great Power" ranking.
- Apple Silicon (aarch64) is the primary target. An x86_64 or universal build is optional. The sim also builds and runs headless on Linux CI.
- **There are two currencies: Money and Manpower.** There are no monarch points or mana. Diplomatic capacity is a third, slot-based limit. Every action draws on the same treasury, so systems compete with each other. This is the main source of interacting decisions.
- There are no characters, generals or rulers, as specified. Army quality comes from technology, drill, and the maintenance slider.
- Cut for v1: no Holy Roman Empire mechanic, no religious mechanic beyond an unrest modifier, no personal unions, no estates, no trade-node graph. German minor states are merged into about 12 states.
- Data formats: **CSV** for large tables (provinces, countries) so you can edit them in a spreadsheet, and **TOML** for definitions (technologies, units, buildings, goods, events). Unknown fields are rejected.
- Money is called "crowns". All names and text are original. Nothing comes from Paradox.
- I am not a lawyer. The licensing notes below are my reading of the sources' own license statements.

### Honest scope assessment
- The full feature list is roughly **9–15 months of solo, full-time-equivalent work**. About 25–30% of that is map and historical data authoring, not code. The vertical slice (M1) is about 4–6 weeks.
- What is too ambitious, and the simpler version I recommend:
  - **EU4-style trade nodes.** Replace them with about 10 regional markets plus a "trade focus" choice.
  - **Naval combat micro.** Replace it with fleets that take three actions in a sea zone: blockade, transport, or fight. Naval battles use the land battle formula without terrain.
  - **Detailed rebel factions.** Use three rebel types.
  - **Hand-drawing about 1,100 world provinces.** Use modern admin-1 units, merged or split, plus Voronoi cells for sparse regions.
- What you give up: some EU4 flavor, such as the HRE, trade-steering micro, and dynastic play. In return, each remaining mechanic carries more weight, and a new player can learn the game in 30 minutes.

---

## 1. Design document

### 1.1 Core loop (what a new player learns in 30 minutes)
1. Your country earns **money**: taxes plus trade, minus upkeep. It also regenerates **manpower**.
2. You spend money on four competing uses: the **army and navy**, **buildings**, **research** (a budget share), and **stability**.
3. You use diplomacy to find **allies** against your **rivals**. Then you gain a **casus belli** and fight **wars** for war goals, using armies that move, need **supply**, fight **battles**, and take **forts**.
4. Conquest raises **aggressive expansion (AE)**. Neighbors who fear you form **coalitions**, and new land causes **overextension** and **unrest**.
5. Over the 1800s, **industrialization**, which depends on coal, iron and factories, changes who can afford modern armies. **Nationalism** first breaks up multi-ethnic empires and then unifies fragmented peoples.

### 1.2 Time step and pacing
- **Tick = 1 day.** Movement, battles, sieges and attrition update daily. The economy, unrest, diplomatic decay and AI budget update **monthly**. AI strategy updates **quarterly**. Demographics, technology diffusion and AE decay update **yearly**.
- Speeds, in game days per real second: 1 = 0.5, 2 = 1, **3 = 2 (normal)**, 4 = 5, 5 = as fast as possible (target ≥ 50 days/s).
- Estimate: 162 years is 59,170 days. At speed 3 that is about **8.2 hours unpaused**. Players pause, and they slow down during wars and speed up in peace, so a typical campaign is **15–20 hours**. About 6–7 real minutes per game year feels right: a war lasts 2–6 years, or 15–40 minutes.

### 1.3 Map
- **Provinces.** Each province has an ID, a terrain (plains, forest, hills, mountains, marsh, desert, steppe, jungle, arctic), and flags for coastal and river. It also has a **population** (one number, in thousands), a **trade good**, an owner, a controller, culture, religion, buildings, fort level, and devastation.
- **Sea zones** are separate graph nodes. **Straits** are manual adjacencies, for example Øresund, Bosporus, Gibraltar and Dover.
- **Uncolonized** land provinces have a native population and native hostility but no owner.
- **Regions** are groups of about 5–15 provinces. They are used for AI fronts, markets, colonial regions and labels.
- **Map modes:** Political, Economic (income per province, or industrialization as a heat map), Diplomatic (relations, allies, rivals, AE, coalition and subjects relative to the selected country), and Military (forts, supply limits, occupation, armies). A terrain underlay is always shown.
- **Navigation:** pan with drag or WASD, zoom with the wheel or pinch on the trackpad (Mac-native). Labels change with zoom level: country names when zoomed out, province names when zoomed in.

### 1.4 Economy
**Goods (8):** grain, livestock, timber, textiles, cash crops (sugar, tobacco, cotton, tea and spices combined), iron, coal, and **manufactures**. Coal only becomes valuable once industrial tech is high enough.

Monthly formulas (all constants are tunables in `data/defines.toml`):
```
output_p        = pop_p × base_yield(good, terrain) × tech_yield(owner) × building_mult_p × (1 − devastation_p)
value_p         = output_p × price(market(p), good)
tax_income_c    = Σ_p value_p × tax_rate_c × control_p          // control: 1.0 core, 0.5 recently conquered (decays to 1.0 over 10 yrs), 0.25 colony
trade_income_c  = Σ_m market_value_m × TRADE_CUT × share_c,m    // share = trade_power_c,m / Σ trade_power; trade power = ports + merchant fleet + "trade focus" bonus; blockades cut share
price(m, g)     = base_price_g × clamp((demand_m,g / supply_m,g)^0.5, 0.33, 3.0)
demand_m,g      = Σ pop × per_capita_demand_g(era)              // manufactures & cash-crop demand grow with time and industry
expenses_c      = army_upkeep × maint_slider + navy_upkeep × maint_slider + building_upkeep + interest + colonist_cost + research_budget
```
- **Tax rate** has three levels: low, normal and high. High gives more money but adds unrest and a slow loss of stability.
- **Debt.** You can take loans when the treasury is negative. The interest rate is `base_rate + 1% per existing loan`, minus a reduction from economic technology. When interest exceeds 40% of income, the country goes **bankrupt**. Bankruptcy cancels half the debt, sets stability to −3, and blocks loans for 5 years. The AI should rarely reach this.
- **Buildings** (each has a cost, build time, upkeep and tech requirement, so building one is an investment decision):
  - Farm estate: +25% yield for food goods
  - Workshop, later Factory: converts local raw goods into manufactures
  - Mine: +50% iron or coal
  - Port/Dockyard: trade power and ships
  - Fort, levels 1–4
  - Barracks: +manpower
  - Railway: movement, supply, +10% output, and needs Industry tech
- **Industrialization.** A Factory makes `manufactures = inputs × factory_efficiency(industry_tech)`. Inputs are coal plus iron (or textiles), which can be produced at home or bought on the market. **Industrial capacity** (IC) is the national total of factory output. It drives three things:
  1. Army equipment: from the 1840s, modern units' upkeep is reduced by up to 40% for high-IC countries.
  2. Late units: ironclads, breech-loaders and heavy artillery need IC above set thresholds.
  3. Railways.
  The result is that a coal-rich mid-sized country can overtake a larger agrarian empire, without any scripting.
- **Player decisions:** tax level, maintenance sliders, research share, what and where to build, taking loans, and choosing a trade-focus market.

### 1.5 Military
- **Units are regiments of 1,000 men.** Types:
  - Infantry
  - Cavalry
  - Artillery
  - Irregulars (cheap, for colonial or native use)
  Late-era upgrades are applied automatically through technology, not built as separate units.
- **Manpower.** `max_mp = Σ pop_p × MP_FACTOR × conscription_law`. It regenerates to the maximum over about 10 years. There are three conscription laws: professional, standard and mass levy. Mass levy is unlocked by a post-1790 tech. It gives large manpower but adds unrest and costs stability. This is the "levée en masse" decision.
- **Force limit.** This is the soft cap on regiment count, based on population plus admin tech. Upkeep doubles above the cap.
- **Movement.** Daily progress along the province graph. `days = base_days(terrain) × river_crossing × (railway ? 0.4 : 1)`. Pathfinding uses A* over the adjacency graph, respecting military access.
- **Supply:**
  ```
  supply_limit_p = (pop_p / 25 + 3) × terrain_supply × (owned_or_allied ? 1.5 : 1) × (railway ? 2 : 1) × winter_mod (north of ~50°N, Dec–Feb: 0.6)
  attrition/month = 1% + 1% per 25% over supply limit (cap 10%), ×1.5 in hostile territory
  ```
  This is the counterweight to doomstacks.
- **Battles** are auto-resolved over several days. There is no tactical screen.
  ```
  frontage = combat_width(mil_tech)          // 15 → 40 regiments over the era; extra regiments are reserves that replace losses
  dmg/day (to enemy strength) = Σ front_regiments × BASE_LETHALITY × unit_power(type, mil_tech) × terrain_mod × discipline(maint) × (0.75 + 0.1 × d6)
  morale_dmg = dmg / enemy_strength × MORALE_K + 0.01/day
  end: side's morale ≤ 0 → retreats to friendly adjacent province (or is destroyed if surrounded)
  ```
  Defenders get +1 terrain step in hills, mountains, forest and marsh, and +1 when the attacker crosses a river. Artillery fires from the back row. Cavalry gives pursuit casualties to the losing side when it retreats.
- **Sieges and occupation.** Forts have levels 0–4. A province with no fort is occupied after 10 days of uncontested presence. With a fort:
  - Monthly siege roll: `progress += d12 + artillery_bonus (up to +5) + blockade_bonus (+2 if coastal & blockaded) − fort_level × 2`
  - The fort falls when progress reaches 20.
  - Forts have **zones of control**: enemy armies cannot move through a fortified province's neighbors without besieging it. This makes forts strategically meaningful.
- **Navies.** Ship classes progress by era:
  - Line ships, then steam-line, then ironclads, then dreadnoughts
  - Frigates and cruisers
  - Transports
  A fleet in a sea zone can blockade, transport, or fight. **Blockade %** = blockading strength divided by the defender's naval strength in that zone. Blockade cuts trade share and supply, adds war score, and speeds coastal sieges.
- **Military technology eras.** Each era changes `unit_power`, combat width, fort strength or movement:
  - Line infantry (1750)
  - Light infantry and divisional artillery (around 1780)
  - Corps system and mass conscription (around 1795)
  - Percussion rifles (around 1840)
  - Railways (around 1850)
  - Breech-loaders (around 1865)
  - Smokeless powder and quick-firing guns (around 1885)
  - Machine guns and heavy artillery (around 1900)
- **Player decisions:** army composition and size compared with income, splitting or concentrating armies (frontage against supply), where to build forts, which forts to besiege or bypass, conscription law, maintenance slider (morale against money), and when to stand down the army.

### 1.6 Diplomacy
- **Opinion** ranges from −200 to +200. It is the sum of modifiers with decay: border friction, a shared rival (+), being rivals (−), AE (−), alliance (+), past wars (−), "improve relations" (+), and insults (−).
- **Diplomatic slots** = 2 + admin_tech / 3. Alliances, guarantees and subjects each use a slot. Exceeding the limit costs stability. This forces a real choice of friends.
- **Rivals.** Each country picks up to 3 rivals among comparable-power countries within range. Having a rival gives a casus belli (CB) and a small bonus to power projection.
- **Actions:** alliance, guarantee, military access, improve relations (the diplomat is busy for 6 months), fabricate claim (costs money and 12 months, with a 10% chance of getting caught and an opinion hit), insult, demand subject status, annex a subject (after 10 years with opinion ≥ 100), and declare war.
- **Casus belli:**
  - Claim (fabricated)
  - Core reclaim
  - Rival humiliation
  - Colonial conflict
  - Unification (needs nationalism)
  - Independence (subject or rebel)
  - Coalition
  - No CB: −2 stability and double AE
- **War goals:**
  - Conquer the claimed province(s)
  - Humiliate
  - Make subject
  - Release a nation
  - Independence
  - Unify
- **War score** runs from −100 to 100:
  ```
  occupation_ws = 100 × Σ value(occupied enemy provinces)/Σ value(all enemy provinces)
  battle_ws     = Σ battle_value (scaled by casualties relative to army size), capped at 40
  goal_ws       = +1/month while holding war goal (cap 25), −1/month while enemy holds it
  blockade_ws   = up to 10
  ```
  **War exhaustion** grows from casualties, occupation and blockades. It lowers stability, adds unrest and lowers income. It is what ends wars.
- **Peace terms** each cost war score:
  - Take province: `100 × value_p / Σ value_enemy × 1.0`
  - Reparations: 10% of income for 10 years, costs 10
  - Humiliate: costs 10
  - Release a nation
  - Make subject
  - Annul treaties
  **Acceptance** (both AI and player offers):
  ```
  accept if  cost ≤ war_score + 1.5 × own_war_exhaustion + hopelessness(projected strength ratio) − stubbornness(10, +10 if capital not occupied)
  ```
- **Truces** last 10 years. Breaking one costs −3 stability, double AE, and allies refusing to join.
- **Aggressive expansion:**
  ```
  AE_add(country k) = value_p × cb_mult (claim 0.75, no-CB 2.0, independence 0) × proximity(k) × (1.5 if same culture group) × (1.25 if same religion)
  proximity = 1.0 for neighbors, falling to 0 at ~8 graph hops; AE decays 2/year (+stability bonus)
  ```
  A country joins a **coalition** against the target if `AE ≥ 50` and the target has at least 0.6× its own power. Coalition members share a defensive pact against the target. The strongest member may declare a coalition war when the coalition's total power exceeds 1.3× the target plus its allies.
- **Overextension.** **Administrative capacity** = base + admin tech + stability. Provinces beyond capacity (counted as uncored conquests, weighted by population) cause unrest, lower tax control and add AE decay. Conquests become cores after 10 years.

### 1.7 Supporting systems (minimal)
- **Technology.** Three tracks: Military, Industry and Administration. Each has about 15 levels, roughly 10.8 game-years per level at the historical pace.
  ```
  monthly_research = research_budget_share × income × efficiency
  cost(level) = base × 1.15^level × (1 + 0.1 × years_ahead_of_historical_date) × (1 − 0.05 × neighbors_with_tech, max −30%)
  ```
  The "ahead of time" penalty and diffusion discount keep pacing plausible without scripting. Medicine (quinine) sits in the Industry track around level 8, about 1850. It unlocks colonization of the African and Southeast Asian interior.
- **Stability** ranges from −3 to +3. It affects income, unrest and AE decay. You can raise it by spending money, with a cost that scales with country size. It drops from bankruptcy, war exhaustion, high tax, events, breaking truces and exceeding diplomatic slots.
- **Unrest** per province:
  ```
  unrest = BASE − 1×stability + tax_mod + war_exhaustion/4 + (non-accepted culture: 2, ×(1 + awakening/50)) + overextension + recently_conquered(3) − garrison(2 if army present)
  revolt_progress += max(0, unrest − 5) each month; at 100 → rebel army spawns (size ∝ local pop)
  ```
  There are three rebel types: **Peasant** (they want lower tax and stability), **Separatist** (they want independence or to join their kin), and **Revolutionary** (they want a government change, available after 1789). Rebels occupy provinces, and if they hold enough war score their demands are enforced.
- **Nationalism.** Each culture has an **awakening** value from 0 to 100. It rises from:
  - Literacy, driven by Industry and Admin tech
  - Foreign occupation
  - A spillover once a revolution has happened anywhere in its culture group
  - Neighbors of the same culture unifying
  High awakening multiplies separatist unrest in foreign-ruled provinces. It also unlocks the **Unification CB** for the largest state of a fragmented culture against other same-culture states. German and Italian unification can happen, but they are not scripted.
- **Colonization.**
  - Colonist slots come from Admin tech and the number of ports.
  - You can colonize uncolonized provinces next to owned land, or within a naval range of your ports.
  - A colony costs money monthly for about 18 months and can be hit by native uprisings.
  - Colonies have low control.
  - When a colonial region has 5 or more provinces, it becomes a **Colony subject** with **liberty desire**. Liberty desire rises with colonial population, taxes and overlord weakness. Above 50, the colony may revolt with foreign backing, which makes an American-style revolution plausible.
- **Subjects.** Two types: Vassal and Colony. A subject pays 10–25% of its income, joins the overlord's wars, and has liberty desire. The overlord can annex it.

### 1.8 AI
The AI has four layers. All are utility-based, with every score broken down into named terms so it can be inspected.

| Layer | Cadence | Decides |
|---|---|---|
| Strategic | quarterly | Threat assessment, rivals, which allies to court, long-term goals ("expand into region R", "contain X") |
| Economic | monthly | Budget split, target army size (from threat × income), buildings ranked by payback, loans (only in war or to fix a short-term gap) |
| War | monthly | Whether to declare war and against whom, when to call allies, whether to accept peace or what to offer |
| Operations | every 5 days | Army assignment to fronts, targets (enemy army, siege, defend), retreat, merging and splitting by supply |

- **War declaration.** For each candidate target with a CB:
  ```
  expected_power(side) = Σ members (army_strength × p_join(member)) where p_join uses ally relations, their own war state, and distance
  utility = gain(provinces, rival_humiliation) − cost(expected losses, AE, war exhaustion, bankruptcy risk) − risk × max(0, 1.2 − power_ratio)
  declare if utility > threshold(personality) and not already in a war, stable, solvent
  ```
- **Personality** is set per country in data: aggression, risk tolerance, and builder vs. warmonger. It varies outcomes without scripting.
- **Debugging and inspection:**
  - Every decision emits a `DecisionRecord {tick, country, layer, kind, candidates:[{option, score, terms:{name→value}}], chosen}`. Records go to a ring buffer per country. In headless mode they are also written as JSONL.
  - **In-game AI inspector** (F9): for any country it shows current goals, the budget plan, the war evaluation table with term breakdowns, army assignments drawn on the map, and peace acceptance math in the peace dialog.
  - `sim-cli explain --save X.sav --country PRU --until 1756-05-01 --layer war` replays to that date and prints the decisions. Determinism makes this reproducible.
  - `sim-cli trace --seed 42 --country AUS` writes a full decision log for one AI country.

### 1.9 Events
- Events are data-driven TOML. Each has:
  - An id
  - A trigger, written as a small predicate tree: `all`/`any`/`not`, `date_after`, `has_tech`, `at_war`, `stability <`, `owns`, `culture_awakening >`, `country_rank <`, `random_monthly` (mean time to happen)
  - Options, each with a list of effects from a fixed vocabulary: add money, stability, unrest, awakening, modifier, spawn rebels, unlock CB, change law
  - A weight for each option, which the AI uses to choose
- There are about 15 events in M2 and about 40 in v1. Examples are conditional, not dated:
  - A "Revolutionary crisis" when a large state has stability ≤ −2, high debt and is after 1780
  - "Railway mania"
  - "Year of revolutions" when the average awakening across several cultures is high
  - Famine
  - Gold rush in a colony
  - An "Opening of a closed country" when foreign naval pressure plus a tech gap exceed a threshold
- Every event carries `historical_note` text, written by us.

---

## 2. Architecture

### 2.1 Stack comparison (summary)
| | Rust (eframe/wgpu + sim crate) | Godot 4 + Rust GDExtension | Swift + SwiftUI/Metal |
|---|---|---|---|
| Apple Silicon performance | Native, excellent | Good | Native, excellent |
| Map rendering | Custom wgpu shader (province-ID texture) | Built in, easy | Metal, more code |
| UI-heavy screens | egui: fast to build, functional look | Strong UI tooling | Best look and feel |
| Headless and determinism | Trivial: the sim is a plain library | The sim is separate, but has binding friction | Fine, but weaker on Linux CI |
| Testability | cargo test, proptest, egui_kittest snapshots | Hard to test UI | XCTest |
| Packaging | cargo-bundle plus codesign | Godot export | Xcode, best |
| Can I build and verify it? | Yes, fully from the CLI | Partly | Yes, but slower |
| Cross-platform | Yes | Yes | No |

**Recommendation:** Rust. Use **eframe** with the wgpu backend for UI, and the map as an `egui_wgpu` paint callback. The tradeoff is that egui looks functional rather than lavish. That is acceptable for clean 2D, and a custom theme closes most of the gap.

### 2.2 Workspace layout
```
eu4_simplified/
  Cargo.toml                 # workspace
  crates/
    sim/                     # NO rendering/UI/IO deps. Deterministic core.
      src/
        lib.rs               # Sim, step(), apply(Command)
        ids.rs               # ProvinceId(u16), CountryId(u16), ArmyId(u32)... newtypes
        calendar.rs          # Date, tick cadences
        rng.rs               # stream-split RNG
        defs/                # immutable definitions loaded from data (Defs)
        state/               # mutable World state (Vec-indexed, no HashMap iteration)
        systems/
          economy.rs market.rs buildings.rs debt.rs
          military.rs movement.rs supply.rs battle.rs siege.rs naval.rs
          diplomacy.rs war.rs peace.rs ae.rs
          tech.rs stability.rs unrest.rs nationalism.rs colonization.rs
          events.rs
        ai/                  # strategic.rs economic.rs war.rs ops.rs records.rs
        commands.rs          # enum Command (the ONLY way player/AI mutate state)
        invariants.rs        # debug checks run monthly
        save.rs              # versioned snapshot + migrations
        hash.rs              # state checksum
    data/                    # loader + validator: CSV/TOML → Defs + initial World
    sim-cli/                 # headless: run, batch, explain, trace, validate, bench
    mapgen/                  # offline map pipeline (Natural Earth → provinces, rasters, adjacency)
    client/                  # eframe app: map renderer, UI panels, input
      src/map/  (renderer.rs, shaders/*.wgsl, labels.rs, modes.rs, camera.rs)
      src/ui/   (topbar, province, country, army, diplomacy, war, peace, budget, ledger, ai_inspector)
  data/
    defines.toml goods.toml terrain.toml units.toml buildings.toml tech/*.toml laws.toml cbs.toml events/*.toml
    cultures.csv religions.csv countries.csv personalities.csv
    history/1750/provinces.csv  history/1750/countries.csv  history/1750/diplomacy.csv
    map/ build/ (generated: province_ids.png, adjacency.csv, provinces_meta.csv, borders.bin)  src/ (authoring inputs)
  tools/qgis/               # QGIS project + styles for authoring
  docs/                     # design.md, data_sources.md (licenses), balance.md
  tests/scenarios/          # small test scenarios
```

### 2.3 Data model (core)
```rust
struct Defs { goods: Vec<GoodDef>, terrain, units, buildings, techs, cbs, events, defines: Defines, provinces_static: Vec<ProvinceStatic> /* geometry meta, adjacency, terrain, coastal */ }
struct World {
  date: Date, rng_seed: u64,
  provinces: Vec<Province>,          // index = ProvinceId
  countries: Vec<Country>,           // index = CountryId; dead countries kept as inactive
  armies: SlotMap<ArmyId, Army>,     // deterministic order (iterate by id)
  fleets: SlotMap<FleetId, Fleet>,
  wars: Vec<War>, relations: RelationMatrix /* dense u16×u16 → Relation */, markets: Vec<Market>,
  cultures: Vec<CultureState>, pending_events: Vec<EventInstance>, ai: Vec<AiState>,
}
struct Province { owner: Option<CountryId>, controller: Option<CountryId>, pop_k: f64, culture: CultureId, religion: ReligionId,
                  good: GoodId, buildings: BuildingSet, fort: u8, devastation: f64, unrest: f64, revolt_progress: f64,
                  core_of: SmallVec<CountryId>, conquered_on: Option<Date>, colony: Option<ColonyProgress>, siege: Option<Siege> }
struct Country { tag: Tag, treasury: f64, loans: Vec<Loan>, manpower: f64, stability: i8, war_exhaustion: f64,
                 tax_level, maint_army, maint_navy, research_share, techs: [u8; 3], research_progress: [f64; 3],
                 conscription: Law, rivals: SmallVec<CountryId>, subjects, overlord, ae_by_country, trade_focus: Option<MarketId>, ledger: Ledger }
enum Command { MoveArmy{..}, Recruit{..}, SetBudget{..}, Build{..}, DeclareWar{..}, OfferPeace{..}, ProposeAlliance{..}, ... }
```
- **Defs are separate from World.** Saves store only the World and the hash of the Defs. A data mismatch triggers a warning.
- **Determinism rules:**
  - No `HashMap` iteration in the sim. Use `Vec`, `BTreeMap`, or slotmaps iterated by ID.
  - Floats are `f64`, using only + − × ÷ and sqrt. Transcendental functions go through the `libm` crate for cross-platform consistency. Fast-math is off.
  - The sim core is single-threaded. Later, the AI may evaluate in parallel with rayon, producing read-only proposals that are applied in country-ID order.
  - **RNG streams:** `rng(system, entity, tick) = ChaCha8::from_seed(hash(seed, system_id, entity_id, tick))`. Adding a random call in one system never changes another system's outcomes. This makes debugging much easier.
  - A state hash (xxh3 over a canonical serialization) is computed monthly and logged.
- **The client talks to the sim only through `Command` and read-only queries.** In M1 the sim runs time-sliced on the main thread, with a budget of 6 ms per frame. If needed, a later milestone moves it behind a `SimHandle` running on its own thread with snapshot publishing.
- **Save and load.** A save is a header (`magic, save_version, game_version, defs_hash, date, seed`) followed by a zstd-compressed `postcard` serialization of `SaveV{n}`. Migrations are explicit: `migrate_v1_to_v2(SaveV1) -> SaveV2`. A golden save from each released version is kept in `tests/saves/` and must keep loading. `sim-cli save-to-json` exists for debugging.
- **Replay files** store the seed plus the timestamped command log. They are used for bug reports and AI debugging.

### 2.4 Map rendering
- The pipeline outputs a **province-ID raster**: a 16-bit ID stored in RG8, about 8192×3400 in Miller projection, with the map cropped at roughly 72°N to 56°S. It also outputs province metadata and **border polylines** traced from the raster and smoothed.
- Shader:
  1. Sample the ID texture with nearest filtering.
  2. Look up the color in a 1D palette texture that has one entry per province. The palette is rewritten when ownership or map mode changes, which costs under 1 ms.
  3. Blend with the terrain underlay.
  Borders are drawn as anti-aliased line meshes (tessellated with lyon) of three kinds: country, province (fades with zoom), and coast.
- **Labels.** For each country, find the largest connected province cluster, fit the principal axis of its pixel centroids, and draw text along it with size proportional to extent. Labels are recomputed on ownership change. Text is rendered with egui fonts or glyphon.
- Armies are drawn as unit counters (flag plus strength) at province centers. Sieges and battles use icons.

---

## 3. Map and historical data pipeline

### 3.1 Sources and licenses
I checked these on 2026-11-27 against each source's own page.

| Source | Use | License (as stated) | Status |
|---|---|---|---|
| **Natural Earth** 10m land, coastline, lakes, rivers, **admin-1 states/provinces** | Base geometry | "All versions of Natural Earth raster + vector map data … are in the public domain." | ✅ Confirmed. Ship it freely. Attribution is courteous, not required |
| **aourednik/historical-basemaps** | Visual reference only for 1715, 1783 and 1800 borders | GPL-3.0 (the LICENSE file is GPL v3) | ✅ Confirmed. The index has years **1700, 1715, 1783, 1800, 1815, 1878, 1880, 1900, 1914 and no 1750**. The README calls it a work in progress with approximate borders. **Not copied into our data** |
| **CShapes 2.0** | Not used (it starts in 1886) | CC BY-NC-SA 4.0 | ✅ Confirmed. Non-commercial, so **avoid** |
| **Maddison Project 2023** | Rough GDP per capita, to calibrate relative wealth | CC BY 4.0 | ✅ License confirmed. ⚠️ Not confirmed which countries have 1750 values. Attribute in credits |
| **Wikidata** | Names, capitals, coordinates, founding and dissolution dates | Structured data is CC0 | ✅ Confirmed |
| **HYDE 3.3** gridded population | Population by region in 1750 | ⚠️ **Could not confirm.** The datasets page states no license, and the repository record blocked automated access | ❌ Do not use until you check the record by hand. Fallback: hand-estimated population from general historical demography, marked low confidence |
| Wikipedia, history books | Fact checking (who owned what in 1750) | Text is CC BY-SA. Facts themselves are not copyrightable | Read for reference only. Never copy text |

**Legal position (not legal advice).** Ownership facts, such as "Silesia was Prussian in 1750", are not copyrightable. Geometry traced from a GPL map would arguably be a derivative work. So all province shapes come from Natural Earth polygons, either merged, or split by lines we draw ourselves. The GPL layer may sit in QGIS as a semi-transparent reference, but we never snap to it, import it, or trace it vertex by vertex. `docs/data_sources.md` records all of this.

### 3.2 Province creation
> **Update (pre-M1):** modern admin-1 units proved too coarse for 1750 (Germany and Poland
> have only 16 each), and finer open boundary sets carry mixed licenses (ODbL share-alike,
> CC BY-SA). The pipeline now uses **hand-authored 1750 country outlines + province seeds
> (Voronoi within each country)** on Natural Earth coastlines. Details: `docs/map_data.md`.
> The steps below describe the original admin-1 approach and are kept for reference.

1. **Base cells.** Natural Earth admin-1 polygons, about 4,600 worldwide, clipped to land and minus major lakes.
2. **Authoring table** `data/map/src/province_def.csv`: `province_id, name, admin1_codes (list) | custom_ref, region, terrain_override`.
   - **Merge:** list several admin-1 codes. This is the common case in Europe, India and China.
   - **Split:** `custom_ref` points to a polygon in `data/map/src/custom_splits.geojson`, drawn in QGIS. It is used where modern units cut across historical regions, for example Silesia, Alsace-Lorraine, Savoy and Pomerania.
   - **Sparse regions** (Siberia, the Canadian interior, the Sahara, Amazonia, Australia): `mapgen voronoi --region R --cells N` generates seeded Voronoi cells clipped to land, with seeds along rivers and coasts.
3. **`mapgen build`** (Rust, using the geo, geojson, shapefile and image crates):
   1. Assemble polygons.
   2. Project to Miller.
   3. **Rasterize to the ID texture.** The raster is the source of truth from this point on.
   4. Extract borders.
   5. Compute centroids, area and coastal flags.
   6. **Compute adjacency from the raster:** two IDs are adjacent if they share at least `MIN_SHARED_PIXELS` border pixels. Sea zones work the same way.
   7. Merge `straits.csv` manual adjacencies.
   8. Write `data/map/build/*`.
   Raster adjacency avoids the sliver and gap problems of polygon topology.
4. **Sea zones** are hand-drawn polygons in `sea_zones.geojson`, about 200 worldwide, and get the same rasterization.
5. **Automated error checks** (`mapgen check`, which fails CI). Each issue goes to `build/errors.png`, an overlay that highlights the problem pixels, and to a text report:
   - Unassigned land pixels
   - Provinces smaller than N px
   - Non-contiguous provinces (allowed only with `allow_exclave=true`)
   - Provinces with no neighbors
   - Coastal flag mismatches
   - Asymmetric adjacency (impossible by construction, but asserted)
   - Sea zones not connected to the ocean graph
   - Duplicate names
6. **Corrections** are made only in `province_def.csv`, `custom_splits.geojson` or `straits.csv`, never in the build outputs. A snapshot test on the adjacency count and hash catches accidental changes.
7. **Stable IDs.** IDs are assigned in the def file and never renumbered. Removed provinces are tombstoned.

### 3.3 1750 history data
- `history/1750/provinces.csv`: `id, owner, controller, culture, religion, pop_k, good, fort, buildings, cores, confidence, source, note`.
- `history/1750/countries.csv`: `tag, name, capital, gov_type, culture, religion, techs, treasury, army (regiments by type), personality, confidence, source`.
- `history/1750/diplomacy.csv`: alliances, subjects, rivals and truces at the start.
- **Marking approximation.** `confidence` is A (well-documented), B (reasonable estimate), or C (rough guess or invented to fill a gap). `source` names a book or reference, or "estimate". `mapgen`/`data validate` prints a confidence summary. The in-game province tooltip shows "≈" for B/C values, and there is a "Historical accuracy" note in the menu.
- **Values that can be approximated:**
  - Population: from regional totals split by area and terrain, with A/B confidence in Europe and C elsewhere
  - Trade goods: plausible for the region
  - Fort levels
  - Starting armies: scaled from known army sizes where known, otherwise from population
  - Buildings
  - Natives
  - Exact borders at province resolution: B overall
- **Values that must be right** (A, checked by hand): who owns the major regions, capitals, the great powers' alliances in 1750, and colonial footholds.

### 3.4 Realistic v1 counts
- **About 1,100 land provinces plus about 200 sea zones.**

  | Region | Land provinces |
  |---|---|
  | Europe | ~400 |
  | Middle East and North Africa | ~120 |
  | South Asia | ~120 |
  | East Asia | ~140 |
  | Southeast Asia | ~60 |
  | Americas | ~170 |
  | Sub-Saharan Africa | ~90 |

  More detail would cost authoring time without adding decisions.
- **About 120–140 countries.** All are technically playable. About 25 are designed and tested as good starts, including:
  - European powers: Britain, France, Spain, Portugal, Netherlands, Austria, Prussia, Russia, Sweden, Denmark
  - Other major states: Ottomans, Persia, Qing, Japan, Marathas, Mughals
  Uncolonized provinces with natives cover the North American interior, Australia and much of the African interior.
- The **slice (M1)** uses about 90 provinces and 9 countries.

---

## 4. Milestones

### M0: Skeleton and map spike (about 1 week)
- Cargo workspace, CI (GitHub Actions on macOS arm64 and Linux: fmt, clippy -D warnings, test), `rust-toolchain.toml`, and the crates in §2.2 as stubs.
- **Map spike.** Turn Natural Earth admin-1 for Central Europe into an ID raster, then into a window with pan and zoom and political colors.
- **Acceptance:**
  - `cargo run -p client` shows Central Europe with randomly colored provinces, smooth pan and zoom at 60 fps, and a hover tooltip with the province ID.
  - `cargo test` is green in CI.

### M1: Central Europe vertical slice (detailed, about 4–6 weeks)
> **Status:** implemented; results and deviations in `docs/m1_report.md`. The slice uses the
> full 1750 Central Europe map with nine active countries; the rest is inert scenery.

**Scope:**
- About 90 provinces: the Holy Roman Empire area, Bohemia, Silesia, Prussia including East Prussia (a test exclave), western Poland-Lithuania, Hungary's west, and Denmark's south.
- 2 Baltic sea zones, drawn but with no fleets in M1.
- 9 countries: Prussia, Austria, Saxony, Bavaria, Hanover, Poland-Lithuania, Württemberg, Hesse-Kassel, Mecklenburg.
- The map's outer edge is impassable.

**M1.1 Sim foundations** (`crates/sim`)
- `ids.rs`: newtypes. `calendar.rs`: `Date{y,m,d}` with a fixed 365-day year (no leap days, for simplicity) and `is_month_start`.
- `rng.rs`: the stream-split ChaCha8 described in §2.3. `hash.rs`: state checksum.
- `lib.rs`: `Sim::new(defs, world)`, `Sim::step()`, which advances one day:
  1. Apply queued commands, sorted by `(tick, country_id, seq)`.
  2. Run the daily systems.
  3. On the 1st of the month, run the monthly systems.
  4. Every quarter, run AI strategy.
- `commands.rs`: MoveArmy, Recruit{province, unit_type}, DisbandRegiments, SetTax, SetMaintenance, TakeLoan, RepayLoan, DeclareWar{target, cb, goal}, OfferPeace{war, terms}, RespondPeace, ProposeAlliance, RespondAlliance, FabricateClaim.
- `invariants.rs`, active in debug builds: treasury is finite, manpower ≥ 0, every army is in a valid province, controllers are valid, no unit has a negative strength.

**M1.2 Data and validation** (`crates/data`)
- Load `defines.toml`, `goods.toml` (grain, livestock, textiles and iron only in M1), `terrain.toml`, `units.toml` (infantry, cavalry, artillery), `cbs.toml` (claim, no-CB), `countries.csv`, `history/1750/*.csv`, and the map build outputs.
- Validation:
  - serde `deny_unknown_fields`
  - Referential integrity (every referenced ID exists)
  - Each country's capital is owned by it
  - Every land province has an owner or is uncolonized
  - Starting armies stand in provinces their owner controls
- `sim-cli validate data/` prints errors as `file:line: message` and exits non-zero on failure.

**M1.3 Map pipeline for the slice** (`crates/mapgen`)
- Implement `build` and `check` from §3.2, limited to a bounding box.
- Author the `province_def.csv` merges for about 90 provinces and about 5 custom splits.
- Outputs: ID raster, adjacency, centroids and borders.

**M1.4 Economy v0.** Monthly tax from `pop × yield × price × tax_level`, with fixed prices in M1. Army upkeep and the maintenance slider. Treasury. Loans with interest. Bankruptcy. A ledger of income and expense lines.

**M1.5 Military v0:**
- Manpower pool and regeneration.
- Recruiting regiments takes 60 days and costs money and manpower.
- Merge and split armies.
- A* movement with terrain costs.
- Supply limit and monthly attrition, with no winter in M1.
- Daily battle resolution as in §1.5, with combat width fixed at 15.
- Retreats.
- Occupation of unfortified provinces.
- Fort sieges, at fort levels 0–2.
- Devastation.

**M1.6 Diplomacy and war v0:**
- Opinion with a few modifiers.
- Alliances, and calls to arms that the AI accepts if opinion > 0 and it is not already at war.
- Fabricate claim.
- Declare war with the claim or no-CB.
- War score from occupation, battles and the war goal.
- War exhaustion.
- Peace terms: provinces, money, and white peace.
- The acceptance formula from §1.6.
- 10-year truces.
- A simple AE that adds an opinion penalty. Coalitions come in M2.

**M1.7 AI v0:**
- Economy: keep the army at `target = f(threat) × force limit` within income, take a loan only during war, and repay when there is surplus.
- Diplomacy: ally with the strongest country that shares a threat.
- War: fabricate a claim on a weaker neighbor, then declare if the expected power ratio is ≥ 1.3, considering allies' join probability.
- Operations: one front per war, attack weaker armies, otherwise siege the nearest valuable enemy province, defend the capital if threatened.
- Peace: accept or offer using the same formula.
- All decisions emit `DecisionRecord`.

**M1.8 Save and load v1.** Format from §2.3. Save, load, then continue must equal the uninterrupted run (same hash).

**M1.9 Client v0** (`crates/client`):
- Map with political and military modes.
- Top bar: date, treasury, monthly balance, manpower, stability.
- Speed controls (1–5, with space to pause).
- Province panel.
- Country panel with budget sliders and a ledger.
- Army selection and right-click to move, with the path drawn.
- Recruit panel.
- Diplomacy panel: alliance, fabricate claim, declare war.
- War panel: war score and participants.
- Peace dialog, with the AI acceptance breakdown shown.
- Save and load menu.
- A notification log.
- A **basic AI inspector** (F9) showing the last 50 decision records per country, with score terms.

**M1.10 Headless and tests** (`crates/sim-cli`):
- `run --scenario slice --seed N --years 50 --ai-all --out runs/`
- `batch --seeds 1..100`
- `explain` (§1.8)
- `bench`
- Writes `metrics.csv` with one row per country per year: income, treasury, debt, army size, provinces, wars, and stability.

**M1 acceptance criteria:**
1. `sim-cli validate data/` passes. `mapgen check` reports 0 errors for the slice.
2. Determinism:
   - The same seed and commands give identical monthly hashes over 50 years, across two runs and on both macOS arm64 and Linux x86_64 in CI.
   - Save at 1760, then load and continue to 1800, gives the same hash as the uninterrupted run.
3. 100 AI-only seeds × 50 years:
   - 0 panics and 0 invariant violations.
   - At least 1 war per run on average.
   - No war lasts longer than 15 years.
   - Fewer than 10% of country-decades are bankrupt.
   - No country owns more than 60% of slice provinces in more than 10% of seeds.
   - Prussia or Austria is not always the winner; a report shows who leads by 1800.
4. Performance: 50 slice years headless in under 5 s on M-series hardware.
5. Playable: as Prussia you can raise an army, declare war on Saxony with a fabricated claim, win battles, besiege Dresden, and get the AI to accept a peace that cedes a province. The AI declares at least one war of its own within 20 years in most seeds. I check this by playing and with a scripted `--autoplay` client run that captures screenshots.
6. **Fun gate (your judgment).** Play 2 hours of slice campaigns. You should be able to name at least 3 decisions that felt meaningful. If not, iterate on M1 before starting M2.

### M2: Slice depth (about 4–6 weeks)
- Markets and prices with all 8 goods. Trade focus. Buildings.
- Stability, unrest and revolts (peasant and separatist).
- AE plus coalitions. Overextension and cores.
- Guarantees, military access and vassals. Rivals.
- Technology v1 with 3 tracks and about 6 levels each. Combat width and unit power by tech. Winter.
- Navies in the Baltic: transport, blockade, battle.
- Events v1 (about 15).
- All 4 map modes. Labels.

**Acceptance:**
- In 100 seeds × 100 years: coalitions form against the top conqueror in at least 50% of seeds where someone takes more than 15 provinces.
- No runaway treasury (country treasury below 10 years of income in 95% of cases).
- Revolts happen but don't destroy the map.
- Your fun gate repeats.

### M3: AI v1 and balance harness (about 3 weeks)
- All four AI layers. Personalities. A full AI inspector with an on-map overlay of fronts and targets.
- `sim-cli report` produces an HTML dashboard from batch metrics: plots, distributions, and failed checks.
- **Acceptance:** all slice checks in §5 pass in CI on 200 seeds. The AI accepts reasonable peace in a hand-crafted test scenario. You can't trivially exploit it with a stated list of probes: AI over-recruiting into bankruptcy, never peacing out, and suicidal wars.

### M4: World map and data (about 6–10 weeks, mostly authoring)
- Full Natural Earth pipeline, Voronoi for sparse areas, sea zones and straits.
- All 1750 history CSVs with confidence marks.
- Performance work: snapshot threading if needed, and a palette and label LOD.
- **Acceptance:**
  - `mapgen check` reports 0 errors worldwide.
  - At least 95% of the population of A-confidence regions is assigned correctly when spot-checked against a list of 200 reference facts.
  - The full world reaches the performance targets in §5.4.

### M5: World systems (about 6–8 weeks)
- Colonization and colonial subjects with independence.
- Nationalism and the Unification CB.
- Full industrialization: factories, coal and iron, IC, railways, and late units.
- All 8 military-tech eras.
- Naval tech.
- About 40 events.
- Great Power ranking.

**Acceptance (soft plausibility in the batch report over 200 seeds):**
- In at least 60% of seeds, Britain or another naval power leads trade income by 1800.
- In at least 50% of seeds, the top industrial power by 1880 is a north-west European country.
- In at least 30% of seeds, a large colonial subject in the Americas wins independence by 1850.
- German unification of some form happens in 20–70% of seeds.

The point is variety, not replay.

### M6: Full-world balance (about 4 weeks)
Run the 1000-seed suite, tune constants, check coalition dynamics and AI performance at scale.

### M7: Polish and ship (about 3–4 weeks)
- A tutorial with 8 guided steps, tooltips everywhere, and a settings screen.
- Save compatibility tests.
- A `.app` bundle via cargo-bundle, plus codesign and notarization. ⚠️ Notarization needs a paid Apple Developer account.
- Credits and attributions: Natural Earth, Maddison, Wikidata.

---

## 5. Testing strategy

### 5.1 Unit and property tests
- Every formula is a pure function with unit tests: battle day, siege roll, supply, price, war score, acceptance, AE.
- Property tests with proptest:
  - Adjacency is symmetric.
  - Pathfinding returns a valid path or None.
  - The treasury ledger balances (Σ lines = Δtreasury).
  - Peace application never leaves a province with an invalid owner.
- Scenario tests (`tests/scenarios/*.toml`): tiny hand-made maps such as "2 countries, 5 provinces, A has 2× army". Assertions like "A wins the war within 3 years in ≥ 90% of 50 seeds", with insta snapshots of the outcomes.

### 5.2 Determinism and save tests
- A double-run hash comparison on every CI run.
- Cross-platform hash comparison between macOS and Linux.
- Save, load and continue equality.
- Golden-save migration tests.

### 5.3 Campaign health checks
`sim-cli batch` runs on 200 seeds in CI-nightly and 20 seeds per PR. It fails if any of these thresholds is breached (the thresholds live in `balance_checks.toml`):

| Check | Metric | Threshold (initial) |
|---|---|---|
| Runaway economy | top-country income ÷ median of top 10 | < 6× at all years in 95% of seeds |
| Runaway economy | treasury ÷ annual income | < 10 for 95% of country-years |
| AI bankruptcy | bankrupt country-decades | < 5% |
| AI debt | countries with debt > 5 yrs income | < 2% of country-years |
| Endless wars | war duration p95 / max | < 8 yrs / < 20 yrs |
| Perma-war | countries at war > 60% of years | < 5% |
| Snowballing | max share of world land/pop held by one country | < 25% in 95% of seeds |
| Same winner | one tag is #1 at end in | < 50% of seeds |
| Collapse | major (start top-10) annexed entirely | < 20% of seeds per major |
| Stability | panics, NaN, invariant violations | 0 |
| Plausibility (soft) | report only (see M5) | — |

### 5.4 Performance targets (full world, about 1,300 nodes, about 130 countries, up to about 2,000 armies)
- Headless: daily tick averages ≤ 1 ms. Month-start tick ≤ 10 ms, including the economic AI. Quarterly strategy ≤ 50 ms.
- A **full 162-year AI-only campaign takes ≤ 3 minutes** on an M1, single-threaded, so a 200-seed batch finishes in about 1 hour across 8 cores.
- Client: 60 fps at 2560×1440 on an M1 with the full map. Speed 5 reaches ≥ 50 days/s. Map mode switch takes under 16 ms. Save and load each take under 500 ms. Save files are under 5 MB. Memory stays under 1 GB.
- Criterion benchmarks in CI fail on a regression of more than 20%.

### 5.5 Client tests
- egui_kittest snapshot tests for key panels.
- `client --autoplay --days 3650 --screenshot-every 365` as a smoke test.
- I verify visually through screenshots.

---

## 6. Risks, cuts and early prototypes

| Risk | Likelihood and impact | Mitigation |
|---|---|---|
| **Map and data authoring effort** blows up | High, High | Merge Natural Earth admin-1 rather than drawing provinces. Use Voronoi in sparse areas. The confidence column allows "good enough". Prove the pipeline in M0 and M1, and budget M4 explicitly |
| **AI is dumb or exploitable** | High, High | Utility AI with term breakdowns. An inspector from M1. The batch harness from M1. Exploit probes in M3 |
| **Snowballing or stagnation** | High, Medium | AE, coalitions, overextension, war exhaustion and supply are all designed as brakes. Checks in §5.3 |
| **Not fun** (systems feel like spreadsheets) | Medium, High | Fun gate at the end of M1 and M2. Cut or merge mechanics that fail it |
| Determinism bugs | Medium, High | Rules in §2.3, hash checks from day one, and the replay tool |
| Map rendering quality (borders, labels) | Medium, Medium | Spike in M0. Labels are a separate task. Simple centroid labels are an acceptable fallback |
| License surprises | Low, High | `docs/data_sources.md` records each source's license and checked date. Only public-domain, CC0 or CC BY data is bundled |
| Scope creep | High, Medium | The cut list below. No new mechanic before the current milestone's gate passes |

**Cut first, in this order:**
1. Naval battles. Keep blockade and transport, resolved abstractly.
2. Events beyond about 15.
3. Colonial independence wars. Make them a simple event.
4. Revolutionary rebels.
5. Markets. Use one global price table.
6. Railways as a building. Make them a tech modifier.

Never cut: supply, sieges and zones of control, AE and coalitions, war exhaustion, and industrial capacity. These carry the design.

**Prototype early:**
- (a) The map pipeline and renderer, in M0.
- (b) Combat and siege math, as parameter sweeps in `sim-cli` on scenario maps before the UI exists. Use plots of battle outcomes against army ratio and tech gap.
- (c) The peace acceptance and war declaration formulas, on the slice in M1.
- (d) Economy curves: a 160-year run of a single country with no wars, to check that the industrial transition shows up around 1830–1870 before building world content.

---

## 7. Verification of this plan's first steps
- M0 and M1 are verified by `cargo test`, `sim-cli validate`, `mapgen check`, `sim-cli batch --seeds 1..100 --years 50` (checks §5.3 at slice scale), the determinism and save tests, the bench target, and a manual and `--autoplay` client session as Prussia that meets M1 acceptance item 5.
- Open items for you to check by hand:
  - The HYDE 3.3 license, on its repository record.
  - Which countries the Maddison database covers for 1750.
  - Whether you have, or want, a paid Apple Developer account for notarization in M7.

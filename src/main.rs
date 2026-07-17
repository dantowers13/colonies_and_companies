use anyhow::Result;
use clap::{Parser, Subcommand};
use colonies_and_companies::{FactionId, GameState, ProvinceId, TradeGood};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(name = "colonies", about = "Colonies & Companies — headless simulation CLI")]
struct Cli {
    #[arg(short, long, default_value = "data")]
    data: PathBuf,
    #[arg(short, long, default_value_t = 42)]
    seed: u64,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Run simulation headlessly for N ticks and print a summary
    Run {
        #[arg(short, long, default_value_t = 280)]
        ticks: u32,
        /// Print full log every N ticks (0 = only events)
        #[arg(short = 'v', long, default_value_t = 40)]
        verbose_every: u32,
    },
    /// Interactive campaign — play as a chosen faction
    Play {
        /// Faction ID to play as (e.g. england, france, maratha)
        #[arg(short, long)]
        faction: Option<String>,
    },
    /// Print world state at 1680
    Info,
    /// Print trade goods and current prices
    Goods,
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();

    let cli = Cli::parse();
    let mut state = GameState::new_campaign(&cli.data, cli.seed)?;

    match cli.command {
        Commands::Run { ticks, verbose_every } => run(&mut state, ticks, verbose_every),
        Commands::Play { faction } => play(&mut state, faction),
        Commands::Info => info(&state),
        Commands::Goods => goods(&state),
    }
}

// ── Headless run ──────────────────────────────────────────────────────────────

fn run(state: &mut GameState, ticks: u32, verbose_every: u32) -> Result<()> {
    println!(
        "Starting campaign: {} — {} provinces, {} factions",
        state.date.display(),
        state.provinces.len(),
        state.factions.len()
    );

    for tick in 0..ticks {
        let result = state.advance_tick()?;
        let has_events = !result.events_fired.is_empty();
        let verbose = verbose_every > 0 && tick % verbose_every == 0;

        if verbose || has_events {
            if let Some(date) = result.date {
                println!("\n{}", date.display());
            }
            for line in &result.log {
                println!("{}", line);
            }
        }
    }

    println!("\n══════════════════════════════════════════");
    println!("  Simulation complete: {}", state.date.display());
    println!("  Active wars: {}", state.active_war_count());
    println!("══════════════════════════════════════════");
    print_faction_summary(state);
    Ok(())
}

fn print_faction_summary(state: &GameState) {
    println!("\n{:<32} {:>10}  {:>10}  {:>8}  {}", "Faction", "Treasury", "Provinces", "Stability", "Status");
    println!("{}", "─".repeat(75));

    let mut factions: Vec<_> = state.factions.values().collect();
    factions.sort_by(|a, b| b.treasury.partial_cmp(&a.treasury).unwrap_or(std::cmp::Ordering::Equal));

    for faction in factions {
        let provinces = state.province_count(&faction.id);

        // Find wars this faction is involved in and name the opponents
        let war_opponents: Vec<String> = state.diplomacy.wars.values()
            .filter_map(|w| {
                let is_attacker = w.attackers.contains(&faction.id);
                let is_defender = w.defenders.contains(&faction.id);
                if !is_attacker && !is_defender { return None; }
                let opponent_ids = if is_attacker { &w.defenders } else { &w.attackers };
                let names: Vec<&str> = opponent_ids.iter()
                    .filter_map(|id| state.factions.get(id).map(|f| f.name.as_str()))
                    .collect();
                Some(names.join(", "))
            })
            .collect();

        let status = if faction.is_bankrupt {
            "BANKRUPT".to_string()
        } else if !war_opponents.is_empty() {
            format!("AT WAR vs. {}", war_opponents.join("; "))
        } else {
            String::new()
        };

        println!(
            "{:<32} {:>10.0}g  {:>10}  {:>7.0}%  {}",
            faction.name,
            faction.treasury,
            provinces,
            faction.stability * 100.0,
            status
        );
    }
}

// ── Interactive play mode ─────────────────────────────────────────────────────

fn play(state: &mut GameState, faction_arg: Option<String>) -> Result<()> {
    // Faction selection
    let player_fid = match faction_arg {
        Some(id) => {
            let fid = FactionId(id.clone());
            if !state.factions.contains_key(&fid) {
                eprintln!("Unknown faction '{}'. Available factions:", id);
                for f in state.factions.values() {
                    eprintln!("  {} — {}", f.id.0, f.name);
                }
                return Ok(());
            }
            fid
        }
        None => {
            println!("Choose a faction to play:");
            let mut factions: Vec<_> = state.factions.values().collect();
            factions.sort_by_key(|f| &f.name);
            for f in &factions {
                let provinces = state.province_count(&f.id);
                println!("  {:20} ({}) — {} provinces", f.id.0, f.name, provinces);
            }
            print!("\nFaction ID: ");
            io::stdout().flush()?;
            let mut input = String::new();
            io::stdin().lock().read_line(&mut input)?;
            FactionId(input.trim().to_string())
        }
    };

    println!("\nStarting campaign as {}.\n", state.factions[&player_fid].name);
    println!("Commands: (n)ext [N]  (p)rovince <id>  (f)action <id>  (m)arket");
    println!("          (tariff) <good> <rate>  (garrison) <province> <n>  (q)uit\n");

    let stdin = io::stdin();
    let mut last_result_log: Vec<String> = Vec::new();

    loop {
        print_hud(state, &player_fid, &last_result_log);
        last_result_log.clear();

        print!("> ");
        io::stdout().flush()?;

        let mut input = String::new();
        stdin.lock().read_line(&mut input)?;
        let input = input.trim();

        if input.is_empty() {
            continue;
        }

        let parts: Vec<&str> = input.splitn(3, ' ').collect();
        let cmd = parts[0].to_lowercase();

        match cmd.as_str() {
            "q" | "quit" | "exit" => {
                println!("Farewell.");
                break;
            }

            "n" | "next" => {
                let count: u32 = parts.get(1).and_then(|s| s.parse().ok()).unwrap_or(1);
                for _ in 0..count {
                    let result = state.advance_tick()?;
                    last_result_log.extend(result.log);
                }
            }

            "p" | "province" => {
                if let Some(id) = parts.get(1) {
                    print_province(state, id);
                } else {
                    println!("Usage: province <id>");
                    println!("Your provinces:");
                    for (id, p) in &state.provinces {
                        if p.is_controlled_by(&player_fid) {
                            println!("  {} — {}", id.0, p.name);
                        }
                    }
                }
            }

            "f" | "faction" => {
                let id_str = parts.get(1).copied().unwrap_or(parts[0]);
                print_faction_detail(state, id_str);
            }

            "m" | "market" => {
                print_market(state);
            }

            "tariff" => {
                if parts.len() < 3 {
                    println!("Usage: tariff <good> <rate 0.0-1.0>");
                    println!("Goods: sugar tobacco cotton silk spices tea_and_coffee");
                    println!("       precious_metals textiles grain timber_and_naval_stores");
                    println!("       furs enslaved_people iron_and_armaments porcelain_and_luxury_goods");
                } else {
                    cmd_set_tariff(state, &player_fid, parts[1], parts[2]);
                }
            }

            "garrison" => {
                if parts.len() < 3 {
                    println!("Usage: garrison <province_id> <count>");
                } else if let Ok(n) = parts[2].parse::<u32>() {
                    cmd_garrison(state, &player_fid, parts[1], n, &mut last_result_log);
                }
            }

            "wars" => {
                print_wars(state);
            }

            "armies" => {
                use colonies_and_companies::model::military::ArmyOrder;
                println!("Your armies:");
                for a in state.armies.iter().filter(|a| a.owner == player_fid) {
                    let orders = match &a.order {
                        None => "auto".to_string(),
                        Some(ArmyOrder::Hold) => "holding".to_string(),
                        Some(ArmyOrder::MoveTo(d)) => format!("marching to {}", d.0),
                    };
                    println!(
                        "  #{:<3} {:30} at {:24} {} regts, power {:.1}, supply {:.0}% — {}",
                        a.id, a.name, a.location.0, a.regiments.len(),
                        a.total_power(), a.supply_level * 100.0, orders
                    );
                }
            }

            "fleets" => {
                use colonies_and_companies::model::military::FleetOrder;
                println!("Your fleets:");
                for f in state.fleets.iter().filter(|f| f.owner == player_fid) {
                    let orders = match &f.order {
                        None => "cruising".to_string(),
                        Some(FleetOrder::Hold) => "on station".to_string(),
                        Some(FleetOrder::MoveTo(d)) => format!("sailing to {}", d.0),
                    };
                    println!(
                        "  #{:<3} {:24} in {:24} {} ships, power {:.1} — {}",
                        f.id, f.name, f.location.0, f.vessels.len(), f.total_power(), orders
                    );
                }
            }

            "move" | "hold" | "auto" => {
                cmd_army_order(state, &player_fid, &cmd, parts.get(1).copied(), parts.get(2).copied());
            }

            "sail" | "anchor" | "cruise" => {
                cmd_fleet_order(state, &player_fid, &cmd, parts.get(1).copied(), parts.get(2).copied());
            }

            "war" => {
                if let Some(target) = parts.get(1) {
                    cmd_declare_war(state, &player_fid, target, &mut last_result_log);
                } else {
                    println!("Usage: war <faction_id>");
                }
            }

            "army" => {
                cmd_raise_army(state, &player_fid, parts.get(1).copied(), &mut last_result_log);
            }

            "fleet" => {
                if let Some(pid) = parts.get(1) {
                    use colonies_and_companies::simulation::navy;
                    use colonies_and_companies::simulation::turn::TickResult;
                    let mut result = TickResult::default();
                    let built = navy::build_fleet(
                        &player_fid,
                        &ProvinceId(pid.to_string()),
                        state,
                        &mut result,
                    );
                    if built == 0 {
                        println!("Cannot build a fleet there: needs your province with a working shipyard, funds, and naval crews.");
                    }
                    last_result_log.extend(result.log);
                } else {
                    println!("Usage: fleet <province_with_shipyard>");
                    println!("Your shipyards:");
                    for (id, p) in &state.provinces {
                        if p.is_controlled_by(&player_fid) && p.shipyard_count() > 0 {
                            println!("  {} — {}", id.0, p.name);
                        }
                    }
                }
            }

            "settle" => {
                if let Some(pid) = parts.get(1) {
                    cmd_settle(state, &player_fid, pid, &mut last_result_log);
                } else {
                    println!("Usage: settle <province_id>   (frontier provinces only)");
                    println!("Frontier provinces in reach:");
                    for (id, p) in &state.provinces {
                        if p.state.controller.is_none() {
                            println!("  {} — {} ({})", id.0, p.name, p.subregion);
                        }
                    }
                }
            }

            "peace" => {
                cmd_sue_for_peace(state, &player_fid, parts.get(1).copied(), &mut last_result_log);
            }

            "ally" | "protect" | "renounce" => {
                use colonies_and_companies::simulation::diplomacy_actions as dip;
                match parts.get(1) {
                    None => println!("Usage: {} <faction_id>", cmd),
                    Some(t) => {
                        let target = FactionId(t.to_string());
                        let outcome = match cmd.as_str() {
                            "ally" => dip::propose_alliance(&player_fid, &target, state),
                            "protect" => dip::offer_protection(&player_fid, &target, state),
                            _ => dip::renounce(&player_fid, &target, state),
                        };
                        match outcome {
                            Ok(msg) | Err(msg) => println!("{}", msg),
                        }
                    }
                }
            }

            "develop" => {
                if parts.len() < 3 {
                    println!("Usage: develop <province_id> <good|fishery|shipyard>");
                    println!("Develops an undeveloped town (cost {:.0}g). Ports may become",
                        colonies_and_companies::simulation::population::FOUND_TOWN_COST);
                    println!("trading harbours (pick a good), fisheries, or naval shipyards.");
                } else {
                    cmd_develop(state, &player_fid, parts[1], parts[2], &mut last_result_log);
                }
            }

            "save" => {
                let file = parts.get(1).copied().unwrap_or("saves/campaign.ron");
                match state.save(std::path::Path::new(file)) {
                    Ok(()) => println!("Campaign saved to {} ({}).", file, state.date.display()),
                    Err(e) => println!("Save failed: {}", e),
                }
            }

            "load" => {
                let file = parts.get(1).copied().unwrap_or("saves/campaign.ron");
                match GameState::load(std::path::Path::new(file)) {
                    Ok(loaded) => {
                        *state = loaded;
                        println!("Campaign restored from {} — it is {}.", file, state.date.display());
                    }
                    Err(e) => println!("Load failed: {}", e),
                }
            }

            "help" | "?" => {
                println!("  n [N]              — advance N turns (default 1)");
                println!("  province <id>      — show province details");
                println!("  faction <id>       — show faction details");
                println!("  market             — show all trade good prices");
                println!("  tariff <good> <r>  — set import tariff (0.0 – 1.0)");
                println!("  garrison <prov> <n>— add N garrison to a province");
                println!("  wars               — list active wars");
                println!("  war <faction>      — declare war on a faction");
                println!("  army [province]    — raise an army (default: capital)");
                println!("  fleet <province>   — build a fleet at a shipyard town");
                println!("  settle <province>  — settle a frontier province");
                println!("  develop <prov> <good|fishery|shipyard> — develop a town");
                println!("  peace [war#]       — sue for status-quo peace");
                println!("  armies / fleets    — list your forces with ids and orders");
                println!("  move <a#> <prov>   — march an army; hold <a#>; auto <a#>");
                println!("  sail <f#> <zone>   — sail a fleet; anchor <f#>; cruise <f#>");
                println!("  ally <faction>     — propose a defensive alliance");
                println!("  protect <faction>  — offer protection to a micro-state");
                println!("  renounce <faction> — break an alliance or guarantee");
                println!("  save [file] / load [file] — default saves/campaign.ron");
                println!("  q                  — quit");
            }

            _ => println!("Unknown command '{}'. Type 'help' for commands.", cmd),
        }
    }

    Ok(())
}

fn print_hud(state: &GameState, fid: &FactionId, recent_log: &[String]) {
    let faction = match state.factions.get(fid) {
        Some(f) => f,
        None => return,
    };

    let provinces = state.province_count(fid);
    let at_war: Vec<_> = state
        .diplomacy
        .wars
        .values()
        .filter(|w| w.attackers.contains(fid) || w.defenders.contains(fid))
        .map(|w| w.name.as_str())
        .collect();

    println!();
    println!("╔══════════════════════════════════════════════════════════════╗");
    println!(
        "║  {}  ·  {}",
        state.date.display(),
        faction.name
    );
    println!("╠══════════════════════════════════════════════════════════════╣");
    println!(
        "║  Treasury: {:>8.0}g   Debt: {:>6.0}g   Stability: {:.0}%",
        faction.treasury,
        faction.debt,
        faction.stability * 100.0
    );
    println!(
        "║  Provinces: {:>3}          Prestige: {:.0}%{}",
        provinces,
        faction.prestige * 100.0,
        if faction.is_bankrupt { "   *** BANKRUPT ***" } else { "" }
    );

    if !at_war.is_empty() {
        println!("║  AT WAR: {}", at_war.join(", "));
    }

    // Show notable colonial situations
    let crises: Vec<_> = state
        .provinces
        .values()
        .filter(|p| p.is_controlled_by(fid) && p.independence_risk() > 0.35)
        .collect();

    if !crises.is_empty() {
        println!("╠──────────────────────────────────────────────────────────────╣");
        for p in crises.iter().take(3) {
            println!(
                "║  ⚠  {} — grievance {:.0}%, risk {:.0}%",
                p.name,
                p.state.grievance * 100.0,
                p.independence_risk() * 100.0
            );
        }
    }

    if !recent_log.is_empty() {
        println!("╠──────────────────────────────────────────────────────────────╣");
        for line in recent_log.iter().filter(|l| !l.trim().is_empty()).take(8) {
            println!("║ {}", line);
        }
    }

    println!("╚══════════════════════════════════════════════════════════════╝");
}

fn print_province(state: &GameState, id: &str) {
    let pid = ProvinceId(id.to_string());
    match state.provinces.get(&pid) {
        None => println!("Unknown province '{}'.", id),
        Some(p) => {
            println!("\n── {} ──────────────────────────────────", p.name);
            println!("  Region:      {}", p.subregion);
            println!("  Terrain:     {:?}  Climate: {:?}", p.terrain, p.climate);
            println!("  Controller:  {}", p.state.controller.as_ref().map(|f| f.0.as_str()).unwrap_or("Frontier"));
            println!("  Governance:  {:?}", p.state.governance);
            println!(
                "  Population:  {}  Development: {}",
                colonies_and_companies::simulation::population::format_population(p.state.population),
                p.state.development.0
            );
            println!("  Loyalty:     {:.0}%  Grievance: {:.0}%  Enlightenment: {:.0}%",
                p.state.loyalty * 100.0, p.state.grievance * 100.0, p.state.enlightenment * 100.0);
            println!("  Garrison:    {}  Fortification: {}", p.state.garrison, p.state.fortification_level);
            println!("  Indep. Risk: {:.0}%", p.independence_risk() * 100.0);
            println!("  Towns:");
            for (i, t) in p.towns.iter().enumerate() {
                use colonies_and_companies::model::province::PortKind;
                let mut tags: Vec<&str> = Vec::new();
                if i == 0 {
                    tags.push("capital");
                }
                match (t.is_port, t.port_kind) {
                    (_, Some(PortKind::Trading)) => tags.push("trading port"),
                    (_, Some(PortKind::Fishery)) => tags.push("fishery"),
                    (_, Some(PortKind::Shipyard)) => tags.push("shipyard"),
                    (true, None) => tags.push("port"),
                    (false, None) => {}
                }
                let role = if tags.is_empty() { String::new() } else { format!("({})", tags.join(", ")) };
                match &t.production {
                    Some(r) => println!(
                        "    {:22}{:24} {:28} output {} (price {:.1}g)",
                        t.name, role, r.good.display_name(), r.output.0,
                        state.market.price_of(r.good)
                    ),
                    None if t.port_kind == Some(PortKind::Shipyard) => {
                        println!("    {:22}{:24} — naval construction", t.name, role)
                    }
                    None => println!("    {:22}{:24} — undeveloped", t.name, role),
                }
            }
            if !p.emerging_nations.is_empty() {
                println!("  Emerging nations:");
                for n in &p.emerging_nations {
                    println!("    → {} ({:?})", n.name, n.transformation_type);
                }
            }
        }
    }
    println!();
}

fn print_faction_detail(state: &GameState, id: &str) {
    let fid = FactionId(id.to_string());
    match state.factions.get(&fid) {
        None => println!("Unknown faction '{}'.", id),
        Some(f) => {
            println!("\n── {} ──────────────────────────────────", f.name);
            println!("  Government:  {:?}", f.government_type);
            println!("  Capital:     {}", f.capital);
            println!("  Treasury:    {:.0}g   Debt: {:.0}g", f.treasury, f.debt);
            println!("  Stability:   {:.0}%   Prestige: {:.0}%", f.stability * 100.0, f.prestige * 100.0);
            println!("  Manpower:    {}   Naval: {}", f.manpower, f.naval_manpower);
            println!("  Provinces ({}):", state.province_count(&fid));
            for p in state.provinces.values().filter(|p| p.is_controlled_by(&fid)) {
                println!("    {} — {:?} (loyalty {:.0}%, grievance {:.0}%)",
                    p.name, p.state.governance, p.state.loyalty * 100.0, p.state.grievance * 100.0);
            }
            let at_war: Vec<_> = state.diplomacy.wars.values()
                .filter(|w| w.attackers.contains(&fid) || w.defenders.contains(&fid))
                .map(|w| format!("{} (score {})", w.name, w.war_score))
                .collect();
            if !at_war.is_empty() {
                println!("  At war:");
                for w in &at_war { println!("    {}", w); }
            }
        }
    }
    println!();
}

fn print_market(state: &GameState) {
    println!("\n── Market Prices ──────────────────────────────────");
    for good in TradeGood::all() {
        let price = state.market.price_of(*good);
        let entry = state.market.prices.get(good);
        let base = entry.map(|e| e.base_price).unwrap_or(price);
        let arrow = if price > base * 1.05 { "▲" } else if price < base * 0.95 { "▼" } else { "─" };
        println!("  {:35} {:6.1}g  {} (base {:.1}g)", good.display_name(), price, arrow, base);
    }
    println!();
}

fn print_wars(state: &GameState) {
    if state.diplomacy.wars.is_empty() {
        println!("No active wars.");
        return;
    }
    println!("\n── Active Wars ────────────────────────────────────");
    for w in state.diplomacy.wars.values() {
        let attacker_names: Vec<&str> = w.attackers.iter()
            .filter_map(|id| state.factions.get(id).map(|f| f.name.as_str()))
            .collect();
        let defender_names: Vec<&str> = w.defenders.iter()
            .filter_map(|id| state.factions.get(id).map(|f| f.name.as_str()))
            .collect();
        let score_desc = if w.war_score > 0 {
            format!("{} (attackers winning)", w.war_score)
        } else if w.war_score < 0 {
            format!("{} (defenders winning)", w.war_score)
        } else {
            "0 (stalemate)".to_string()
        };
        println!("  {}", w.name);
        println!("    Attackers: {}", attacker_names.join(", "));
        println!("    Defenders: {}", defender_names.join(", "));
        println!("    War score: {}", score_desc);
    }
    println!();
}

// ── Player commands ───────────────────────────────────────────────────────────

fn cmd_set_tariff(state: &mut GameState, fid: &FactionId, good_str: &str, rate_str: &str) {
    let good = match parse_good(good_str) {
        Some(g) => g,
        None => { println!("Unknown good '{}'.", good_str); return; }
    };
    let rate: f32 = match rate_str.parse::<f32>() {
        Ok(r) => r.clamp(0.0, 1.0),
        Err(_) => { println!("Rate must be 0.0 – 1.0."); return; }
    };

    if let Some(f) = state.factions.get_mut(fid) {
        f.trade_policies.entry(good).or_default().import_tariff = rate;
        println!(
            "Set {} tariff to {:.0}% for {}.",
            good.display_name(),
            rate * 100.0,
            f.name
        );
    }
}

fn cmd_garrison(
    state: &mut GameState,
    fid: &FactionId,
    province_str: &str,
    count: u32,
    log: &mut Vec<String>,
) {
    let pid = ProvinceId(province_str.to_string());
    match state.provinces.get_mut(&pid) {
        None => println!("Unknown province '{}'.", province_str),
        Some(p) => {
            if p.state.controller.as_ref() != Some(fid) {
                println!("You don't control {}.", p.name);
                return;
            }
            p.state.garrison += count;
            log.push(format!("Garrisoned {} troops in {}.", count, p.name));
        }
    }
}

fn cmd_army_order(
    state: &mut GameState,
    fid: &FactionId,
    cmd: &str,
    id_str: Option<&str>,
    dest_str: Option<&str>,
) {
    use colonies_and_companies::model::military::ArmyOrder;
    let Some(id) = id_str.and_then(|s| s.trim_start_matches('#').parse::<u32>().ok()) else {
        println!("Usage: {} <army#> {}(see 'armies' for ids)", cmd,
            if cmd == "move" { "<province_id> " } else { "" });
        return;
    };
    let Some(army) = state.armies.iter_mut().find(|a| a.id == id && &a.owner == fid) else {
        println!("No army #{} under your command.", id);
        return;
    };
    match cmd {
        "hold" => {
            army.order = Some(ArmyOrder::Hold);
            println!("{} will hold at {}.", army.name, army.location.0);
        }
        "auto" => {
            army.order = None;
            println!("{} returns to the campaign's discretion.", army.name);
        }
        "move" => {
            let Some(dest) = dest_str else {
                println!("Usage: move <army#> <province_id>");
                return;
            };
            let dest = ProvinceId(dest.to_string());
            if !state.provinces.contains_key(&dest) {
                println!("Unknown province '{}'.", dest.0);
                return;
            }
            println!("{} will march for {}.", army.name, dest.0);
            state.armies.iter_mut().find(|a| a.id == id).unwrap().order =
                Some(ArmyOrder::MoveTo(dest));
        }
        _ => unreachable!(),
    }
}

fn cmd_fleet_order(
    state: &mut GameState,
    fid: &FactionId,
    cmd: &str,
    id_str: Option<&str>,
    dest_str: Option<&str>,
) {
    use colonies_and_companies::model::military::FleetOrder;
    use colonies_and_companies::SeaZoneId;
    let Some(id) = id_str.and_then(|s| s.trim_start_matches('#').parse::<u32>().ok()) else {
        println!("Usage: {} <fleet#> {}(see 'fleets' for ids)", cmd,
            if cmd == "sail" { "<sea_zone_id> " } else { "" });
        return;
    };
    let Some(fleet) = state.fleets.iter_mut().find(|f| f.id == id && &f.owner == fid) else {
        println!("No fleet #{} under your flag.", id);
        return;
    };
    match cmd {
        "anchor" => {
            fleet.order = Some(FleetOrder::Hold);
            println!("{} holds station in {}.", fleet.name, fleet.location.0);
        }
        "cruise" => {
            fleet.order = None;
            println!("{} resumes independent cruising.", fleet.name);
        }
        "sail" => {
            let Some(dest) = dest_str else {
                println!("Usage: sail <fleet#> <sea_zone_id>");
                return;
            };
            let dest = SeaZoneId(dest.to_string());
            if !state.sea_zones.contains_key(&dest) {
                println!("Unknown sea zone '{}'.", dest.0);
                return;
            }
            println!("{} makes sail for {}.", fleet.name, dest.0);
            state.fleets.iter_mut().find(|f| f.id == id).unwrap().order =
                Some(FleetOrder::MoveTo(dest));
        }
        _ => unreachable!(),
    }
}

fn cmd_declare_war(
    state: &mut GameState,
    fid: &FactionId,
    target_str: &str,
    log: &mut Vec<String>,
) {
    use colonies_and_companies::model::diplomacy::CasusBelli;
    use colonies_and_companies::simulation::war::{self, WarMotivation};

    let target = FactionId(target_str.to_string());
    let Some(target_faction) = state.factions.get(&target) else {
        println!("Unknown faction '{}'.", target_str);
        return;
    };
    let target_name = target_faction.name.clone();
    let tick = state.date.absolute_tick();

    if target == *fid {
        println!("You cannot declare war on yourself.");
        return;
    }
    if state.diplomacy.are_at_war(fid, &target) {
        println!("You are already at war with {}.", target_name);
        return;
    }
    if state.diplomacy.under_truce(fid, &target, tick) {
        println!("A truce with {} is still in force — honour it or wait it out.", target_name);
        return;
    }
    if state.diplomacy.are_allied(fid, &target) {
        println!("{} is your ally. Break the alliance first (not yet implemented — choose another target).", target_name);
        return;
    }

    // Attacking a neutral haven is possible — but infamous.
    let havens = colonies_and_companies::model::faction::haven_states(&state.provinces);
    if havens.contains(&target) {
        if let Some(f) = state.factions.get_mut(fid) {
            f.reputation = (f.reputation - 0.2).max(-1.0);
        }
        log.push(format!(
            "Attacking the neutral haven of {} outrages every court in the world. Your reputation suffers.",
            target_name
        ));
    }

    war::declare_war(
        fid.clone(),
        target,
        WarMotivation { casus_belli: CasusBelli::BalanceOfPower, reason: "by royal decree" },
        &mut state.diplomacy,
        &state.factions,
        log,
        tick,
    );
}

fn cmd_raise_army(
    state: &mut GameState,
    fid: &FactionId,
    province_str: Option<&str>,
    log: &mut Vec<String>,
) {
    use colonies_and_companies::simulation::military;
    use colonies_and_companies::simulation::turn::TickResult;

    let location = match province_str {
        Some(s) => ProvinceId(s.to_string()),
        None => match state.factions.get(fid) {
            Some(f) => f.capital.clone(),
            None => return,
        },
    };
    match state.provinces.get(&location) {
        None => {
            println!("Unknown province '{}'.", location.0);
            return;
        }
        Some(p) if !p.is_controlled_by(fid) => {
            println!("You don't control {}.", p.name);
            return;
        }
        _ => {}
    }

    let mut result = TickResult::default();
    let raised = military::raise_army(fid, location, state, &mut result);
    if raised == 0 {
        let f = &state.factions[fid];
        println!(
            "Cannot raise an army: need at least {:.0}g and {} manpower (you have {:.0}g, {}).",
            military::GOLD_PER_REGIMENT * 4.0,
            1500,
            f.treasury,
            f.manpower
        );
    }
    log.extend(result.log);
}

fn cmd_settle(state: &mut GameState, fid: &FactionId, province_str: &str, log: &mut Vec<String>) {
    use colonies_and_companies::simulation::colonial;
    use colonies_and_companies::simulation::turn::TickResult;

    let pid = ProvinceId(province_str.to_string());
    let Some(p) = state.provinces.get(&pid) else {
        println!("Unknown province '{}'.", province_str);
        return;
    };
    if p.state.controller.is_some() {
        println!("{} is already governed — only frontier provinces can be settled.", p.name);
        return;
    }
    let cost = colonial::SETTLE_BASE_COST + p.population_index() * 50.0;

    let mut result = TickResult::default();
    if colonial::settle_frontier(fid, &pid, state, &mut result) {
        log.extend(result.log);
    } else {
        println!(
            "Settlement failed: it costs {:.0}g and {} manpower.",
            cost,
            colonial::SETTLE_MANPOWER
        );
    }
}

fn cmd_sue_for_peace(
    state: &mut GameState,
    fid: &FactionId,
    war_num: Option<&str>,
    log: &mut Vec<String>,
) {
    use colonies_and_companies::simulation::war;

    let my_wars: Vec<_> = state
        .diplomacy
        .wars
        .values()
        .filter(|w| w.attackers.contains(fid) || w.defenders.contains(fid))
        .map(|w| (w.id.clone(), w.name.clone()))
        .collect();

    if my_wars.is_empty() {
        println!("You are not at war.");
        return;
    }

    let choice = match war_num {
        None if my_wars.len() == 1 => Some(my_wars[0].0.clone()),
        None => {
            println!("You are in several wars — pick one:");
            for (i, (_, name)) in my_wars.iter().enumerate() {
                println!("  peace {} — {}", i + 1, name);
            }
            None
        }
        Some(s) => s
            .parse::<usize>()
            .ok()
            .and_then(|n| my_wars.get(n.wrapping_sub(1)))
            .map(|(id, _)| id.clone()),
    };

    if let Some(war_id) = choice {
        war::end_war_status_quo(
            &war_id,
            &mut state.diplomacy,
            &mut state.provinces,
            state.date.absolute_tick(),
            log,
        );
    } else if war_num.is_some() {
        println!("No such war. Type 'peace' to list your wars.");
    }
}

fn cmd_develop(
    state: &mut GameState,
    fid: &FactionId,
    province_str: &str,
    plan_str: &str,
    log: &mut Vec<String>,
) {
    use colonies_and_companies::simulation::population::{self, TownPlan};
    use colonies_and_companies::simulation::turn::TickResult;

    let plan = match plan_str.to_lowercase().as_str() {
        "fishery" | "fishing" => TownPlan::Fishery,
        "shipyard" | "navy" | "naval" => TownPlan::Shipyard,
        other => match parse_good(other) {
            Some(good) => TownPlan::Trade(good),
            None => {
                println!("Unknown development '{}': use a trade good, 'fishery', or 'shipyard'.", other);
                return;
            }
        },
    };
    let pid = ProvinceId(province_str.to_string());
    let mut result = TickResult::default();
    match population::found_town(fid, &pid, plan, state, &mut result) {
        Ok(()) => log.extend(result.log),
        Err(msg) => println!("{}", msg),
    }
}

fn parse_good(s: &str) -> Option<TradeGood> {
    use TradeGood::*;
    match s.to_lowercase().replace('-', "_").as_str() {
        "sugar" => Some(Sugar),
        "tobacco" => Some(Tobacco),
        "cotton" => Some(Cotton),
        "silk" => Some(Silk),
        "spices" => Some(Spices),
        "tea" => Some(Tea),
        "coffee" => Some(Coffee),
        "precious_metals" | "gold" | "silver" => Some(PreciousMetals),
        "textiles" | "cloth" => Some(Textiles),
        "grain" | "food" => Some(Grain),
        "timber_and_naval_stores" | "timber" | "naval_stores" => Some(TimberAndNavalStores),
        "furs" => Some(Furs),
        "enslaved_people" | "slaves" => Some(EnslavedPeople),
        "iron_and_armaments" | "iron" | "armaments" => Some(IronAndArmaments),
        "porcelain_and_luxury_goods" | "porcelain" | "luxury" => Some(PorcelainAndLuxuryGoods),
        _ => None,
    }
}

// ── Info / Goods (unchanged) ──────────────────────────────────────────────────

fn info(state: &GameState) -> Result<()> {
    println!("World state at {}", state.date.display());
    println!("  {} provinces, {} factions, {} sea zones, {} event defs",
        state.provinces.len(), state.factions.len(), state.sea_zones.len(), state.event_defs.len());

    let mut by_region: std::collections::BTreeMap<&str, u32> = Default::default();
    for p in state.provinces.values() {
        *by_region.entry(p.subregion.as_str()).or_default() += 1;
    }
    println!("\nProvinces by region:");
    for (region, count) in &by_region {
        println!("  {:30} {}", region, count);
    }
    Ok(())
}

fn goods(state: &GameState) -> Result<()> {
    print_market(state);
    Ok(())
}

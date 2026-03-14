use anyhow::Result;
use clap::{Parser, Subcommand};
use colonies_and_companies::GameState;
use std::path::PathBuf;

#[derive(Parser, Debug)]
#[command(name = "colonies", about = "Colonies & Companies — headless simulation CLI")]
struct Cli {
    /// Path to the data directory (defaults to ./data)
    #[arg(short, long, default_value = "data")]
    data: PathBuf,

    /// Random seed for reproducible runs
    #[arg(short, long, default_value_t = 42)]
    seed: u64,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Run the simulation headlessly for N ticks and print a summary
    Run {
        /// Number of seasonal ticks to simulate (4 per year; 280 ticks = 70 years)
        #[arg(short, long, default_value_t = 280)]
        ticks: u32,
        /// Print detailed log every N ticks
        #[arg(short = 'v', long, default_value_t = 40)]
        verbose_every: u32,
    },
    /// Print the starting world state
    Info,
    /// Print all trade goods and their base prices
    Goods,
}

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let cli = Cli::parse();
    let mut state = GameState::new_campaign(&cli.data, cli.seed)?;

    match cli.command {
        Commands::Run { ticks, verbose_every } => run(&mut state, ticks, verbose_every),
        Commands::Info => info(&state),
        Commands::Goods => goods(&state),
    }
}

fn run(state: &mut GameState, ticks: u32, verbose_every: u32) -> Result<()> {
    println!(
        "Starting campaign: {} (seed {})",
        state.date.display(),
        // seed is private, just print a note
        "deterministic"
    );
    println!(
        "  {} provinces | {} factions | {} sea zones",
        state.provinces.len(),
        state.factions.len(),
        state.sea_zones.len()
    );
    println!();

    for tick in 0..ticks {
        let result = state.advance_tick()?;

        let verbose = tick % verbose_every == 0 || !result.events_fired.is_empty();
        if verbose {
            println!("{}", result.date.map(|d| d.display()).unwrap_or_default());
            for line in &result.log {
                println!("{}", line);
            }
            for event in &result.events_fired {
                println!("  [EVENT] {}", event);
            }
            for crisis in &result.independence_crises {
                println!("  [CRISIS] {}", crisis);
            }
        }
    }

    println!();
    println!("=== Simulation complete: {} ===", state.date.display());
    print_faction_summary(state);
    Ok(())
}

fn print_faction_summary(state: &GameState) {
    println!("\nFaction summary:");
    for (id, faction) in &state.factions {
        let provinces_owned = state
            .provinces
            .values()
            .filter(|p| p.state.controller.as_ref() == Some(id))
            .count();
        println!(
            "  {:30} | treasury: {:8.0}g | stability: {:.0}% | provinces: {} | {}",
            faction.name,
            faction.treasury,
            faction.stability * 100.0,
            provinces_owned,
            if faction.is_bankrupt { "BANKRUPT" } else { "" }
        );
    }
}

fn info(state: &GameState) -> Result<()> {
    println!("World state at {}", state.date.display());
    println!("  {} provinces loaded", state.provinces.len());
    println!("  {} factions loaded", state.factions.len());
    println!("  {} sea zones loaded", state.sea_zones.len());

    println!("\nProvinces by region:");
    let mut by_region: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
    for p in state.provinces.values() {
        by_region.entry(p.subregion.as_str()).or_default().push(p.name.as_str());
    }
    for (region, names) in &by_region {
        println!("  {}: {} provinces", region, names.len());
    }

    Ok(())
}

fn goods(state: &GameState) -> Result<()> {
    println!("Trade goods (current market prices):");
    for good in colonies_and_companies::TradeGood::all() {
        let price = state.market.price_of(*good);
        println!("  {:35} {:6.1}g", good.display_name(), price);
    }
    Ok(())
}

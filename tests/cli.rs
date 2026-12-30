//! The `colonies` binary, driven the way a player drives it.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

fn colonies(args: &[&str], input: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_colonies"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("binary runs");
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    child.wait_with_output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// Play `commands` as `faction`, quit, and return everything printed.
fn play(faction: &str, commands: &[&str]) -> String {
    let script = commands.join("\n") + "\nq\n";
    let out = colonies(&["play", "--faction", faction], &script);
    assert!(out.status.success(), "{}", text(&out.stderr));
    text(&out.stdout)
}

#[track_caller]
fn assert_says(output: &str, expected: &str) {
    assert!(output.contains(expected), "expected {expected:?} in:\n{output}");
}

// ── Headless commands ─────────────────────────────────────────────────────────

#[test]
fn info_describes_the_world() {
    let out = text(&colonies(&["info"], "").stdout);
    assert_says(&out, "Spring 1680");
    assert_says(&out, "304 provinces, 128 factions, 30 sea zones");
    assert_says(&out, "Caribbean");
}

#[test]
fn goods_lists_every_good() {
    let out = text(&colonies(&["goods"], "").stdout);
    for good in colonies_and_companies::TradeGood::all() {
        assert_says(&out, good.display_name());
    }
}

#[test]
fn a_run_is_repeatable_and_the_seed_matters() {
    let run = |seed: &str| text(&colonies(&["--seed", seed, "run", "--ticks", "40"], "").stdout);
    let first = run("7");
    assert_says(&first, "Simulation complete: Spring 1690");
    assert_eq!(first, run("7"));
    assert_ne!(first, run("8"));
}

#[test]
fn a_run_of_no_ticks_reports_the_opening_position() {
    let out = text(&colonies(&["run", "--ticks", "0"], "").stdout);
    assert_says(&out, "Simulation complete: Spring 1680");
    assert_says(&out, "Active wars: 0");
}

#[test]
fn bad_arguments_fail_with_an_explanation() {
    let out = colonies(&["--data", "/no/such/place", "info"], "");
    assert!(!out.status.success());
    assert_says(&text(&out.stderr), "/no/such/place");
    assert!(!colonies(&["conquer"], "").status.success());
}

// ── Looking around ────────────────────────────────────────────────────────────

#[test]
fn an_unknown_faction_is_answered_with_the_list() {
    let out = colonies(&["play", "--faction", "narnia"], "q\n");
    assert_says(&text(&out.stderr), "Unknown faction 'narnia'");
    assert_says(&text(&out.stderr), "england");
}

#[test]
fn the_menu_accepts_a_faction_typed_in() {
    let out = text(&colonies(&["play"], "france\nq\n").stdout);
    assert_says(&out, "Choose a faction to play");
    assert_says(&out, "Starting campaign as Kingdom of France");
}

#[test]
fn time_passes_when_told_to() {
    assert_says(&play("france", &["n"]), "Summer 1680");
    assert_says(&play("france", &["next 8"]), "Spring 1682");
}

#[test]
fn provinces_can_be_inspected() {
    let out = play("england", &["province jamaica", "p", "p atlantis"]);
    assert_says(&out, "── Jamaica");
    assert_says(&out, "Governance:  CrownColony");
    assert_says(&out, "Emerging nations:");
    assert_says(&out, "Your provinces:");
    assert_says(&out, "Unknown province 'atlantis'");
}

#[test]
fn factions_markets_and_wars_can_be_inspected() {
    let out = play("england", &["f ottoman", "f narnia", "m", "wars", "help"]);
    assert_says(&out, "Government:  TheocraticState");
    assert_says(&out, "Unknown faction 'narnia'");
    assert_says(&out, "── Market Prices");
    assert_says(&out, "No active wars.");
    assert_says(&out, "propose a defensive alliance");
}

#[test]
fn nonsense_and_blank_lines_are_survived() {
    let out = play("england", &["", "frobnicate", "   ", "province"]);
    assert_says(&out, "Unknown command 'frobnicate'");
    assert_says(&out, "Farewell.");
}

// ── Governing ─────────────────────────────────────────────────────────────────

#[test]
fn tariffs_are_set_clamped_and_checked() {
    let out = play("england", &["tariff sugar 0.2", "tariff silver 9", "tariff mead 0.1", "tariff tea lots", "tariff"]);
    assert_says(&out, "Set Sugar tariff to 20%");
    assert_says(&out, "Set Precious Metals tariff to 100%");
    assert_says(&out, "Unknown good 'mead'");
    assert_says(&out, "Rate must be 0.0");
    assert_says(&out, "Usage: tariff");
}

#[test]
fn garrisons_go_only_where_you_rule() {
    let out = play("england", &["garrison jamaica 5", "p jamaica", "garrison cuba 5", "garrison atlantis 5"]);
    assert_says(&out, "Garrisoned 5 troops in Jamaica");
    assert_says(&out, "You don't control Cuba");
    assert_says(&out, "Unknown province 'atlantis'");
}

#[test]
fn development_explains_itself() {
    let out = play("england", &["develop", "develop jamaica castles", "develop cuba fishery"]);
    assert_says(&out, "Usage: develop");
    assert_says(&out, "Unknown development 'castles'");
    assert_says(&out, "You don't control Cuba");
}

#[test]
fn only_frontier_can_be_settled() {
    let out = play("johor", &["settle", "settle cuba", "settle atlantis"]);
    assert_says(&out, "borneo");
    assert_says(&out, "Cuba is already governed");
    assert_says(&out, "Unknown province 'atlantis'");
}

// ── War and diplomacy ─────────────────────────────────────────────────────────

#[test]
fn a_war_can_be_declared_and_ended() {
    let out = play("england", &["war france", "wars", "war france", "peace", "wars", "war france"]);
    assert_says(&out, "Kingdom of England declares war on Kingdom of France — by royal decree!");
    assert_says(&out, "0 (stalemate)");
    assert_says(&out, "You are already at war with Kingdom of France");
    assert_says(&out, "ends — status quo");
    assert_says(&out, "No active wars.");
    assert_says(&out, "A truce with Kingdom of France is still in force");
}

#[test]
fn some_wars_are_refused_and_some_are_infamous() {
    let out = play("france", &["war", "war france", "war narnia", "peace", "war monaco"]);
    assert_says(&out, "Usage: war");
    assert_says(&out, "You cannot declare war on yourself");
    assert_says(&out, "Unknown faction 'narnia'");
    assert_says(&out, "You are not at war.");
    assert_says(&out, "neutral haven of Principality of Monaco outrages every court");
}

#[test]
fn with_several_wars_peace_asks_which() {
    let out = play("england", &["war france", "war spain", "peace", "peace 9", "peace 2"]);
    assert_says(&out, "You are in several wars");
    assert_says(&out, "No such war.");
    assert_says(&out, "Kingdom of Spain War ends");
}

#[test]
fn alliances_are_made_and_broken() {
    let out = play("england", &["ally", "ally portugal", "war portugal", "renounce portugal", "ally narnia"]);
    assert_says(&out, "Usage: ally");
    assert_says(&out, "accepts: a defensive alliance is signed");
    assert_says(&out, "is your ally");
    assert_says(&out, "is renounced");
    assert_says(&out, "No such faction 'narnia'");
}

#[test]
fn protection_is_for_the_small() {
    let out = play("france", &["protect monaco", "protect spain"]);
    assert_says(&out, "accepts your protection");
    assert_says(&out, "no protectorate material");
}

#[test]
fn an_army_is_raised_and_ordered_about() {
    let out = play("qing", &[
        "army", "armies", "move #0 sichuan", "armies", "hold 0", "armies", "auto 0", "move 0 atlantis", "move", "hold 99",
    ]);
    assert_says(&out, "[MUSTER]");
    assert_says(&out, "marching to sichuan");
    assert_says(&out, "— holding");
    assert_says(&out, "returns to the campaign's discretion");
    assert_says(&out, "Unknown province 'atlantis'");
    assert_says(&out, "Usage: move <army#> <province_id>");
    assert_says(&out, "No army #99 under your command");
}

#[test]
fn armies_and_fleets_need_somewhere_of_yours() {
    let out = play("england", &["army cuba", "army atlantis", "fleet wales", "fleet", "sail 0 north_sea", "sail"]);
    assert_says(&out, "You don't control Cuba");
    assert_says(&out, "Unknown province 'atlantis'");
    assert_says(&out, "Cannot build a fleet there");
    assert_says(&out, "london_southeast_england");
    assert_says(&out, "No fleet #0 under your flag");
    assert_says(&out, "Usage: sail");
}

// ── Saving ────────────────────────────────────────────────────────────────────

#[test]
fn a_campaign_can_be_put_down_and_picked_up() {
    let file: PathBuf = std::env::temp_dir().join(format!("colonies-cli-{}.ron", std::process::id()));
    let path = file.to_str().unwrap();
    let (save, load) = (format!("save {path}"), format!("load {path}"));

    let saved = play("france", &["n 4", &save]);
    assert_says(&saved, "Campaign saved to");
    let resumed = play("france", &[&load, "n"]);
    assert_says(&resumed, "it is Spring 1681");
    assert_says(&resumed, "Summer 1681");
    std::fs::remove_file(&file).unwrap();

    assert_says(&play("france", &[&load]), "Load failed");
}

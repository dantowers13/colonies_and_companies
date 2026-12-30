//! Loading data and saves, including when something is wrong with them.

use colonies_and_companies::GameState;
use std::fs;
use std::path::{Path, PathBuf};

/// A private copy of `data/`, removed when dropped.
struct DataCopy(PathBuf);

impl DataCopy {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("colonies-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        copy(Path::new("data"), &dir);
        DataCopy(dir)
    }

    fn path(&self, file: &str) -> PathBuf {
        self.0.join(file)
    }

    fn edit(&self, file: &str, edit: impl FnOnce(String) -> String) {
        let text = fs::read_to_string(self.path(file)).unwrap();
        fs::write(self.path(file), edit(text)).unwrap();
    }

    fn load(&self) -> anyhow::Result<GameState> {
        GameState::new_campaign(&self.0, 1)
    }

    /// The whole chain of a load failure.
    fn failure(&self) -> String {
        format!("{:#}", self.load().expect_err("loading must fail"))
    }
}

impl Drop for DataCopy {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().map(Result::unwrap) {
        // Upstream geodata: hundreds of megabytes, and not needed to load.
        if entry.file_name() == "cache" {
            continue;
        }
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn a_missing_file_is_named() {
    for file in ["goods.toml", "sea_zones.toml", "factions.toml", "adjacency.toml", "units.toml", "ships.toml"] {
        let data = DataCopy::new(&format!("missing-{file}"));
        fs::remove_file(data.path(file)).unwrap();
        assert!(data.failure().contains(file), "{file}: {}", data.failure());
    }
}

#[test]
fn a_malformed_file_is_named() {
    for file in ["goods.toml", "factions.toml", "provinces/europe.toml", "events/flavour.toml", "map/rivers.toml"] {
        let data = DataCopy::new(&format!("broken-{}", file.replace('/', "-")));
        data.edit(file, |t| t + "\nthis is not = = toml\n");
        let name = file.rsplit('/').next().unwrap();
        assert!(data.failure().contains(name), "{file}: {}", data.failure());
    }
}

#[test]
fn a_misspelt_value_is_refused_not_guessed() {
    let data = DataCopy::new("misspelt");
    data.edit("provinces/europe.toml", |t| t.replacen("terrain = \"plains\"", "terrain = \"planes\"", 1));
    assert!(data.failure().contains("planes"), "{}", data.failure());
}

#[test]
fn a_controller_that_does_not_exist_stops_the_campaign() {
    let data = DataCopy::new("controller");
    data.edit("provinces/europe.toml", |t| t.replacen("controller = \"venice\"", "controller = \"venezia\"", 1));
    assert!(data.failure().contains("venezia"), "{}", data.failure());
}

#[test]
fn a_map_that_has_drifted_from_the_provinces_stops_the_campaign() {
    let data = DataCopy::new("drift");
    data.edit("map/province_adjacency.toml", |t| t.replace("\"normandy\"", "\"normandie\""));
    let failure = data.failure();
    assert!(failure.contains("normandie") && failure.contains("mapgen"), "{failure}");
}

#[test]
fn a_checkout_without_a_generated_map_still_plays() {
    let data = DataCopy::new("no-map");
    fs::remove_dir_all(data.path("map")).unwrap();
    let mut state = data.load().expect("the map is optional");
    assert!(state.province_adjacency.is_empty() && state.geography.is_empty() && state.hydrology.is_empty());
    assert!(state.provinces.values().flat_map(|p| &p.towns).all(|t| t.position.is_none()));
    for _ in 0..8 {
        state.advance_tick().expect("two years pass");
    }
}

#[test]
fn files_that_are_not_toml_are_ignored() {
    let data = DataCopy::new("notes");
    fs::write(data.path("provinces/notes.txt"), "remember Ireland").unwrap();
    fs::write(data.path("events/README.md"), "# events").unwrap();
    assert_eq!(data.load().unwrap().provinces.len(), 304);
}

#[test]
fn a_save_that_is_missing_or_damaged_is_an_error_not_a_panic() {
    let file = std::env::temp_dir().join(format!("colonies-{}-damaged.ron", std::process::id()));
    let _ = fs::remove_file(&file);
    assert!(GameState::load(&file).is_err());
    fs::write(&file, "(date: (year: 1680").unwrap();
    assert!(GameState::load(&file).is_err());
    fs::remove_file(&file).unwrap();
}

#[test]
fn a_save_keeps_the_whole_campaign() {
    let dir = std::env::temp_dir().join(format!("colonies-{}-save", std::process::id()));
    let file = dir.join("deep/campaign.ron");
    let mut state = GameState::new_campaign(Path::new("data"), 9).unwrap();
    for _ in 0..24 {
        state.advance_tick().unwrap();
    }
    state.save(&file).expect("missing directories are created");
    let loaded = GameState::load(&file).unwrap();
    fs::remove_dir_all(&dir).unwrap();

    assert_eq!(loaded.date.display(), state.date.display());
    assert_eq!(loaded.rng_seed, state.rng_seed);
    assert_eq!(loaded.armies.len(), state.armies.len());
    assert_eq!(loaded.fleets.len(), state.fleets.len());
    assert_eq!(loaded.fired_event_ids, state.fired_event_ids);
    assert_eq!(loaded.diplomacy.wars.len(), state.diplomacy.wars.len());
    assert_eq!(loaded.diplomacy.treaties.len(), state.diplomacy.treaties.len());
    assert_eq!(loaded.diplomacy.truces, state.diplomacy.truces);
    assert_eq!(loaded.adjacency.len(), state.adjacency.len());
    assert_eq!(loaded.province_adjacency.len(), state.province_adjacency.len());
    for (id, f) in &state.factions {
        assert_eq!(loaded.factions[id].treasury, f.treasury, "{id}");
    }
}

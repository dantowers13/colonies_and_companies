//! Trade route network: cost-distances between market regions.
//!
//! Markets are subregions. The route graph has two node kinds — subregions
//! and sea zones — and three edge kinds:
//!
//! - land carriage between adjacent subregions (expensive),
//! - port transfer between a subregion and a sea zone it has port access to,
//! - open-water voyage between adjacent sea zones (cheap per leg).
//!
//! Sea transport being much cheaper than land is what makes coastal trade
//! dominate, exactly as it did historically. Rebuilt each tick so blockades
//! can later raise voyage costs dynamically.

use crate::model::province::{Province, ProvinceId};
use crate::model::sea_zone::{SeaZone, SeaZoneId};
use std::collections::{BTreeMap, BinaryHeap};

/// Cost of moving goods one land border between subregions.
const LAND_LEG: f32 = 3.0;
/// Cost of loading/unloading through a developed port town (proper harbour).
const PORT_LEG: f32 = 0.5;
/// Cost through an undeveloped port town — a rough anchorage: lighters,
/// open beaches, no warehouses. Develop the town to earn the proper rate.
const ANCHORAGE_LEG: f32 = 1.2;
/// Cost of sailing between two adjacent sea zones.
const SEA_LEG: f32 = 1.0;
/// Distance assigned to unreachable market pairs (effectively "don't ship").
pub const UNREACHABLE: f32 = 1000.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Node {
    Subregion(usize),
    Zone(usize),
}

/// Symmetric cost-distance table between all market regions (subregions).
pub struct TradeRoutes {
    regions: Vec<String>,
    region_index: BTreeMap<String, usize>,
    /// Flattened distance matrix, row-major over `regions`.
    distances: Vec<f32>,
}

impl TradeRoutes {
    pub fn build(
        provinces: &BTreeMap<ProvinceId, Province>,
        sea_zones: &BTreeMap<SeaZoneId, SeaZone>,
        adjacency: &crate::data::adjacency::SubregionAdjacency,
    ) -> Self {
        // Collect regions (sorted for determinism) and zones.
        let mut region_set: Vec<String> = provinces
            .values()
            .map(|p| p.subregion.clone())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        region_set.sort();
        let region_index: BTreeMap<String, usize> = region_set
            .iter()
            .enumerate()
            .map(|(i, r)| (r.clone(), i))
            .collect();

        let zones: Vec<&SeaZoneId> = sea_zones.keys().collect();
        let zone_index: BTreeMap<&SeaZoneId, usize> =
            zones.iter().enumerate().map(|(i, z)| (*z, i)).collect();

        let n_regions = region_set.len();

        // Adjacency lists over the combined node space.
        let mut edges: BTreeMap<Node, Vec<(Node, f32)>> = BTreeMap::new();
        let mut add_edge = |a: Node, b: Node, cost: f32| {
            edges.entry(a).or_default().push((b, cost));
            edges.entry(b).or_default().push((a, cost));
        };

        // Land: subregion ↔ adjacent subregion.
        for (i, region) in region_set.iter().enumerate() {
            for other in adjacency.adjacent_to(region) {
                if let Some(&j) = region_index.get(other) {
                    if i < j {
                        add_edge(Node::Subregion(i), Node::Subregion(j), LAND_LEG);
                    }
                }
            }
        }

        // Ports: subregion ↔ sea zone, if any port province in the subregion
        // has access to the zone. A developed port town gives the proper
        // harbour rate; an undeveloped port only a rough anchorage. The best
        // harbour in the subregion sets the cost.
        let mut port_edges: BTreeMap<(usize, usize), f32> = BTreeMap::new();
        for p in provinces.values() {
            if !p.has_port {
                continue;
            }
            let leg = if p.has_active_port() { PORT_LEG } else { ANCHORAGE_LEG };
            let Some(&ri) = region_index.get(&p.subregion) else { continue };
            for z in &p.sea_zone_access {
                let Some(&zi) = zone_index.get(z) else { continue };
                let cost = leg * sea_zones[z].trade_cost_multiplier();
                let entry = port_edges.entry((ri, zi)).or_insert(f32::INFINITY);
                *entry = entry.min(cost);
            }
        }
        for ((ri, zi), cost) in port_edges {
            add_edge(Node::Subregion(ri), Node::Zone(zi), cost);
        }

        // Open water: zone ↔ adjacent zone.
        for (zi, zid) in zones.iter().enumerate() {
            let zone = &sea_zones[*zid];
            for adj in &zone.adjacent_zones {
                if let Some(&zj) = zone_index.get(adj) {
                    if zi < zj {
                        let cost = SEA_LEG
                            * zone.trade_cost_multiplier().max(
                                sea_zones.get(adj).map_or(1.0, |z| z.trade_cost_multiplier()),
                            );
                        add_edge(Node::Zone(zi), Node::Zone(zj), cost);
                    }
                }
            }
        }

        // Dijkstra from every subregion.
        let mut distances = vec![UNREACHABLE; n_regions * n_regions];
        for start in 0..n_regions {
            let dist = dijkstra(Node::Subregion(start), &edges);
            for target in 0..n_regions {
                if let Some(&d) = dist.get(&Node::Subregion(target)) {
                    distances[start * n_regions + target] = d;
                }
            }
        }

        TradeRoutes { regions: region_set, region_index, distances }
    }

    pub fn regions(&self) -> &[String] {
        &self.regions
    }

    /// Cost-distance between two market regions (0 within a region).
    pub fn distance(&self, a: &str, b: &str) -> f32 {
        match (self.region_index.get(a), self.region_index.get(b)) {
            (Some(&i), Some(&j)) => self.distances[i * self.regions.len() + j],
            _ => UNREACHABLE,
        }
    }
}

fn dijkstra(start: Node, edges: &BTreeMap<Node, Vec<(Node, f32)>>) -> BTreeMap<Node, f32> {
    // BinaryHeap is a max-heap; store negated costs as ordered bits.
    #[derive(PartialEq)]
    struct Entry(f32, Node);
    impl Eq for Entry {}
    impl PartialOrd for Entry {
        fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
            Some(self.cmp(other))
        }
    }
    impl Ord for Entry {
        fn cmp(&self, other: &Self) -> std::cmp::Ordering {
            // Reverse: smallest cost first
            other.0.partial_cmp(&self.0).unwrap_or(std::cmp::Ordering::Equal)
        }
    }

    let mut dist: BTreeMap<Node, f32> = BTreeMap::new();
    let mut heap = BinaryHeap::new();
    dist.insert(start, 0.0);
    heap.push(Entry(0.0, start));

    while let Some(Entry(cost, node)) = heap.pop() {
        if cost > dist.get(&node).copied().unwrap_or(f32::INFINITY) {
            continue;
        }
        if let Some(neighbours) = edges.get(&node) {
            for (next, edge_cost) in neighbours {
                let next_cost = cost + edge_cost;
                if next_cost < dist.get(next).copied().unwrap_or(f32::INFINITY) {
                    dist.insert(*next, next_cost);
                    heap.push(Entry(next_cost, *next));
                }
            }
        }
    }
    dist
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::adjacency::SubregionAdjacency;
    use crate::model::economy::TradeGood;
    use crate::model::province::{Climate, GovernanceType, ProvinceState, Terrain, Tier, Town};
    use crate::model::religion::Faith;

    fn province(id: &str, subregion: &str, port_zone: Option<&str>) -> Province {
        // Coastal test provinces get a developed port town (proper harbour).
        let towns = if port_zone.is_some() {
            vec![Town {
                name: format!("{id} Harbour"),
                production: Some(crate::model::province::ResourceProduction {
                    good: TradeGood::Grain,
                    output: Tier::new(1),
                }),
                is_port: true,
                port_kind: Some(crate::model::province::PortKind::Trading),
                position: None,
            }]
        } else {
            vec![]
        };
        Province {
            id: ProvinceId(id.into()),
            name: id.into(),
            subregion: subregion.into(),
            terrain: Terrain::Plains,
            climate: Climate::Temperate,
            towns,
            has_coastline: port_zone.is_some(),
            has_port: port_zone.is_some(),
            sea_zone_access: port_zone.map(|z| vec![SeaZoneId(z.into())]).unwrap_or_default(),
            emerging_nations: vec![],
            state: ProvinceState {
                controller: None,
                occupier: None,
                governance: GovernanceType::CoreTerritory,
                population: 1000,
                development: Tier::new(3),
                loyalty: 0.8,
                grievance: 0.0,
                enlightenment: 0.0,
                garrison: 0,
                fortification_level: 0,
                dominant_faith: Faith::Catholic,
                religious_tension: 0.0,
            },
        }
    }

    fn zone(id: &str, adjacent: &[&str]) -> SeaZone {
        SeaZone {
            id: SeaZoneId(id.into()),
            name: id.into(),
            adjacent_zones: adjacent.iter().map(|z| SeaZoneId((*z).into())).collect(),
            strategic_value: 0.5,
            has_strait: false,
            strait_name: None,
            blockaded_by: None,
        }
    }

    #[test]
    fn sea_route_beats_long_land_route() {
        // A and D are 3 land legs apart (A-B-C-D) but share a sea zone via ports.
        let mut provinces = BTreeMap::new();
        provinces.insert(ProvinceId("a".into()), province("a", "A", Some("z")));
        provinces.insert(ProvinceId("b".into()), province("b", "B", None));
        provinces.insert(ProvinceId("c".into()), province("c", "C", None));
        provinces.insert(ProvinceId("d".into()), province("d", "D", Some("z")));
        let mut zones = BTreeMap::new();
        zones.insert(SeaZoneId("z".into()), zone("z", &[]));
        let adjacency = SubregionAdjacency::from_pairs([
            ("A".into(), "B".into()),
            ("B".into(), "C".into()),
            ("C".into(), "D".into()),
        ]);

        let routes = TradeRoutes::build(&provinces, &zones, &adjacency);
        let sea = routes.distance("A", "D");
        assert!(
            (sea - 1.0).abs() < 1e-5,
            "port-to-port through one zone should cost 2×PORT_LEG = 1.0, got {sea}"
        );
        // And it must beat the 9.0 land route (which Dijkstra would otherwise pick).
        assert!(sea < 3.0 * 3.0);
    }

    #[test]
    fn undeveloped_port_is_a_dearer_anchorage() {
        let mut provinces = BTreeMap::new();
        provinces.insert(ProvinceId("a".into()), province("a", "A", Some("z")));
        let mut rough = province("b", "B", Some("z"));
        rough.towns[0].production = None; // port town not yet developed
        provinces.insert(ProvinceId("b".into()), rough);
        let mut zones = BTreeMap::new();
        zones.insert(SeaZoneId("z".into()), zone("z", &[]));

        let routes = TradeRoutes::build(&provinces, &zones, &SubregionAdjacency::default());
        let cost = routes.distance("A", "B");
        // One proper harbour (0.5) + one rough anchorage (1.2) = 1.7,
        // vs 1.0 if both were developed.
        assert!(
            (cost - 1.7).abs() < 1e-5,
            "undeveloped port should cost the anchorage rate, got {cost}"
        );
    }

    #[test]
    fn distance_is_zero_within_region_and_symmetric() {
        let mut provinces = BTreeMap::new();
        provinces.insert(ProvinceId("a".into()), province("a", "A", None));
        provinces.insert(ProvinceId("b".into()), province("b", "B", None));
        let adjacency = SubregionAdjacency::from_pairs([("A".into(), "B".into())]);
        let routes = TradeRoutes::build(&provinces, &BTreeMap::new(), &adjacency);

        assert_eq!(routes.distance("A", "A"), 0.0);
        assert_eq!(routes.distance("A", "B"), routes.distance("B", "A"));
    }

    #[test]
    fn disconnected_regions_are_unreachable() {
        let mut provinces = BTreeMap::new();
        provinces.insert(ProvinceId("a".into()), province("a", "A", None));
        provinces.insert(ProvinceId("x".into()), province("x", "X", None));
        let routes =
            TradeRoutes::build(&provinces, &BTreeMap::new(), &SubregionAdjacency::default());
        assert_eq!(routes.distance("A", "X"), UNREACHABLE);
    }

    #[test]
    fn a_blockade_makes_the_sea_route_dearer_than_the_land() {
        let mut provinces = BTreeMap::new();
        provinces.insert(ProvinceId("a".into()), province("a", "A", Some("z")));
        provinces.insert(ProvinceId("b".into()), province("b", "B", Some("z")));
        let adjacency = SubregionAdjacency::from_pairs([("A".into(), "B".into())]);
        let mut zones = BTreeMap::from([(SeaZoneId("z".into()), zone("z", &[]))]);
        assert_eq!(TradeRoutes::build(&provinces, &zones, &adjacency).distance("A", "B"), 2.0 * PORT_LEG);
        zones.get_mut(&SeaZoneId("z".into())).unwrap().blockaded_by =
            Some(crate::model::faction::FactionId("england".into()));
        assert_eq!(TradeRoutes::build(&provinces, &zones, &adjacency).distance("A", "B"), LAND_LEG);
    }

    #[test]
    fn an_unknown_market_cannot_be_reached() {
        let routes = TradeRoutes::build(&BTreeMap::new(), &BTreeMap::new(), &SubregionAdjacency::default());
        assert!(routes.regions().is_empty());
        assert_eq!(routes.distance("France", "Atlantis"), UNREACHABLE);
    }

    #[test]
    fn real_distances_are_symmetric_and_never_beaten_by_a_detour() {
        let state = crate::test_support::world_1680();
        let routes = TradeRoutes::build(&state.provinces, &state.sea_zones, &state.adjacency);
        let regions = routes.regions();
        for a in regions {
            assert_eq!(routes.distance(a, a), 0.0);
            for b in regions {
                let direct = routes.distance(a, b);
                assert!((direct - routes.distance(b, a)).abs() < 1e-3, "{a} / {b}");
                for via in regions {
                    let detour = routes.distance(a, via) + routes.distance(via, b);
                    assert!(direct <= detour + 1e-3, "{a} to {b} is shorter through {via}");
                }
            }
        }
    }
}

//! Shared spherical helpers and the raster's projection.
//!
//! The map is a plain equirectangular grid: longitude −180..180 maps linearly
//! to x, latitude 90..−90 to y. The projection is deliberately the simplest one
//! that exists, because three separate consumers have to agree on it — this
//! tool, a human editing the PNG in a paint program, and the Godot map shader.
//! Anything fancier would have to be reimplemented, identically, in all three.

/// Mean Earth radius in kilometres.
pub const EARTH_RADIUS_KM: f64 = 6371.0088;

/// A point on the unit sphere. Chord distance between two of these is monotonic
/// in great-circle distance, so a Euclidean nearest-neighbour search over them
/// returns the true great-circle nearest — which is why seeds are indexed in
/// this form rather than as raw lat/lon (where the antimeridian and the poles
/// both lie about distance).
pub fn unit_vector(lat_deg: f64, lon_deg: f64) -> [f64; 3] {
    let lat = lat_deg.to_radians();
    let lon = lon_deg.to_radians();
    let (sla, cla) = lat.sin_cos();
    let (slo, clo) = lon.sin_cos();
    [cla * clo, cla * slo, sla]
}

/// Great-circle distance in kilometres, via the haversine formula.
pub fn great_circle_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let dp = p2 - p1;
    let dl = (lon2 - lon1).to_radians();
    let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_KM * a.sqrt().asin()
}

/// The equirectangular grid the province raster lives on.
#[derive(Debug, Clone, Copy)]
pub struct Grid {
    pub width: u32,
    pub height: u32,
}

impl Grid {
    pub fn new(width: u32, height: u32) -> Self {
        Grid { width, height }
    }

    /// Latitude at the centre of raster row `y`.
    pub fn row_lat(&self, y: u32) -> f64 {
        90.0 - (y as f64 + 0.5) * 180.0 / self.height as f64
    }

    /// Longitude at the centre of raster column `x`.
    pub fn col_lon(&self, x: u32) -> f64 {
        -180.0 + (x as f64 + 0.5) * 360.0 / self.width as f64
    }

    /// Fractional row of a latitude, in pixel-centre space: row_lat(row_of(l)) == l.
    pub fn row_of(&self, lat: f64) -> f64 {
        (90.0 - lat) * self.height as f64 / 180.0 - 0.5
    }

    /// Fractional column of a longitude, in pixel-centre space.
    pub fn col_of(&self, lon: f64) -> f64 {
        (lon + 180.0) * self.width as f64 / 360.0 - 0.5
    }

    /// North–south extent of one pixel, in kilometres. Constant everywhere.
    pub fn pixel_height_km(&self) -> f64 {
        EARTH_RADIUS_KM * (180.0 / self.height as f64).to_radians()
    }

    /// East–west extent of one pixel on row `y`, in kilometres. Shrinks with
    /// the cosine of latitude — without this correction a Siberian province
    /// would measure several times its true area.
    pub fn pixel_width_km(&self, y: u32) -> f64 {
        EARTH_RADIUS_KM * (360.0 / self.width as f64).to_radians() * self.row_lat(y).to_radians().cos()
    }

    /// Ground area of one pixel on row `y`, in square kilometres.
    pub fn pixel_area_km2(&self, y: u32) -> f64 {
        self.pixel_height_km() * self.pixel_width_km(y)
    }

    pub fn index(&self, x: u32, y: u32) -> usize {
        y as usize * self.width as usize + x as usize
    }

    pub fn len(&self) -> usize {
        self.width as usize * self.height as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn great_circles_match_known_distances() {
        let km = |a: (f64, f64), b: (f64, f64)| great_circle_km(a.0, a.1, b.0, b.1);
        let (london, paris, boston) = ((51.5074, -0.1278), (48.8566, 2.3522), (42.3601, -71.0589));
        assert!((km(london, paris) - 344.0).abs() < 3.0);
        assert!((km(london, boston) - 5265.0).abs() < 30.0);
        assert_eq!(km(paris, paris), 0.0);
        assert!((km(paris, boston) - km(boston, paris)).abs() < 1e-9);
    }

    #[test]
    fn the_antimeridian_is_not_a_wall() {
        assert!(great_circle_km(0.0, 179.5, 0.0, -179.5) < 112.0);
    }

    #[test]
    fn unit_vectors_are_unit_length_and_point_the_right_way() {
        for (lat, lon, expected) in [(0.0, 0.0, [1.0, 0.0, 0.0]), (0.0, 90.0, [0.0, 1.0, 0.0]), (90.0, 0.0, [0.0, 0.0, 1.0])] {
            let v = unit_vector(lat, lon);
            for i in 0..3 {
                assert!((v[i] - expected[i]).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn coordinates_survive_a_round_trip_through_the_grid() {
        let grid = Grid::new(8192, 4096);
        for y in [0, 1, 2047, 2048, 4095] {
            assert!((grid.row_of(grid.row_lat(y)) - y as f64).abs() < 1e-9);
        }
        for x in [0, 1, 4095, 4096, 8191] {
            assert!((grid.col_of(grid.col_lon(x)) - x as f64).abs() < 1e-9);
        }
        assert!(grid.row_lat(0) > 89.9 && grid.row_lat(4095) < -89.9, "north is up");
    }

    #[test]
    fn pixels_shrink_towards_the_poles_and_sum_to_the_earth() {
        let grid = Grid::new(720, 360);
        assert!(grid.pixel_width_km(180) > 1.9 * grid.pixel_width_km(60));
        let total: f64 = (0..360).map(|y| grid.pixel_area_km2(y) * 720.0).sum();
        assert!((total / 510.1e6 - 1.0).abs() < 0.001, "the Earth has 510 million km², got {total}");
    }
}

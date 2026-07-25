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

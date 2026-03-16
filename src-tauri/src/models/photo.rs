use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhotoMetadata {
    pub file_path: String,
    pub file_name: String,
    pub file_extension: String,
    pub file_size: u64,

    // Date/Time
    pub date_taken: Option<String>,
    pub time_taken: Option<String>,
    pub datetime_original: Option<String>,

    // Camera info
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    pub lens_model: Option<String>,
    pub focal_length: Option<String>,
    pub aperture: Option<String>,
    pub shutter_speed: Option<String>,
    pub iso: Option<u32>,

    // GPS
    pub gps_latitude: Option<f64>,
    pub gps_longitude: Option<f64>,
    pub gps_altitude: Option<f64>,

    // Resolved location (from reverse geocoding)
    pub city: Option<String>,
    pub region: Option<String>,
    pub country: Option<String>,

    // AI-generated
    pub ai_description: Option<String>,
    /// AI-detected rotation needed: 0, 90, 180, or 270 degrees clockwise
    pub ai_rotation: Option<u32>,
    /// People detected in the photo via facial recognition (max 3 names)
    pub detected_people: Option<Vec<String>>,

    // Image dimensions
    pub width: Option<u32>,
    pub height: Option<u32>,

    // Thumbnail
    pub thumbnail_path: Option<String>,
}

impl PhotoMetadata {
    pub fn location_string(&self) -> Option<String> {
        match (&self.city, &self.country) {
            (Some(city), Some(country)) => Some(format!("{}-{}", city, country)),
            (Some(city), None) => Some(city.clone()),
            (None, Some(country)) => Some(country.clone()),
            _ => None,
        }
    }
}

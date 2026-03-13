use regex::Regex;
use serde::{Deserialize, Serialize};

use super::photo::PhotoMetadata;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateToken {
    pub name: String,
    pub format: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Template {
    pub pattern: String,
    pub tokens: Vec<TemplateToken>,
}

impl Template {
    pub fn parse(pattern: &str) -> Self {
        let re = Regex::new(r"\{(\w+)(?::([^}]+))?\}").unwrap();
        let mut tokens = Vec::new();

        for cap in re.captures_iter(pattern) {
            tokens.push(TemplateToken {
                name: cap[1].to_string(),
                format: cap.get(2).map(|m| m.as_str().to_string()),
            });
        }

        Template {
            pattern: pattern.to_string(),
            tokens,
        }
    }

    pub fn render(&self, photo: &PhotoMetadata, sequence: usize) -> String {
        let re = Regex::new(r"\{(\w+)(?::([^}]+))?\}").unwrap();

        let result = re.replace_all(&self.pattern, |caps: &regex::Captures| {
            let token_name = &caps[1];
            let format = caps.get(2).map(|m| m.as_str());

            match token_name {
                "date" => {
                    if let Some(dt) = &photo.date_taken {
                        if let Some(fmt) = format {
                            format_date(dt, fmt)
                        } else {
                            dt.clone()
                        }
                    } else {
                        "unknown-date".to_string()
                    }
                }
                "time" => {
                    if let Some(t) = &photo.time_taken {
                        if let Some(fmt) = format {
                            format_time(t, fmt)
                        } else {
                            t.clone()
                        }
                    } else {
                        "unknown-time".to_string()
                    }
                }
                "datetime" => photo
                    .datetime_original
                    .clone()
                    .unwrap_or_else(|| "unknown-datetime".to_string()),
                "camera" => {
                    let make = photo.camera_make.as_deref().unwrap_or("");
                    let model = photo.camera_model.as_deref().unwrap_or("");
                    let combined = format!("{}-{}", make, model);
                    let combined = combined.trim_matches('-');
                    if combined.is_empty() {
                        "unknown-camera".to_string()
                    } else {
                        sanitize_filename(combined)
                    }
                }
                "lens" => photo
                    .lens_model
                    .as_ref()
                    .map(|l| sanitize_filename(l))
                    .unwrap_or_else(|| "unknown-lens".to_string()),
                "iso" => photo
                    .iso
                    .map(|i| i.to_string())
                    .unwrap_or_else(|| "unknown-iso".to_string()),
                "aperture" => photo
                    .aperture
                    .clone()
                    .map(|a| sanitize_filename(&a))
                    .unwrap_or_else(|| "unknown-aperture".to_string()),
                "shutter" => photo
                    .shutter_speed
                    .clone()
                    .map(|s| sanitize_filename(&s))
                    .unwrap_or_else(|| "unknown-shutter".to_string()),
                "city" => photo
                    .city
                    .clone()
                    .map(|c| sanitize_filename(&c))
                    .unwrap_or_else(|| "unknown-city".to_string()),
                "country" => photo
                    .country
                    .clone()
                    .map(|c| sanitize_filename(&c))
                    .unwrap_or_else(|| "unknown-country".to_string()),
                "location" => photo
                    .location_string()
                    .map(|l| sanitize_filename(&l))
                    .unwrap_or_else(|| "unknown-location".to_string()),
                "description" => photo
                    .ai_description
                    .clone()
                    .map(|d| sanitize_filename(&d))
                    .unwrap_or_else(|| "unnamed".to_string()),
                "original" => {
                    let name = std::path::Path::new(&photo.file_name)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("unnamed");
                    name.to_string()
                }
                "seq" => {
                    if let Some(fmt) = format {
                        let width: usize = fmt.parse().unwrap_or(1);
                        format!("{:0>width$}", sequence, width = width)
                    } else {
                        sequence.to_string()
                    }
                }
                "ext" => photo.file_extension.clone(),
                _ => format!("{{{}}}", token_name),
            }
        });

        result.to_string()
    }
}

/// Remove characters unsafe for filenames, replace spaces with hyphens
pub fn sanitize_filename(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            ' ' | '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            _ if c.is_ascii_control() => '-',
            _ => c,
        })
        .collect::<String>()
        .replace("--", "-")
        .trim_matches('-')
        .to_lowercase()
}

fn format_date(date_str: &str, _format: &str) -> String {
    // Date comes from EXIF as "YYYY:MM:DD" or "YYYY-MM-DD"
    date_str.replace(':', "-")
}

fn format_time(time_str: &str, _format: &str) -> String {
    // Time comes from EXIF as "HH:MM:SS"
    time_str.replace(':', "-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_template() {
        let t = Template::parse("{date}_{location}_{description}.{ext}");
        assert_eq!(t.tokens.len(), 4);
        assert_eq!(t.tokens[0].name, "date");
        assert_eq!(t.tokens[1].name, "location");
    }

    #[test]
    fn test_sanitize_filename() {
        assert_eq!(sanitize_filename("Hello World"), "hello-world");
        assert_eq!(sanitize_filename("foo/bar:baz"), "foo-bar-baz");
        assert_eq!(sanitize_filename("  spaces  "), "spaces");
    }

    #[test]
    fn test_render_template() {
        let t = Template::parse("{date}_{location}_{description}.{ext}");
        let photo = PhotoMetadata {
            file_path: "/photos/IMG_001.jpg".to_string(),
            file_name: "IMG_001.jpg".to_string(),
            file_extension: "jpg".to_string(),
            file_size: 1024,
            date_taken: Some("2024-03-15".to_string()),
            time_taken: None,
            datetime_original: None,
            camera_make: None,
            camera_model: None,
            lens_model: None,
            focal_length: None,
            aperture: None,
            shutter_speed: None,
            iso: None,
            gps_latitude: None,
            gps_longitude: None,
            gps_altitude: None,
            city: Some("Paris".to_string()),
            region: None,
            country: Some("France".to_string()),
            ai_description: Some("sunset over eiffel tower".to_string()),
            width: None,
            height: None,
            thumbnail_path: None,
        };

        let result = t.render(&photo, 1);
        assert_eq!(result, "2024-03-15_paris-france_sunset-over-eiffel-tower.jpg");
    }
}

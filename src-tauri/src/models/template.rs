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
                            t.replace(':', "-")
                        }
                    } else {
                        "unknown-time".to_string()
                    }
                }
                "datetime" => photo
                    .datetime_original
                    .clone()
                    .map(|dt| dt.replace(':', "-").replace(' ', "_"))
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
                    .unwrap_or_default(),
                "description" => {
                    // Only strip person words when {people} is in the template AND people were detected
                    let has_people_token = self.pattern.contains("{people}");
                    let has_people = has_people_token
                        && photo
                            .detected_people
                            .as_ref()
                            .map(|p| !p.is_empty())
                            .unwrap_or(false);
                    photo
                        .ai_description
                        .clone()
                        .map(|d| {
                            let desc = if has_people {
                                strip_person_words(&d)
                            } else {
                                d
                            };
                            sanitize_filename(&desc)
                        })
                        .unwrap_or_else(|| "unnamed".to_string())
                }
                "people" => photo
                    .detected_people
                    .as_ref()
                    .filter(|p| !p.is_empty())
                    .map(|people| {
                        people
                            .iter()
                            .take(3)
                            .map(|name| sanitize_filename(name))
                            .collect::<Vec<_>>()
                            .join("_")
                    })
                    .unwrap_or_default(),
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

/// Words describing people by gender/age/role that should be stripped from
/// AI descriptions when face recognition has already identified the people.
const PERSON_WORDS: &[&str] = &[
    "woman",
    "women",
    "man",
    "men",
    "girl",
    "girls",
    "boy",
    "boys",
    "child",
    "children",
    "person",
    "people",
    "baby",
    "infant",
    "toddler",
    "teen",
    "teenager",
    "lady",
    "gentleman",
    "female",
    "male",
    "young",
    "old",
    "elderly",
];

/// Remove generic person-descriptor words from a description when face
/// recognition provides actual names. Keeps scene/action words intact.
fn strip_person_words(description: &str) -> String {
    description
        .split_whitespace()
        .filter(|word| {
            let lower = word.to_lowercase();
            !PERSON_WORDS.contains(&lower.as_str())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn format_date(date_str: &str, fmt: &str) -> String {
    // Normalize EXIF date separators: "2024:03:15" → "2024-03-15"
    let normalized = date_str.replace(':', "-");
    let parts: Vec<&str> = normalized.split('-').collect();
    if parts.len() < 3 {
        return normalized;
    }
    let (yyyy, mm, dd) = (parts[0], parts[1], parts[2]);
    // Case-insensitive replacement for YYYY and DD, exact case for MM
    let result = fmt.to_string();
    let result = replace_case_insensitive(&result, "YYYY", yyyy);
    let result = result.replace("MM", mm);
    let result = replace_case_insensitive(&result, "DD", dd);
    result
}

fn format_time(time_str: &str, fmt: &str) -> String {
    // Time comes from EXIF as "HH:MM:SS"
    let parts: Vec<&str> = time_str.split(':').collect();
    if parts.len() < 2 {
        return time_str.replace(':', "-");
    }
    let hh = parts[0];
    let mm = parts[1];
    let ss = if parts.len() > 2 { parts[2] } else { "00" };
    // Case-insensitive replacement for HH and SS, exact case for mm
    let result = fmt.to_string();
    let result = replace_case_insensitive(&result, "HH", hh);
    let result = result.replace("mm", mm);
    let result = replace_case_insensitive(&result, "ss", ss);
    result
}

fn replace_case_insensitive(input: &str, pattern: &str, replacement: &str) -> String {
    let lower_input = input.to_lowercase();
    let lower_pattern = pattern.to_lowercase();
    let mut result = String::new();
    let mut remaining = input;
    let mut lower_remaining = lower_input.as_str();

    while let Some(pos) = lower_remaining.find(&lower_pattern) {
        result.push_str(&remaining[..pos]);
        result.push_str(replacement);
        remaining = &remaining[pos + pattern.len()..];
        lower_remaining = &lower_remaining[pos + lower_pattern.len()..];
    }
    result.push_str(remaining);
    result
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

    fn make_photo() -> PhotoMetadata {
        PhotoMetadata {
            file_path: "/photos/IMG_001.jpg".to_string(),
            file_name: "IMG_001.jpg".to_string(),
            file_extension: "jpg".to_string(),
            file_size: 1024,
            date_taken: Some("2024-03-15".to_string()),
            time_taken: Some("14:30:00".to_string()),
            datetime_original: Some("2024:03:15 14:30:00".to_string()),
            camera_make: Some("Canon".to_string()),
            camera_model: Some("EOS R5".to_string()),
            lens_model: Some("RF 24-70mm F2.8L".to_string()),
            focal_length: Some("50".to_string()),
            aperture: Some("f2.8".to_string()),
            shutter_speed: Some("1/250".to_string()),
            iso: Some(800),
            gps_latitude: Some(48.8566),
            gps_longitude: Some(2.3522),
            gps_altitude: None,
            city: Some("Paris".to_string()),
            region: None,
            country: Some("France".to_string()),
            ai_description: Some("sunset over eiffel tower".to_string()),
            ai_rotation: None,
            detected_people: None,
            width: Some(6720),
            height: Some(4480),
            thumbnail_path: None,
            photo_hash: None,
        }
    }

    #[test]
    fn test_render_template() {
        let t = Template::parse("{date}_{location}_{description}.{ext}");
        let photo = make_photo();
        let result = t.render(&photo, 1);
        assert_eq!(
            result,
            "2024-03-15_paris-france_sunset-over-eiffel-tower.jpg"
        );
    }

    #[test]
    fn test_time_token_replaces_colons() {
        let t = Template::parse("{time}.{ext}");
        let photo = make_photo();
        let result = t.render(&photo, 1);
        assert_eq!(result, "14-30-00.jpg");
        assert!(!result.contains(':'), "Time token must not contain colons");
    }

    #[test]
    fn test_datetime_token_replaces_colons_and_spaces() {
        let t = Template::parse("{datetime}.{ext}");
        let photo = make_photo();
        let result = t.render(&photo, 1);
        assert!(!result.contains(':'), "Datetime must not contain colons");
        assert!(!result.contains(' '), "Datetime must not contain spaces");
        assert_eq!(result, "2024-03-15_14-30-00.jpg");
    }

    #[test]
    fn test_date_with_format() {
        let t = Template::parse("{date:YYYY-MM-DD}_{time}.{ext}");
        let photo = make_photo();
        let result = t.render(&photo, 1);
        assert!(!result.contains(':'), "Output must not contain colons");
    }

    #[test]
    fn test_sequence_token() {
        let t = Template::parse("{original}_{seq:3}.{ext}");
        let photo = make_photo();
        assert_eq!(t.render(&photo, 1), "IMG_001_001.jpg");
        assert_eq!(t.render(&photo, 42), "IMG_001_042.jpg");
    }

    #[test]
    fn test_camera_token() {
        let t = Template::parse("{camera}.{ext}");
        let photo = make_photo();
        let result = t.render(&photo, 1);
        assert_eq!(result, "canon-eos-r5.jpg");
    }

    #[test]
    fn test_unknown_tokens_preserved() {
        let t = Template::parse("{bogus}_{date}.{ext}");
        let photo = make_photo();
        let result = t.render(&photo, 1);
        assert!(result.starts_with("{bogus}_"));
    }

    #[test]
    fn test_missing_metadata_fallbacks() {
        let t = Template::parse("{date}_{time}_{location}_{description}.{ext}");
        let photo = PhotoMetadata {
            file_path: "/photos/test.png".to_string(),
            file_name: "test.png".to_string(),
            file_extension: "png".to_string(),
            file_size: 500,
            date_taken: None,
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
            city: None,
            region: None,
            country: None,
            ai_description: None,
            ai_rotation: None,
            detected_people: None,
            width: None,
            height: None,
            thumbnail_path: None,
            photo_hash: None,
        };
        let result = t.render(&photo, 1);
        assert_eq!(result, "unknown-date_unknown-time__unnamed.png");
    }

    #[test]
    fn test_time_format_hhmmss() {
        let t = Template::parse("{time:hhmmss}.{ext}");
        let photo = make_photo();
        let result = t.render(&photo, 1);
        assert_eq!(result, "143000.jpg");
    }

    #[test]
    fn test_time_format_hh_mm() {
        let t = Template::parse("{time:hh-mm}.{ext}");
        let photo = make_photo();
        let result = t.render(&photo, 1);
        assert_eq!(result, "14-30.jpg");
    }

    #[test]
    fn test_date_format_yyyymmdd() {
        let t = Template::parse("{date:YYYYMMDD}.{ext}");
        let photo = make_photo();
        let result = t.render(&photo, 1);
        assert_eq!(result, "20240315.jpg");
    }

    #[test]
    fn test_date_format_yyyy() {
        let t = Template::parse("{date:YYYY}.{ext}");
        let photo = make_photo();
        let result = t.render(&photo, 1);
        assert_eq!(result, "2024.jpg");
    }

    #[test]
    fn test_people_token_with_names() {
        let t = Template::parse("{people}.{ext}");
        let mut photo = make_photo();
        photo.detected_people = Some(vec!["Alice".to_string(), "Bob".to_string()]);
        let result = t.render(&photo, 1);
        assert_eq!(result, "alice_bob.jpg");
    }

    #[test]
    fn test_people_token_max_three() {
        let t = Template::parse("{people}.{ext}");
        let mut photo = make_photo();
        photo.detected_people = Some(vec![
            "Alice".to_string(),
            "Bob".to_string(),
            "Charlie".to_string(),
            "Diana".to_string(),
        ]);
        let result = t.render(&photo, 1);
        assert_eq!(result, "alice_bob_charlie.jpg");
    }

    #[test]
    fn test_people_token_empty() {
        let t = Template::parse("{date}_{people}.{ext}");
        let photo = make_photo();
        let result = t.render(&photo, 1);
        // Empty people token produces empty string
        assert_eq!(result, "2024-03-15_.jpg");
    }

    #[test]
    fn test_description_strips_person_words_when_people_detected() {
        let t = Template::parse("{people}_{description}.{ext}");
        let mut photo = make_photo();
        photo.ai_description = Some("happy young girl smiling indoors".to_string());
        photo.detected_people = Some(vec!["Sophie".to_string()]);
        let result = t.render(&photo, 1);
        assert_eq!(result, "sophie_happy-smiling-indoors.jpg");
    }

    #[test]
    fn test_description_keeps_person_words_when_no_people() {
        let t = Template::parse("{description}.{ext}");
        let mut photo = make_photo();
        photo.ai_description = Some("happy young girl smiling indoors".to_string());
        photo.detected_people = None;
        let result = t.render(&photo, 1);
        assert_eq!(result, "happy-young-girl-smiling-indoors.jpg");
    }

    #[test]
    fn test_description_keeps_person_words_without_people_token() {
        // When {people} is NOT in the template, person words should be kept even if detected_people is populated
        let t = Template::parse("{date}_{description}.{ext}");
        let mut photo = make_photo();
        photo.ai_description = Some("woman smiling cooking kitchen".to_string());
        photo.detected_people = Some(vec!["Yumi".to_string()]);
        let result = t.render(&photo, 1);
        assert_eq!(result, "2024-03-15_woman-smiling-cooking-kitchen.jpg");
    }

    #[test]
    fn test_description_strips_woman_when_people_detected() {
        let t = Template::parse("{people}_{description}.{ext}");
        let mut photo = make_photo();
        photo.ai_description = Some("woman smiling cooking kitchen".to_string());
        photo.detected_people = Some(vec!["Yumi".to_string()]);
        let result = t.render(&photo, 1);
        assert_eq!(result, "yumi_smiling-cooking-kitchen.jpg");
    }

    #[test]
    fn test_no_illegal_filename_chars() {
        let t = Template::parse("{date}_{time}_{camera}_{description}.{ext}");
        let photo = make_photo();
        let result = t.render(&photo, 1);
        let illegal: &[char] = &['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
        for ch in illegal {
            assert!(
                !result.contains(*ch),
                "Output contains illegal char: {}",
                ch
            );
        }
    }
}

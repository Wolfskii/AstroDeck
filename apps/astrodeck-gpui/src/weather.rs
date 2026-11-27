//! The Home weather summary, using the same providers as the existing frontend.
use reqwest::blocking::Client;
use serde_json::Value;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Weather {
    pub city: String,
    pub temperature: f64,
    pub label: &'static str,
}

fn label(code: i64) -> &'static str {
    match code {
        0 => "Clear",
        1 => "Mainly Clear",
        2 => "Partly Cloudy",
        3 => "Overcast",
        45 | 48 => "Fog",
        51..=57 => "Drizzle",
        61..=67 => "Rain",
        71..=77 => "Snow",
        80..=82 => "Showers",
        85 | 86 => "Snow Showers",
        95.. => "Thunderstorm",
        _ => "Weather",
    }
}

fn coordinate(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
        .filter(|n| n.is_finite())
}

fn parse_place(value: &Value, local: bool) -> Option<(String, f64, f64)> {
    let item = if local {
        value
    } else {
        value.get("results")?.as_array()?.first()?
    };
    let latitude = coordinate(item.get("latitude")?)?;
    let longitude = coordinate(item.get("longitude")?)?;
    if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
        return None;
    }
    let name = if local {
        item.get("city")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| item.get("region").and_then(Value::as_str))
            .unwrap_or("This computer")
    } else {
        item.get("name")?.as_str()?
    };
    if name.trim().is_empty() {
        return None;
    }
    Some((name.trim().to_string(), latitude, longitude))
}

fn parse_weather(city: String, value: &Value) -> Result<Weather, String> {
    let current = value.get("current").ok_or("Weather unavailable.")?;
    let temperature = coordinate(
        current
            .get("temperature_2m")
            .ok_or("Weather unavailable.")?,
    )
    .ok_or("Weather unavailable.")?;
    let code = current
        .get("weather_code")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    Ok(Weather {
        city,
        temperature,
        label: label(code),
    })
}

pub fn fetch(location: &str, unit: &str) -> Result<Weather, String> {
    let client = Client::builder()
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|_| "Weather unavailable.")?;
    let location = location.trim();
    let (place, local) = if location.is_empty() {
        (
            client.get("https://get.geojs.io/v1/ip/geo.json").send(),
            true,
        )
    } else {
        (
            client
                .get("https://geocoding-api.open-meteo.com/v1/search")
                .query(&[
                    ("name", location),
                    ("count", "5"),
                    ("language", "en"),
                    ("format", "json"),
                ])
                .send(),
            false,
        )
    };
    let data: Value = place
        .map_err(|_| "Location unavailable.")?
        .error_for_status()
        .map_err(|_| "Location unavailable.")?
        .json()
        .map_err(|_| "Location unavailable.")?;
    let (city, lat, lon) = parse_place(&data, local).ok_or("Location unavailable.")?;
    let unit = if unit == "fahrenheit" {
        "fahrenheit"
    } else {
        "celsius"
    };
    let forecast: Value = client
        .get("https://api.open-meteo.com/v1/forecast")
        .query(&[
            ("latitude", lat.to_string()),
            ("longitude", lon.to_string()),
            ("current", "temperature_2m,weather_code".into()),
            ("temperature_unit", unit.into()),
            ("timezone", "auto".into()),
        ])
        .send()
        .map_err(|_| "Weather unavailable.")?
        .error_for_status()
        .map_err(|_| "Weather unavailable.")?
        .json()
        .map_err(|_| "Weather unavailable.")?;
    parse_weather(city, &forecast)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn parses_locations_and_rejects_invalid_coordinates() {
        assert_eq!(
            parse_place(
                &json!({"city":" Stockholm ","latitude":"59.3","longitude":"18.1"}),
                true
            )
            .unwrap()
            .0,
            "Stockholm"
        );
        assert!(parse_place(
            &json!({"results":[{"name":"Bad","latitude":91,"longitude":18}]}),
            false
        )
        .is_none());
        assert!(parse_place(&json!({"results":[]}), false).is_none());
    }
    #[test]
    fn parses_weather_and_missing_data() {
        let weather = parse_weather(
            "Stockholm".into(),
            &json!({"current":{"temperature_2m":-2.4,"weather_code":71}}),
        )
        .unwrap();
        assert_eq!(weather.temperature, -2.4);
        assert_eq!(weather.label, "Snow");
        assert!(parse_weather("x".into(), &json!({"current":{}})).is_err());
    }
}

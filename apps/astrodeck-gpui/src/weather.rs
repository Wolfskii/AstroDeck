//! The Home weather summary, using the same providers as the existing frontend.
use reqwest::blocking::Client;
use serde_json::Value;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Weather {
    pub city: String,
    pub temperature: f64,
    pub label: &'static str,
    pub humidity: Option<f64>,
    pub rain_chance: Option<f64>,
    pub days: Vec<WeatherDay>,
}

#[derive(Debug, Clone)]
pub struct WeatherDay {
    pub date: String,
    pub label: &'static str,
    pub high: f64,
    pub low: f64,
    pub rain_chance: Option<f64>,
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

pub fn icon(label: &str) -> &'static str {
    match label {
        "Clear" => "☀",
        "Mainly Clear" | "Partly Cloudy" => "🌤",
        "Overcast" | "Fog" => "☁",
        "Drizzle" | "Rain" | "Showers" => "🌧",
        "Snow" | "Snow Showers" => "❄",
        "Thunderstorm" => "⛈",
        _ => "◌",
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
    let humidity = current.get("relative_humidity_2m").and_then(coordinate);
    let hourly = value.get("hourly");
    let current_hour = current
        .get("time")
        .and_then(Value::as_str)
        .and_then(|s| s.get(..13));
    let hour_index = current_hour.and_then(|hour| {
        hourly?
            .get("time")?
            .as_array()?
            .iter()
            .position(|entry| entry.as_str().is_some_and(|time| time.starts_with(hour)))
    });
    let rain_chance = hour_index
        .and_then(|i| hourly?.get("precipitation_probability")?.as_array()?.get(i))
        .and_then(coordinate);
    let mut days = Vec::new();
    if let Some(daily) = value.get("daily") {
        if let Some(dates) = daily.get("time").and_then(Value::as_array) {
            for (i, date) in dates.iter().enumerate().skip(1).take(5) {
                let Some(date) = date.as_str() else { continue };
                let Some(high) = daily
                    .get("temperature_2m_max")
                    .and_then(Value::as_array)
                    .and_then(|v| v.get(i))
                    .and_then(coordinate)
                else {
                    continue;
                };
                let Some(low) = daily
                    .get("temperature_2m_min")
                    .and_then(Value::as_array)
                    .and_then(|v| v.get(i))
                    .and_then(coordinate)
                else {
                    continue;
                };
                let code = daily
                    .get("weather_code")
                    .and_then(Value::as_array)
                    .and_then(|v| v.get(i))
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let rain_chance = daily
                    .get("precipitation_probability_max")
                    .and_then(Value::as_array)
                    .and_then(|v| v.get(i))
                    .and_then(coordinate);
                days.push(WeatherDay {
                    date: date.into(),
                    label: label(code),
                    high,
                    low,
                    rain_chance,
                });
            }
        }
    }
    Ok(Weather {
        city,
        temperature,
        label: label(code),
        humidity,
        rain_chance,
        days,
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
            (
                "current",
                "temperature_2m,relative_humidity_2m,weather_code,is_day".into(),
            ),
            ("hourly", "precipitation_probability".into()),
            (
                "daily",
                "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max"
                    .into(),
            ),
            ("forecast_days", "6".into()),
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

    #[test]
    fn forecast_keeps_daily_indices_and_matches_current_hour() {
        let data = json!({
            "current": {"time":"2026-11-27T12:15", "temperature_2m":3.0,"relative_humidity_2m":80},
            "hourly": {"time":["2026-11-27T11:00","2026-11-27T12:00"],"precipitation_probability":[5,42]},
            "daily": {"time":["2026-11-27","2026-11-28","2026-11-29"],"weather_code":[0,61,71],"temperature_2m_max":[3,6,null],"temperature_2m_min":[0,1,-2],"precipitation_probability_max":[0,65,90]}
        });
        let weather = parse_weather("Stockholm".into(), &data).unwrap();
        assert_eq!(weather.humidity, Some(80.0));
        assert_eq!(weather.rain_chance, Some(42.0));
        assert_eq!(weather.days.len(), 1);
        assert_eq!(weather.days[0].date, "2026-11-28");
        assert_eq!(weather.days[0].label, "Rain");
        assert_eq!(weather.days[0].rain_chance, Some(65.0));
    }
}

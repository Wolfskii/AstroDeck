//! The Home weather summary, using the same providers as the existing frontend.
use reqwest::blocking::Client;
use serde_json::Value;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Weather {
    pub city: String,
    /// City and country.
    pub place: String,
    pub code: i64,
    pub is_day: bool,
    pub temperature: f64,
    pub label: &'static str,
    pub icon: &'static str,
    pub humidity: Option<f64>,
    pub rain_chance: Option<f64>,
    pub days: Vec<WeatherDay>,
}

#[derive(Debug, Clone)]
pub struct WeatherDay {
    pub date: String,
    pub label: &'static str,
    pub icon: &'static str,
    pub high: f64,
    pub low: f64,
    pub rain_chance: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct Place {
    pub name: String,
    pub admin: String,
    pub country: String,
}

impl Place {
    pub fn display_name(&self) -> String {
        [
            self.name.as_str(),
            self.admin.as_str(),
            self.country.as_str(),
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
    }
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

/// The kind of sky behind the forecast.
pub fn scene(code: i64) -> &'static str {
    match code {
        0 | 1 => "clear",
        2 => "partly",
        45 | 48 => "fog",
        51..=67 | 80..=82 => "rain",
        71..=77 | 85 | 86 => "snow",
        95.. => "thunder",
        _ => "cloudy",
    }
}

pub fn icon_name(code: i64, is_day: bool) -> &'static str {
    match code {
        0 => {
            if is_day {
                "clear-day"
            } else {
                "clear-night"
            }
        }
        1 => {
            if is_day {
                "mostly-clear-day"
            } else {
                "mostly-clear-night"
            }
        }
        2 => {
            if is_day {
                "partly-cloudy-day"
            } else {
                "partly-cloudy-night"
            }
        }
        3 => "overcast",
        45 | 48 => "fog",
        51..=57 => "drizzle",
        61..=67 => "rain",
        71..=77 => "snow",
        80..=82 => "overcast-rain",
        85 | 86 => "overcast-snow",
        95.. => "thunderstorms",
        _ => "cloudy",
    }
}

pub fn icon_svg(name: &str) -> &'static str {
    match name {
        "clear-day" => include_str!("../assets/weather-icons/clear-day.svg"),
        "clear-night" => include_str!("../assets/weather-icons/clear-night.svg"),
        "mostly-clear-day" => include_str!("../assets/weather-icons/mostly-clear-day.svg"),
        "mostly-clear-night" => include_str!("../assets/weather-icons/mostly-clear-night.svg"),
        "partly-cloudy-day" => include_str!("../assets/weather-icons/partly-cloudy-day.svg"),
        "partly-cloudy-night" => include_str!("../assets/weather-icons/partly-cloudy-night.svg"),
        "overcast" => include_str!("../assets/weather-icons/overcast.svg"),
        "fog" => include_str!("../assets/weather-icons/fog.svg"),
        "drizzle" => include_str!("../assets/weather-icons/drizzle.svg"),
        "rain" => include_str!("../assets/weather-icons/rain.svg"),
        "snow" => include_str!("../assets/weather-icons/snow.svg"),
        "thunderstorms" => include_str!("../assets/weather-icons/thunderstorms.svg"),
        "overcast-rain" => include_str!("../assets/weather-icons/overcast-rain.svg"),
        "overcast-snow" => include_str!("../assets/weather-icons/overcast-snow.svg"),
        _ => include_str!("../assets/weather-icons/cloudy.svg"),
    }
}

fn coordinate(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
        .filter(|n| n.is_finite())
}

/// Where the forecast is for.
struct Spot {
    city: String,
    country: String,
    latitude: f64,
    longitude: f64,
}

/// What the worker reports: a step of the lookup, or its result.
pub enum Update {
    Status(&'static str),
    Done(Result<Weather, &'static str>),
}

fn parse_place(value: &Value, local: bool) -> Option<Spot> {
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
    let country = item
        .get("country")
        .and_then(Value::as_str)
        .unwrap_or_default();
    Some(Spot {
        city: name.trim().into(),
        country: country.trim().into(),
        latitude,
        longitude,
    })
}

#[cfg(not(windows))]
fn device_location() -> Option<Spot> {
    None
}

#[cfg(windows)]
fn device_location() -> Option<Spot> {
    use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator};
    use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};

    struct WinRtApartment;
    impl Drop for WinRtApartment {
        fn drop(&mut self) {
            unsafe { RoUninitialize() };
        }
    }

    unsafe { RoInitialize(RO_INIT_MULTITHREADED).ok()? };
    let _apartment = WinRtApartment;
    futures_lite::future::block_on(async {
        if Geolocator::RequestAccessAsync().ok()?.await.ok()? != GeolocationAccessStatus::Allowed {
            return None;
        }
        let position = Geolocator::new()
            .ok()?
            .GetGeopositionAsyncWithAgeAndTimeout(
                windows::Foundation::TimeSpan {
                    Duration: 30 * 60 * 10_000_000,
                },
                windows::Foundation::TimeSpan {
                    Duration: 8 * 10_000_000,
                },
            )
            .ok()?
            .await
            .ok()?;
        let position = position.Coordinate().ok()?.Point().ok()?.Position().ok()?;
        if !(-90.0..=90.0).contains(&position.Latitude)
            || !(-180.0..=180.0).contains(&position.Longitude)
        {
            return None;
        }
        Some(Spot {
            city: "This computer".into(),
            country: String::new(),
            latitude: position.Latitude,
            longitude: position.Longitude,
        })
    })
}

pub fn search_places(query: &str) -> Result<Vec<Place>, String> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let client = Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| "Location lookup failed.".to_string())?;
    let data: Value = client
        .get("https://geocoding-api.open-meteo.com/v1/search")
        .query(&[
            ("name", query),
            ("count", "5"),
            ("language", "en"),
            ("format", "json"),
        ])
        .send()
        .map_err(|_| "Location lookup failed.".to_string())?
        .error_for_status()
        .map_err(|_| "Location lookup failed.".to_string())?
        .json()
        .map_err(|_| "Location lookup failed.".to_string())?;
    let Some(results) = data.get("results").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    Ok(results
        .iter()
        .filter_map(|item| {
            let latitude = coordinate(item.get("latitude")?)?;
            let longitude = coordinate(item.get("longitude")?)?;
            if !(-90.0..=90.0).contains(&latitude) || !(-180.0..=180.0).contains(&longitude) {
                return None;
            }
            let name = item.get("name")?.as_str()?.trim();
            if name.is_empty() {
                return None;
            }
            Some(Place {
                name: name.to_string(),
                admin: item
                    .get("admin1")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim()
                    .to_string(),
                country: item
                    .get("country")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim()
                    .to_string(),
            })
        })
        .collect())
}

pub(crate) fn parse_weather(city: &str, country: &str, value: &Value) -> Result<Weather, String> {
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
    let is_day = current.get("is_day").and_then(Value::as_i64).unwrap_or(1) != 0;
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
                    icon: icon_name(code, true),
                    high,
                    low,
                    rain_chance,
                });
            }
        }
    }
    Ok(Weather {
        place: if country.is_empty() || country == city {
            city.to_string()
        } else {
            format!("{city}, {country}")
        },
        city: city.to_string(),
        code,
        is_day,
        temperature,
        label: label(code),
        icon: icon_name(code, is_day),
        humidity,
        rain_chance,
        days,
    })
}

/// Looks up the place and its weather; `status` hears what is going on.
pub fn fetch(
    location: &str,
    unit: &str,
    status: impl Fn(&'static str),
) -> Result<Weather, &'static str> {
    let location = location.trim();
    status(if location.is_empty() {
        "Finding this computer…"
    } else {
        "Looking up location…"
    });
    let client = Client::builder()
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|_| "Weather unavailable.")?;
    let spot = if location.is_empty() {
        let ip_place = client
            .get("https://get.geojs.io/v1/ip/geo.json")
            .send()
            .ok()
            .and_then(|response| response.error_for_status().ok())
            .and_then(|response| response.json::<Value>().ok())
            .and_then(|data| parse_place(&data, true));
        ip_place
            .or_else(device_location)
            .ok_or("Location unavailable. Set one in Settings.")?
    } else {
        let data: Value = client
            .get("https://geocoding-api.open-meteo.com/v1/search")
            .query(&[
                ("name", location),
                ("count", "5"),
                ("language", "en"),
                ("format", "json"),
            ])
            .send()
            .map_err(|_| "Weather unavailable.")?
            .error_for_status()
            .map_err(|_| "Weather unavailable.")?
            .json::<Value>()
            .map_err(|_| "Weather unavailable.")?;
        parse_place(&data, false).ok_or("No matching place. Set another location in Settings.")?
    };
    status("Loading weather…");
    let unit = if unit == "fahrenheit" {
        "fahrenheit"
    } else {
        "celsius"
    };
    let forecast: Value = client
        .get("https://api.open-meteo.com/v1/forecast")
        .query(&[
            ("latitude", spot.latitude.to_string()),
            ("longitude", spot.longitude.to_string()),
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
    parse_weather(&spot.city, &spot.country, &forecast).map_err(|_| "Weather unavailable.")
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
            .city,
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
            "Stockholm",
            "Sweden",
            &json!({"current":{"temperature_2m":-2.4,"weather_code":71}}),
        )
        .unwrap();
        assert_eq!(weather.temperature, -2.4);
        assert_eq!(weather.place, "Stockholm, Sweden");
        assert_eq!(scene(weather.code), "snow");
        assert_eq!(weather.label, "Snow");
        assert!(parse_weather("x", "", &json!({"current":{}})).is_err());
    }

    #[test]
    fn weather_icons_match_condition_and_daylight() {
        assert_eq!(icon_name(0, true), "clear-day");
        assert_eq!(icon_name(0, false), "clear-night");
        assert_eq!(icon_name(2, false), "partly-cloudy-night");
        assert_eq!(icon_name(82, true), "overcast-rain");
        assert_eq!(icon_name(86, true), "overcast-snow");
        for name in [
            "clear-day",
            "clear-night",
            "mostly-clear-day",
            "mostly-clear-night",
            "partly-cloudy-day",
            "partly-cloudy-night",
            "overcast",
            "fog",
            "drizzle",
            "rain",
            "snow",
            "thunderstorms",
            "overcast-rain",
            "overcast-snow",
            "cloudy",
        ] {
            assert!(
                crate::icons::decode_svg(icon_svg(name).replace("currentColor", "#fff").as_bytes())
                    .is_some(),
                "weather icon {name} should render"
            );
        }
    }

    #[test]
    fn forecast_keeps_daily_indices_and_matches_current_hour() {
        let data = json!({
            "current": {"time":"2026-11-27T12:15", "temperature_2m":3.0,"relative_humidity_2m":80},
            "hourly": {"time":["2026-11-27T11:00","2026-11-27T12:00"],"precipitation_probability":[5,42]},
            "daily": {"time":["2026-11-27","2026-11-28","2026-11-29"],"weather_code":[0,61,71],"temperature_2m_max":[3,6,null],"temperature_2m_min":[0,1,-2],"precipitation_probability_max":[0,65,90]}
        });
        let weather = parse_weather("Singapore", "Singapore", &data).unwrap();
        assert_eq!(weather.place, "Singapore");
        assert_eq!(weather.humidity, Some(80.0));
        assert_eq!(weather.rain_chance, Some(42.0));
        assert_eq!(weather.days.len(), 1);
        assert_eq!(weather.days[0].date, "2026-11-28");
        assert_eq!(weather.days[0].label, "Rain");
        assert_eq!(weather.days[0].rain_chance, Some(65.0));
    }
}

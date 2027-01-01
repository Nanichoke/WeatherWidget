use anyhow::{bail, Context, Result};
use chrono::{DateTime, NaiveDate, NaiveDateTime, Timelike, Utc};
use serde::{Deserialize, Deserializer, Serialize};

/// Days in the daily forecast, today included.
pub const FORECAST_DAYS: usize = 10;

fn parse_naive_datetime(value: &str) -> Result<NaiveDateTime, chrono::ParseError> {
    // Open-Meteo returns minute precision (for example 2026-12-22T21:45),
    // while chrono's default NaiveDateTime deserializer expects seconds.
    for format in [
        "%Y-%m-%dT%H:%M:%S%.f",
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M",
    ] {
        if let Ok(parsed) = NaiveDateTime::parse_from_str(value, format) {
            return Ok(parsed);
        }
    }
    NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M")
}

fn deserialize_naive_datetime<'de, D>(deserializer: D) -> Result<NaiveDateTime, D::Error>
where
    D: Deserializer<'de>,
{
    let value = String::deserialize(deserializer)?;
    parse_naive_datetime(&value).map_err(serde::de::Error::custom)
}

fn deserialize_optional_naive_datetime<'de, D>(
    deserializer: D,
) -> Result<Option<NaiveDateTime>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<String>::deserialize(deserializer)?;
    value
        .map(|value| parse_naive_datetime(&value).map_err(serde::de::Error::custom))
        .transpose()
}

fn deserialize_naive_datetime_vec<'de, D>(deserializer: D) -> Result<Vec<NaiveDateTime>, D::Error>
where
    D: Deserializer<'de>,
{
    Vec::<String>::deserialize(deserializer)?
        .iter()
        .map(|value| parse_naive_datetime(value).map_err(serde::de::Error::custom))
        .collect()
}

fn deserialize_optional_naive_datetime_vec<'de, D>(
    deserializer: D,
) -> Result<Option<Vec<Option<NaiveDateTime>>>, D::Error>
where
    D: Deserializer<'de>,
{
    let values = Option::<Vec<Option<String>>>::deserialize(deserializer)?;
    values
        .map(|values| {
            values
                .into_iter()
                .map(|value| {
                    value
                        .map(|value| parse_naive_datetime(&value).map_err(serde::de::Error::custom))
                        .transpose()
                })
                .collect::<Result<Vec<_>, D::Error>>()
        })
        .transpose()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HourlyForecast {
    #[serde(deserialize_with = "deserialize_naive_datetime")]
    pub time: NaiveDateTime,
    pub temperature: f64,
    pub precipitation_probability: Option<u8>,
    pub humidity: Option<u8>,
    pub wind_speed: Option<f64>,
    /// Added for the redesigned flyout; older cache files omit these.
    #[serde(default)]
    pub weather_code: Option<u8>,
    #[serde(default)]
    pub apparent_temperature: Option<f64>,
    #[serde(default)]
    pub uv_index: Option<f64>,
    #[serde(default)]
    pub is_day: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailyForecast {
    pub date: NaiveDate,
    pub temperature_max: f64,
    pub temperature_min: f64,
    pub precipitation_probability: Option<u8>,
    pub humidity: Option<u8>,
    pub wind_speed: Option<f64>,
    #[serde(deserialize_with = "deserialize_optional_naive_datetime")]
    pub sunrise: Option<NaiveDateTime>,
    #[serde(deserialize_with = "deserialize_optional_naive_datetime")]
    pub sunset: Option<NaiveDateTime>,
    /// Added for the redesigned flyout; older cache files omit these.
    #[serde(default)]
    pub weather_code: Option<u8>,
    #[serde(default)]
    pub uv_index_max: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WeatherSnapshot {
    pub city: String,
    /// The city text from settings. Older cache files do not have this field.
    #[serde(default)]
    pub requested_city: String,
    #[serde(default)]
    pub requested_country: String,
    #[serde(default)]
    pub requested_latitude: Option<f64>,
    #[serde(default)]
    pub requested_longitude: Option<f64>,
    pub timezone: String,
    pub temperature_unit: String,
    pub updated_at: DateTime<Utc>,
    pub current_temperature: f64,
    pub condition: String,
    pub humidity: Option<u8>,
    pub wind_speed: Option<f64>,
    /// Added for the redesigned flyout; older cache files omit these and
    /// the UI shows "--" / infers an icon from `condition` until refresh.
    #[serde(default)]
    pub weather_code: Option<u8>,
    #[serde(default)]
    pub apparent_temperature: Option<f64>,
    #[serde(default)]
    pub uv_index: Option<f64>,
    #[serde(default)]
    pub is_day: Option<bool>,
    /// Where the wind comes from, in degrees clockwise from north. Added for
    /// the circle board; older cache files omit it.
    #[serde(default)]
    pub wind_direction: Option<f64>,
    /// Seconds to add to UTC for the clock of the city. Added for the sun of
    /// the circle board; older cache files omit it, see `city_time`.
    #[serde(default)]
    pub utc_offset_seconds: Option<i32>,
    pub hourly: Vec<HourlyForecast>,
    pub daily: Vec<DailyForecast>,
}

#[derive(Debug, Deserialize)]
struct GeocodingResponse {
    results: Option<Vec<GeocodingResult>>,
}

#[derive(Debug, Deserialize)]
struct GeocodingResult {
    #[serde(default)]
    id: Option<u64>,
    name: String,
    latitude: f64,
    longitude: f64,
    #[serde(default)]
    admin1: Option<String>,
    #[serde(default)]
    country: Option<String>,
    #[serde(default)]
    timezone: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CityResult {
    /// GeoNames number, the same in every language.
    #[serde(default)]
    pub id: Option<u64>,
    pub name: String,
    pub region: Option<String>,
    pub country: Option<String>,
    pub latitude: f64,
    pub longitude: f64,
    pub timezone: Option<String>,
}

impl CityResult {
    pub fn display_name(&self) -> String {
        let mut parts = vec![self.name.trim().to_string()];
        if let Some(region) = self.region.as_deref().map(str::trim) {
            if !region.is_empty() && !region.eq_ignore_ascii_case(&self.name) {
                parts.push(region.to_string());
            }
        }
        if let Some(country) = self.country.as_deref().map(str::trim) {
            if !country.is_empty() {
                parts.push(country.to_string());
            }
        }
        parts.join(", ")
    }
}

#[derive(Debug, Clone)]
pub struct DetectedLocation {
    pub city: String,
    pub country: String,
    pub latitude: f64,
    pub longitude: f64,
    pub status: String,
}

impl From<GeocodingResult> for CityResult {
    fn from(place: GeocodingResult) -> Self {
        Self {
            id: place.id,
            name: place.name,
            region: place.admin1,
            country: place.country,
            latitude: place.latitude,
            longitude: place.longitude,
            timezone: place.timezone,
        }
    }
}

#[derive(Debug, Deserialize)]
struct WeatherResponse {
    timezone: String,
    #[serde(default)]
    utc_offset_seconds: Option<i32>,
    current: CurrentWeather,
    hourly: HourlyWeather,
    daily: DailyWeather,
}

#[derive(Debug, Deserialize)]
struct CurrentWeather {
    #[serde(deserialize_with = "deserialize_naive_datetime")]
    time: NaiveDateTime,
    temperature_2m: f64,
    relative_humidity_2m: Option<u8>,
    apparent_temperature: Option<f64>,
    is_day: Option<u8>,
    wind_speed_10m: Option<f64>,
    #[serde(default)]
    wind_direction_10m: Option<f64>,
    weather_code: u8,
}

#[derive(Debug, Deserialize)]
struct HourlyWeather {
    #[serde(deserialize_with = "deserialize_naive_datetime_vec")]
    time: Vec<NaiveDateTime>,
    temperature_2m: Vec<Option<f64>>,
    precipitation_probability: Option<Vec<Option<u8>>>,
    relative_humidity_2m: Option<Vec<Option<u8>>>,
    wind_speed_10m: Option<Vec<Option<f64>>>,
    weather_code: Option<Vec<Option<u8>>>,
    apparent_temperature: Option<Vec<Option<f64>>>,
    uv_index: Option<Vec<Option<f64>>>,
    is_day: Option<Vec<Option<u8>>>,
}

#[derive(Debug, Deserialize)]
struct DailyWeather {
    time: Vec<NaiveDate>,
    temperature_2m_max: Vec<Option<f64>>,
    temperature_2m_min: Vec<Option<f64>>,
    precipitation_probability_max: Option<Vec<Option<u8>>>,
    relative_humidity_2m_max: Option<Vec<Option<u8>>>,
    wind_speed_10m_max: Option<Vec<Option<f64>>>,
    #[serde(deserialize_with = "deserialize_optional_naive_datetime_vec")]
    sunrise: Option<Vec<Option<NaiveDateTime>>>,
    #[serde(deserialize_with = "deserialize_optional_naive_datetime_vec")]
    sunset: Option<Vec<Option<NaiveDateTime>>>,
    weather_code: Option<Vec<Option<u8>>>,
    uv_index_max: Option<Vec<Option<f64>>>,
}

fn at<T: Copy>(values: Option<&Vec<Option<T>>>, index: usize) -> Option<T> {
    values.and_then(|values| values.get(index).copied().flatten())
}

impl WeatherSnapshot {
    /// What the clocks of the shown city say, never those of this PC.
    pub fn city_time(&self, now: DateTime<Utc>) -> NaiveDateTime {
        now.naive_utc() + chrono::Duration::seconds(self.utc_offset())
    }

    fn utc_offset(&self) -> i64 {
        const HOUR: i64 = 3600;
        if let Some(offset) = self.utc_offset_seconds {
            return offset.into();
        }
        // Until the first refresh of an older cache: the forecast began with the
        // hour of the update, which fits exactly one offset of whole hours.
        if let Some(first) = self.hourly.first() {
            let early = (first.time - self.updated_at.naive_utc()).num_seconds();
            return -(-early).div_euclid(HOUR) * HOUR;
        }
        let longitude = self.requested_longitude.unwrap_or(0.0);
        (longitude / 15.0).round() as i64 * HOUR
    }
}

fn hourly_from(response: &WeatherResponse) -> Vec<HourlyForecast> {
    // Open-Meteo returns hourly timestamps in the requested timezone. Use the
    // response's own current time instead of this PC's timezone so a city in
    // another timezone still starts at its current hour.
    let current_hour = response
        .current
        .time
        .with_minute(0)
        .and_then(|time| time.with_second(0))
        .and_then(|time| time.with_nanosecond(0))
        .unwrap_or(response.current.time);

    response
        .hourly
        .time
        .iter()
        .enumerate()
        .filter(|(_, time)| **time >= current_hour)
        .filter_map(|(index, time)| {
            Some(HourlyForecast {
                time: *time,
                temperature: response
                    .hourly
                    .temperature_2m
                    .get(index)
                    .copied()
                    .flatten()?,
                precipitation_probability: at(
                    response.hourly.precipitation_probability.as_ref(),
                    index,
                ),
                humidity: at(response.hourly.relative_humidity_2m.as_ref(), index),
                wind_speed: at(response.hourly.wind_speed_10m.as_ref(), index),
                weather_code: at(response.hourly.weather_code.as_ref(), index),
                apparent_temperature: at(response.hourly.apparent_temperature.as_ref(), index),
                uv_index: at(response.hourly.uv_index.as_ref(), index),
                is_day: at(response.hourly.is_day.as_ref(), index).map(|value| value != 0),
            })
        })
        .take(24)
        .collect()
}

fn daily_from(response: &WeatherResponse) -> Vec<DailyForecast> {
    response
        .daily
        .time
        .iter()
        .enumerate()
        .filter_map(|(index, date)| {
            Some(DailyForecast {
                date: *date,
                temperature_max: response
                    .daily
                    .temperature_2m_max
                    .get(index)
                    .copied()
                    .flatten()?,
                temperature_min: response
                    .daily
                    .temperature_2m_min
                    .get(index)
                    .copied()
                    .flatten()?,
                precipitation_probability: at(
                    response.daily.precipitation_probability_max.as_ref(),
                    index,
                ),
                humidity: at(response.daily.relative_humidity_2m_max.as_ref(), index),
                wind_speed: at(response.daily.wind_speed_10m_max.as_ref(), index),
                sunrise: at(response.daily.sunrise.as_ref(), index),
                sunset: at(response.daily.sunset.as_ref(), index),
                weather_code: at(response.daily.weather_code.as_ref(), index),
                uv_index_max: at(response.daily.uv_index_max.as_ref(), index),
            })
        })
        .take(FORECAST_DAYS)
        .collect()
}

pub fn strip_place_prefix(query: &str) -> &str {
    let lower = query.to_lowercase();
    for prefix in [
        "thành phố ",
        "thanh pho ",
        "tp. ",
        "tp ",
        "tỉnh ",
        "tinh ",
        "city of ",
    ] {
        if lower.starts_with(prefix) {
            return query[prefix.len()..].trim_start();
        }
    }
    query
}

pub fn search_cities(query: &str, language: &str) -> Result<Vec<CityResult>> {
    let query = query.trim();
    if query.chars().count() < 2 {
        bail!("enter at least two characters to search");
    }

    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .user_agent("WeatherWidget/0.1")
        .build()
        .context("could not create the geocoding HTTP client")?;

    // Open-Meteo matches Vietnamese names with or without diacritics and
    // English names, but a "Thành phố" prefix breaks the match, so search
    // the stripped name in both languages and merge the results.
    let stripped = strip_place_prefix(query);
    let preferred = if language.eq_ignore_ascii_case("vi") {
        "vi"
    } else {
        "en"
    };
    let other = if preferred == "vi" { "en" } else { "vi" };
    let mut attempts: Vec<(&str, &str)> = vec![(stripped, preferred), (stripped, other)];
    if stripped != query {
        attempts.push((query, "vi"));
    }

    let mut results: Vec<CityResult> = Vec::new();
    let mut last_error: Option<anyhow::Error> = None;
    for (name, language) in attempts {
        let mut url = reqwest::Url::parse("https://geocoding-api.open-meteo.com/v1/search")
            .context("invalid Open-Meteo geocoding URL")?;
        url.query_pairs_mut()
            .append_pair("name", name)
            .append_pair("count", "10")
            .append_pair("language", language)
            .append_pair("format", "json");

        let response: GeocodingResponse = match client
            .get(url)
            .send()
            .with_context(|| format!("could not search for '{name}'"))
            .and_then(|response| {
                response
                    .error_for_status()
                    .context("Open-Meteo rejected the city search")
            })
            .and_then(|response| {
                response
                    .json()
                    .context("invalid Open-Meteo geocoding response")
            }) {
            Ok(response) => response,
            Err(error) => {
                last_error = Some(error);
                continue;
            }
        };

        for place in response.results.unwrap_or_default() {
            let place = CityResult::from(place);
            let duplicate = results.iter().any(|existing: &CityResult| {
                (existing.latitude - place.latitude).abs() < 0.000_1
                    && (existing.longitude - place.longitude).abs() < 0.000_1
            });
            if !duplicate {
                results.push(place);
            }
        }
        if results.len() >= 10 {
            break;
        }
    }

    if results.is_empty() {
        if let Some(error) = last_error {
            return Err(error);
        }
    }
    results.truncate(10);
    Ok(results)
}

/// Names of one place in one language.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PlaceNames {
    #[serde(default)]
    pub city: String,
    #[serde(default)]
    pub country: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub region: String,
}

/// Names of one place in both languages of the app.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LocalNames {
    #[serde(default)]
    pub vi: PlaceNames,
    #[serde(default)]
    pub en: PlaceNames,
}

/// Look up the names of a place in both languages. Without its `id`, it is
/// searched by name near its coordinates, and a place the search does not
/// know is named from the coordinates. `Ok(None)`: nobody knows it.
pub fn find_local_names(
    id: Option<u64>,
    name: &str,
    coordinates: Option<(f64, f64)>,
    same_name: impl Fn(&str) -> bool,
) -> Result<Option<LocalNames>> {
    let id = match id {
        Some(id) => Some(id),
        None => nearest_place(&search_cities(name, "vi")?, coordinates, same_name)
            .and_then(|place| place.id),
    };
    if let Some(id) = id {
        return Ok(Some(LocalNames {
            vi: place_names(id, "vi")?,
            en: place_names(id, "en")?,
        }));
    }
    let Some((latitude, longitude)) = coordinates else {
        return Ok(None);
    };
    let from_position = |language| -> Result<Option<PlaceNames>> {
        Ok(
            reverse_geocode(latitude, longitude, language)?.map(|(city, country)| PlaceNames {
                city,
                country,
                region: String::new(),
            }),
        )
    };
    let Some(vi) = from_position("vi")? else {
        return Ok(None);
    };
    // Nominatim allows one request per second.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    Ok(from_position("en")?.map(|en| LocalNames { vi, en }))
}

/// The search result that is the wanted place: exactly there, or with the
/// same name at most about 50 km away.
fn nearest_place(
    results: &[CityResult],
    coordinates: Option<(f64, f64)>,
    same_name: impl Fn(&str) -> bool,
) -> Option<&CityResult> {
    let Some((latitude, longitude)) = coordinates else {
        return results.iter().find(|place| same_name(&place.name));
    };
    results
        .iter()
        .map(|place| {
            let degrees = (place.latitude - latitude)
                .abs()
                .max((place.longitude - longitude).abs());
            (degrees, place)
        })
        .filter(|(degrees, place)| *degrees < 0.01 || (*degrees < 0.5 && same_name(&place.name)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, place)| place)
}

fn place_names(id: u64, language: &str) -> Result<PlaceNames> {
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .user_agent("WeatherWidget/0.1")
        .build()
        .context("could not create the geocoding HTTP client")?;
    let mut url = reqwest::Url::parse("https://geocoding-api.open-meteo.com/v1/get")
        .context("invalid Open-Meteo geocoding URL")?;
    url.query_pairs_mut()
        .append_pair("id", &id.to_string())
        .append_pair("language", language)
        .append_pair("format", "json");
    let place: GeocodingResult = client
        .get(url)
        .send()
        .context("could not look up the place names")?
        .error_for_status()
        .context("Open-Meteo rejected the place name request")?
        .json()
        .context("invalid Open-Meteo place response")?;
    Ok(PlaceNames {
        city: place.name,
        country: place.country.unwrap_or_default(),
        region: place.admin1.unwrap_or_default(),
    })
}

pub fn fetch_location(
    city: &str,
    country: &str,
    latitude: Option<f64>,
    longitude: Option<f64>,
    timezone: &str,
    unit: &str,
    language: &str,
) -> Result<WeatherSnapshot> {
    let city = city.trim();
    let country = country.trim();
    if city.is_empty() {
        bail!("choose a city in Settings before refreshing the weather");
    }

    match (latitude, longitude) {
        (Some(latitude), Some(longitude)) => {
            validate_coordinates(latitude, longitude)?;
            let display_name = if country.is_empty()
                || city
                    .to_ascii_lowercase()
                    .contains(&country.to_ascii_lowercase())
            {
                city.to_string()
            } else {
                format!("{city}, {country}")
            };
            fetch_forecast(
                ForecastLocation {
                    requested_city: city,
                    requested_country: country,
                    display_name: &display_name,
                    latitude,
                    longitude,
                    place_timezone: None,
                },
                timezone,
                unit,
            )
        }
        (None, None) => {
            let query = if country.is_empty() {
                city.to_string()
            } else {
                format!("{city}, {country}")
            };
            let place = search_cities(&query, language)?
                .into_iter()
                .next()
                .with_context(|| format!("city '{query}' was not found"))?;
            let resolved_country = if country.is_empty() {
                place.country.as_deref().unwrap_or("")
            } else {
                country
            };
            fetch_forecast(
                ForecastLocation {
                    requested_city: city,
                    requested_country: resolved_country,
                    display_name: &place.display_name(),
                    latitude: place.latitude,
                    longitude: place.longitude,
                    place_timezone: place.timezone.as_deref(),
                },
                timezone,
                unit,
            )
        }
        _ => bail!("latitude and longitude must both be provided"),
    }
}

struct ForecastLocation<'a> {
    requested_city: &'a str,
    requested_country: &'a str,
    display_name: &'a str,
    latitude: f64,
    longitude: f64,
    place_timezone: Option<&'a str>,
}

fn fetch_forecast(
    place: ForecastLocation<'_>,
    timezone: &str,
    unit: &str,
) -> Result<WeatherSnapshot> {
    let requested_timezone = timezone.trim();
    let effective_timezone =
        if requested_timezone.is_empty() || requested_timezone.eq_ignore_ascii_case("auto") {
            place
                .place_timezone
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or("auto")
        } else {
            requested_timezone
        };
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .user_agent("WeatherWidget/0.1 (+https://open-meteo.com/)")
        .build()
        .context("could not create the weather HTTP client")?;
    let fahrenheit = unit.eq_ignore_ascii_case("fahrenheit");
    let mut weather_url = reqwest::Url::parse("https://api.open-meteo.com/v1/forecast")
        .context("invalid Open-Meteo forecast URL")?;
    weather_url
        .query_pairs_mut()
        .append_pair("latitude", &place.latitude.to_string())
        .append_pair("longitude", &place.longitude.to_string())
        .append_pair("timezone", effective_timezone)
        .append_pair(
            "temperature_unit",
            if fahrenheit { "fahrenheit" } else { "celsius" },
        )
        .append_pair("wind_speed_unit", "kmh")
        .append_pair(
            "current",
            "temperature_2m,relative_humidity_2m,apparent_temperature,is_day,weather_code,wind_speed_10m,wind_direction_10m",
        )
        .append_pair(
            "hourly",
            "temperature_2m,precipitation_probability,relative_humidity_2m,wind_speed_10m,weather_code,apparent_temperature,uv_index,is_day",
        )
        .append_pair(
            "daily",
            "temperature_2m_max,temperature_2m_min,precipitation_probability_max,relative_humidity_2m_max,wind_speed_10m_max,sunrise,sunset,weather_code,uv_index_max",
        )
        .append_pair("forecast_days", &FORECAST_DAYS.to_string());

    let weather: WeatherResponse = client
        .get(weather_url)
        .send()
        .with_context(|| format!("could not fetch weather for '{}'", place.display_name))?
        .error_for_status()
        .with_context(|| {
            format!(
                "Open-Meteo rejected the forecast request for '{}' (timezone '{effective_timezone}')",
                place.display_name
            )
        })?
        .json()
        .context("invalid Open-Meteo forecast response")?;

    let hourly = hourly_from(&weather);
    let daily = daily_from(&weather);
    if hourly.is_empty() || daily.is_empty() {
        bail!("Open-Meteo returned an incomplete forecast");
    }

    Ok(WeatherSnapshot {
        city: place.display_name.to_string(),
        requested_city: place.requested_city.to_string(),
        requested_country: place.requested_country.to_string(),
        requested_latitude: Some(place.latitude),
        requested_longitude: Some(place.longitude),
        timezone: weather.timezone.clone(),
        temperature_unit: if fahrenheit {
            "fahrenheit".into()
        } else {
            "celsius".into()
        },
        updated_at: Utc::now(),
        current_temperature: weather.current.temperature_2m,
        condition: weather_code_name(weather.current.weather_code),
        humidity: weather.current.relative_humidity_2m,
        wind_speed: weather.current.wind_speed_10m,
        weather_code: Some(weather.current.weather_code),
        apparent_temperature: weather.current.apparent_temperature,
        // Open-Meteo has no current UV variable; the first hourly entry is
        // the current hour, so its UV index is the current value.
        uv_index: hourly.first().and_then(|hour| hour.uv_index),
        is_day: weather.current.is_day.map(|value| value != 0),
        wind_direction: weather.current.wind_direction_10m,
        utc_offset_seconds: weather.utc_offset_seconds,
        hourly,
        daily,
    })
}

pub fn validate_coordinates(latitude: f64, longitude: f64) -> Result<()> {
    if !latitude.is_finite()
        || !longitude.is_finite()
        || !(-90.0..=90.0).contains(&latitude)
        || !(-180.0..=180.0).contains(&longitude)
    {
        bail!("coordinates must be a valid latitude (-90..90) and longitude (-180..180)");
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
struct ReverseGeocodingResponse {
    address: Option<ReverseAddress>,
}

#[derive(Debug, Deserialize)]
struct ReverseAddress {
    city: Option<String>,
    town: Option<String>,
    village: Option<String>,
    municipality: Option<String>,
    county: Option<String>,
    state: Option<String>,
    country: Option<String>,
}

fn reverse_geocode(
    latitude: f64,
    longitude: f64,
    language: &str,
) -> Result<Option<(String, String)>> {
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .user_agent("WeatherWidget/0.1 (Windows desktop weather application)")
        .build()
        .context("could not create the reverse-geocoding HTTP client")?;
    let mut url = reqwest::Url::parse("https://nominatim.openstreetmap.org/reverse")
        .context("invalid reverse-geocoding URL")?;
    url.query_pairs_mut()
        .append_pair("lat", &latitude.to_string())
        .append_pair("lon", &longitude.to_string())
        .append_pair("format", "jsonv2")
        .append_pair("addressdetails", "1")
        .append_pair("zoom", "10")
        .append_pair(
            "accept-language",
            if language.eq_ignore_ascii_case("vi") {
                "vi"
            } else {
                "en"
            },
        );
    let response: ReverseGeocodingResponse = client
        .get(url)
        .send()
        .context("could not reverse-geocode the detected coordinates")?
        .error_for_status()
        .context("reverse-geocoding service rejected the request")?
        .json()
        .context("invalid reverse-geocoding response")?;
    let Some(address) = response.address else {
        return Ok(None);
    };
    let city = address
        .city
        .or(address.town)
        .or(address.village)
        .or(address.municipality)
        .or(address.county)
        .or(address.state)
        .unwrap_or_default();
    if city.is_empty() {
        return Ok(None);
    }
    Ok(Some((city, address.country.unwrap_or_default())))
}

pub struct LocationAccessRequest(
    windows::Foundation::IAsyncOperation<windows::Devices::Geolocation::GeolocationAccessStatus>,
);

pub fn begin_location_access() -> Result<LocationAccessRequest> {
    use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_SINGLETHREADED};

    unsafe {
        RoInitialize(RO_INIT_SINGLETHREADED)
            .context("Windows Runtime could not be initialized for location access")?;
    }
    let result = windows::Devices::Geolocation::Geolocator::RequestAccessAsync()
        .context("Windows could not request location permission");
    unsafe { RoUninitialize() };
    result.map(LocationAccessRequest)
}

pub fn detect_current_location(
    access: LocationAccessRequest,
    language: &str,
) -> Result<DetectedLocation> {
    use windows::{
        Devices::Geolocation::{GeolocationAccessStatus, Geolocator, PositionStatus},
        Foundation::TimeSpan,
        Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
    };

    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)
            .context("Windows Runtime could not be initialized for location access")?;
    }
    let result = (|| {
        match access
            .0
            .get()
            .context("could not read Windows location permission status")?
        {
            GeolocationAccessStatus::Allowed => {}
            GeolocationAccessStatus::Denied => {
                bail!("Location access was denied. Enable Location services and desktop app access in Windows Settings > Privacy & security > Location.")
            }
            _ => bail!("Windows did not grant location access."),
        }

        let locator =
            Geolocator::new().context("Windows could not create the location provider")?;
        match locator
            .LocationStatus()
            .context("could not read Windows location service status")?
        {
            PositionStatus::Disabled => {
                bail!("Windows Location services are turned off. Enable them in Settings > Privacy & security > Location.")
            }
            PositionStatus::NotAvailable => {
                bail!("This device does not have an available location source.")
            }
            PositionStatus::NoData => {
                bail!("Windows has no location fix yet. Check Location services and try again.")
            }
            _ => {}
        }

        let position = locator
            .GetGeopositionAsyncWithAgeAndTimeout(
                TimeSpan { Duration: 0 },
                TimeSpan {
                    Duration: 30 * 10_000_000,
                },
            )
            .context("Windows could not start location detection")?
            .get()
            .map_err(|error| {
                anyhow::anyhow!(
                    "Location detection timed out or failed. Check Windows Location services and privacy permissions: {error}"
                )
            })?;
        let geopoint = position
            .Coordinate()
            .context("Windows returned a position without coordinates")?
            .Point()
            .context("Windows returned an invalid coordinate point")?
            .Position()
            .context("Windows could not read the location coordinates")?;
        let latitude = geopoint.Latitude;
        let longitude = geopoint.Longitude;
        validate_coordinates(latitude, longitude)?;

        match reverse_geocode(latitude, longitude, language) {
            Ok(Some((city, country))) => Ok(DetectedLocation {
                city,
                country,
                latitude,
                longitude,
                status: "Location detected. Review it, then click Save.".into(),
            }),
            Ok(None) => Ok(DetectedLocation {
                city: "Current location".into(),
                country: String::new(),
                latitude,
                longitude,
                status: "Coordinates detected; no city name was found. You can still save this location.".into(),
            }),
            Err(error) => Ok(DetectedLocation {
                city: "Current location".into(),
                country: String::new(),
                latitude,
                longitude,
                status: format!(
                    "Coordinates detected, but reverse geocoding failed: {error:#}. You can still save this location."
                ),
            }),
        }
    })();
    unsafe { RoUninitialize() };
    result
}

fn weather_code_name(code: u8) -> String {
    match code {
        0 => "Clear",
        1 => "Mainly clear",
        2 => "Partly cloudy",
        3 => "Cloudy",
        45 | 48 => "Fog",
        51 | 53 | 55 => "Drizzle",
        56 | 57 => "Freezing drizzle",
        61 | 63 | 65 => "Rain",
        66 | 67 => "Freezing rain",
        71 | 73 | 75 | 77 => "Snow",
        80..=82 => "Rain showers",
        85 | 86 => "Snow showers",
        95 => "Thunderstorm",
        96 | 99 => "Thunderstorm with hail",
        _ => "Unknown",
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nullable_open_meteo_arrays() {
        let response: WeatherResponse = serde_json::from_str(
            r#"{
                "timezone": "Asia/Bangkok",
                "utc_offset_seconds": 25200,
                "current": {
                    "time": "2026-12-22T21:45",
                    "temperature_2m": 27.4,
                    "relative_humidity_2m": 67,
                    "apparent_temperature": 30.1,
                    "is_day": 0,
                    "wind_speed_10m": 2.2,
                    "weather_code": 1
                },
                "hourly": {
                    "time": ["2026-12-22T21:00", "2026-12-22T22:00"],
                    "temperature_2m": [27.8, null],
                    "precipitation_probability": [null, 10],
                    "relative_humidity_2m": [67, null],
                    "wind_speed_10m": [1.7, null],
                    "weather_code": [3, null],
                    "apparent_temperature": [29.0, null],
                    "uv_index": [0.0, null],
                    "is_day": [0, null]
                },
                "daily": {
                    "time": ["2026-12-22"],
                    "temperature_2m_max": [31.1],
                    "temperature_2m_min": [21.8],
                    "precipitation_probability_max": [null],
                    "relative_humidity_2m_max": [86],
                    "wind_speed_10m_max": [6.7],
                    "sunrise": ["2026-12-22T06:36"],
                    "sunset": [null],
                    "weather_code": [61],
                    "uv_index_max": [7.4]
                }
            }"#,
        )
        .expect("sample response should parse");
        assert_eq!(response.utc_offset_seconds, Some(25_200));

        let hourly = hourly_from(&response);
        assert_eq!(hourly.len(), 1);
        assert_eq!(hourly[0].time.format("%H:%M").to_string(), "21:00");
        assert_eq!(hourly[0].precipitation_probability, None);
        assert_eq!(hourly[0].weather_code, Some(3));
        assert_eq!(hourly[0].apparent_temperature, Some(29.0));
        assert_eq!(hourly[0].uv_index, Some(0.0));
        assert_eq!(hourly[0].is_day, Some(false));

        let daily = daily_from(&response);
        assert_eq!(daily.len(), 1);
        assert_eq!(daily[0].precipitation_probability, None);
        assert!(daily[0].sunset.is_none());
        assert_eq!(daily[0].weather_code, Some(61));
        assert_eq!(daily[0].uv_index_max, Some(7.4));
    }

    #[test]
    fn ten_days_are_kept_in_order() {
        let day = |index: i64| {
            (NaiveDate::from_ymd_opt(2026, 12, 26).unwrap() + chrono::Duration::days(index))
                .to_string()
        };
        // One more than asked for, to see the limit.
        let days = FORECAST_DAYS as i64 + 1;
        let response: WeatherResponse = serde_json::from_value(serde_json::json!({
            "timezone": "Asia/Bangkok",
            "current": {"time": "2026-12-26T21:45", "temperature_2m": 12.0, "weather_code": 1},
            "hourly": {"time": [], "temperature_2m": []},
            "daily": {
                "time": (0..days).map(day).collect::<Vec<_>>(),
                "temperature_2m_max": (0..days).map(|i| 20 + i).collect::<Vec<_>>(),
                "temperature_2m_min": (0..days).map(|i| 10 + i).collect::<Vec<_>>(),
                "sunrise": null,
                "sunset": null
            }
        }))
        .expect("ten-day response should parse");
        let daily = daily_from(&response);
        assert_eq!(daily.len(), 10);
        assert_eq!(daily[0].date.to_string(), "2026-12-26");
        assert_eq!(daily[9].date.to_string(), "2027-01-04");
        assert_eq!(daily[9].temperature_max, 29.0);
    }

    #[test]
    #[ignore = "uses the network"]
    fn open_meteo_returns_ten_complete_days() {
        for unit in ["celsius", "fahrenheit"] {
            let weather = fetch_location(
                "Hanoi",
                "Vietnam",
                Some(21.0245),
                Some(105.8412),
                "auto",
                unit,
                "en",
            )
            .unwrap();
            assert_eq!(weather.daily.len(), FORECAST_DAYS);
            assert_eq!(weather.daily[0].date, weather.hourly[0].time.date());
            assert_eq!(weather.utc_offset_seconds, Some(7 * 3600));
            for pair in weather.daily.windows(2) {
                assert_eq!(pair[1].date - pair[0].date, chrono::Duration::days(1));
            }
            assert!(weather.daily.iter().all(|day| day.weather_code.is_some()));
            assert!((0.0..=360.0).contains(&weather.wind_direction.unwrap()));
        }
    }

    #[test]
    fn display_name_includes_region_and_country() {
        let place = CityResult {
            id: None,
            name: "Ho Chi Minh City".into(),
            region: Some("Ho Chi Minh".into()),
            country: Some("Vietnam".into()),
            latitude: 10.8231,
            longitude: 106.6297,
            timezone: Some("Asia/Ho_Chi_Minh".into()),
        };
        assert_eq!(
            place.display_name(),
            "Ho Chi Minh City, Ho Chi Minh, Vietnam"
        );
    }

    #[test]
    fn the_nearest_place_is_chosen_for_names() {
        let place = |id, name: &str, latitude, longitude| CityResult {
            id: Some(id),
            name: name.into(),
            region: None,
            country: None,
            latitude,
            longitude,
            timezone: None,
        };
        let results = [
            place(1, "Tokyo", 35.6895, 139.6917),
            place(2, "Nhật Bản", 35.6854, 139.7531),
            place(3, "Hà Nội", 20.4737, 106.0229),
            place(4, "Hà Nội", 21.0245, 105.8412),
        ];
        let find = |at, name: &str| {
            nearest_place(&results, at, |other| other == name).and_then(|place| place.id)
        };
        assert_eq!(find(Some((35.68536, 139.7531)), "Nhật Bản"), Some(2));
        assert_eq!(find(Some((20.9908, 105.7958)), "Hà Nội"), Some(4));
        // Neither a namesake elsewhere nor another name nearby.
        assert_eq!(find(Some((10.0, 100.0)), "Hà Nội"), None);
        assert_eq!(find(Some((20.9908, 105.7958)), "Hà Đông"), None);
        assert_eq!(find(None, "Tokyo"), Some(1));
    }

    #[test]
    #[ignore = "uses the network"]
    fn place_names_are_found_in_both_languages() {
        for (name, at, vi, en) in [
            ("Nhật Bản", (35.68536, 139.7531), "Nhật Bản", "Japan"),
            ("Hà Nội", (20.99081, 105.79584), "Việt Nam", "Vietnam"),
            ("Bắc Kinh", (39.9075, 116.39723), "Trung Quốc", "China"),
        ] {
            let names = find_local_names(None, name, Some(at), |other| other == name)
                .unwrap()
                .unwrap();
            println!("{names:?}");
            assert!(names.vi.country.contains(vi), "{names:?}");
            assert!(names.en.country.contains(en), "{names:?}");
        }
    }

    #[test]
    fn coordinate_validation_rejects_non_finite_and_out_of_range_values() {
        assert!(validate_coordinates(90.0, 180.0).is_ok());
        assert!(validate_coordinates(f64::NAN, 0.0).is_err());
        assert!(validate_coordinates(91.0, 0.0).is_err());
        assert!(validate_coordinates(0.0, -181.0).is_err());
    }
}

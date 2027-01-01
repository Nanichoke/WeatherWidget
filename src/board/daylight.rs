//! Where the sun and the moon stand and how dark it is, from the clock of the
//! shown city and its sunrise and sunset. Pure functions: no clock of this PC.

use crate::weather::WeatherSnapshot;
use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, Utc};

const DAY_MINUTES: f32 = 24.0 * 60.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    /// From the first light until the sun stands high enough to lose its red.
    Dawn,
    Day,
    /// From the first gold of the afternoon to the last light.
    Dusk,
    Night,
}

/// Every number changes smoothly from minute to minute.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Daylight {
    pub(super) phase: Phase,
    /// The sun's way over the sky: 0 at sunrise, 0.5 in the middle of the day,
    /// 1 at sunset, a little outside of that while it sinks below the hills.
    pub(super) sun: Option<f32>,
    /// The same for the moon, from sunset to sunrise.
    pub(super) moon: Option<f32>,
    /// 0 by day, 1 at night.
    pub(super) dark: f32,
    /// Colour of a low sun, 0 to 1.
    pub(super) glow: f32,
}

impl Daylight {
    /// The middle of a day.
    pub(super) const NOON: Self = Self {
        phase: Phase::Day,
        sun: Some(0.5),
        moon: None,
        dark: 0.0,
        glow: 0.0,
    };
}

/// 0 below `from`, 1 above `to`, without a kink in between.
pub(super) fn smooth(value: f32, from: f32, to: f32) -> f32 {
    let share = ((value - from) / (to - from)).clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

fn minutes(span: Duration) -> f32 {
    span.num_milliseconds() as f32 / 60_000.0
}

/// Sun and sky at a local time, from the sunrise and sunset next to it.
/// Near the poles both are the same when the sun does not rise, and a whole
/// day apart when it does not set.
pub(super) fn daylight(
    local: NaiveDateTime,
    sunrise: NaiveDateTime,
    sunset: NaiveDateTime,
) -> Daylight {
    let length = minutes(sunset - sunrise);
    if length <= 0.0 || length >= DAY_MINUTES {
        let clock = minutes(local - local.date().and_time(chrono::NaiveTime::MIN)) / DAY_MINUTES;
        return if length <= 0.0 {
            Daylight {
                phase: Phase::Night,
                sun: None,
                moon: Some(clock),
                dark: 1.0,
                glow: 0.0,
            }
        } else {
            Daylight {
                sun: Some(clock.clamp(0.08, 0.92)),
                glow: 0.25,
                ..Daylight::NOON
            }
        };
    }
    let risen = minutes(local - sunrise);
    let left = minutes(sunset - local);
    // Minutes inside the day, negative outside of it.
    let inside = risen.min(left);
    let dark = 1.0 - smooth(inside, -80.0, 45.0);
    let glow = smooth(inside, -65.0, -10.0) * (1.0 - smooth(inside, 15.0, 110.0));
    let phase = match (risen < left, inside) {
        (_, ..=-80.0) => Phase::Night,
        (_, 110.0..) => Phase::Day,
        (true, _) => Phase::Dawn,
        (false, _) => Phase::Dusk,
    };
    let night = DAY_MINUTES - length;
    let moon = if left < 0.0 {
        Some(-left / night)
    } else if risen < 0.0 {
        Some(1.0 + risen / night)
    } else {
        None
    };
    Daylight {
        phase,
        // Below the hills it is out of sight soon.
        sun: (inside > -20.0).then_some(risen / length),
        moon: moon.filter(|way| (0.0..=1.0).contains(way)),
        dark,
        glow,
    }
}

/// The sky over the shown city now.
pub(super) fn city_daylight(weather: &WeatherSnapshot, now: DateTime<Utc>) -> Daylight {
    let local = weather.city_time(now);
    // Far in the north the sun may set after midnight, so the day before and the
    // day after count too: the nearest one decides.
    let apart = |(sunrise, sunset): &(NaiveDateTime, NaiveDateTime)| {
        (*sunrise - local)
            .max(local - *sunset)
            .max(Duration::zero())
    };
    let (sunrise, sunset) = [0, -1, 1]
        .into_iter()
        .map(|days| sun_times(weather, local.date() + Duration::days(days)))
        .min_by_key(apart)
        .expect("three days");
    daylight(local, sunrise, sunset)
}

/// Sunrise and sunset of a date. A day without them, or outside the forecast,
/// takes those of the nearest day; without any, the sun shines from 6 to 18.
fn sun_times(weather: &WeatherSnapshot, date: NaiveDate) -> (NaiveDateTime, NaiveDateTime) {
    let known = weather
        .daily
        .iter()
        .filter_map(|day| Some((day.date, day.sunrise?, day.sunset?)))
        .filter(|(day, sunrise, sunset)| {
            (*sunrise - day.and_time(chrono::NaiveTime::MIN)).num_days() == 0
                && (0..=24 * 60).contains(&(*sunset - *sunrise).num_minutes())
        })
        .min_by_key(|(day, ..)| (*day - date).abs());
    match known {
        Some((day, sunrise, sunset)) => (sunrise + (date - day), sunset + (date - day)),
        None => {
            let midnight = date.and_time(chrono::NaiveTime::MIN);
            (
                midnight + Duration::hours(6),
                midnight + Duration::hours(18),
            )
        }
    }
}

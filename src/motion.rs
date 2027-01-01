//! Short transitions of the main board: fast at first, then slowing down. They
//! ask for frames only until they have arrived.

use eframe::egui;

/// Maximizing the board and bringing it back.
pub(crate) const BOARD_SECONDS: f32 = 0.22;
/// Parts that change their arrangement.
pub(crate) const PANEL_SECONDS: f32 = 0.2;
/// Between the ring of the circle board and one of its panels.
pub(crate) const CIRCLE_SECONDS: f32 = 0.22;
/// From one style of the board to the other.
pub(crate) const STYLE_SECONDS: f32 = 0.24;
/// From one landscape to the next, with its light, weather and snow.
pub(crate) const LANDSCAPE_SECONDS: f32 = 0.7;

/// Cubic: seven eighths of the way are done after half of the time.
pub(crate) fn ease_out(share: f64) -> f64 {
    1.0 - (1.0 - share.clamp(0.0, 1.0)).powi(3)
}

/// Some numbers on their way to others.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Glide<const N: usize> {
    from: [f64; N],
    to: [f64; N],
    started: f64,
    seconds: f64,
}

impl<const N: usize> Glide<N> {
    pub(crate) fn new(from: [f64; N], to: [f64; N], now: f64, seconds: f32) -> Self {
        Self {
            from,
            to,
            started: now,
            seconds: seconds.max(0.0) as f64,
        }
    }

    /// The exact goal once the time is over.
    pub(crate) fn at(&self, now: f64) -> [f64; N] {
        if self.done(now) {
            return self.to;
        }
        let way = ease_out((now - self.started) / self.seconds);
        std::array::from_fn(|index| {
            let (from, to) = (self.from[index], self.to[index]);
            from + (to - from) * way
        })
    }

    /// The larger end of the way of one of the numbers.
    pub(crate) fn largest(&self, index: usize) -> f64 {
        self.from[index].max(self.to[index])
    }

    pub(crate) fn done(&self, now: f64) -> bool {
        // Also when the clock went back.
        self.seconds <= 0.0 || !(0.0..self.seconds).contains(&(now - self.started))
    }
}

/// `goal`, reached step by step whenever it changes. A new goal on the way
/// starts from the value of that moment, so quick changes never jump. With 0
/// `seconds`, at the first call and after a break it is there at once.
pub(crate) fn glide(ctx: &egui::Context, id: egui::Id, goal: f32, seconds: f32) -> f32 {
    /// Nothing was drawn for so long that nobody saw the last value.
    const BREAK: f64 = 1.0;
    let now = ctx.input(|input| input.time);
    let goal = [goal as f64];
    let known = ctx
        .data(|data| data.get_temp::<(Glide<1>, f64)>(id))
        .filter(|(_, seen)| (0.0..BREAK).contains(&(now - seen)));
    let glide = match known {
        Some((glide, _)) if glide.to == goal && seconds > 0.0 => glide,
        Some((glide, _)) => Glide::new(glide.at(now), goal, now, seconds),
        None => Glide::new(goal, goal, now, 0.0),
    };
    ctx.data_mut(|data| data.insert_temp(id, (glide, now)));
    if !glide.done(now) {
        ctx.request_repaint();
    }
    glide.at(now)[0] as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glide_slows_down_and_ends_exactly_at_its_goal() {
        let glide = Glide::new([10.0, -4.0], [110.0, 6.0], 5.0, 0.25);
        assert_eq!(glide.at(5.0), [10.0, -4.0]);
        assert_eq!(glide.at(5.25), [110.0, 6.0]);
        assert_eq!(glide.at(99.0), [110.0, 6.0]);
        assert_eq!(glide.at(4.0), [110.0, 6.0]);
        assert!(!glide.done(5.24) && glide.done(5.25));
        let places: Vec<_> = (0..=20)
            .map(|step| glide.at(5.0 + step as f64 * 0.01)[0])
            .collect();
        let steps: Vec<_> = places.windows(2).map(|pair| pair[1] - pair[0]).collect();
        assert!(steps.iter().all(|step| *step > 0.0), "{steps:?}");
        assert!(
            steps.windows(2).all(|pair| pair[1] <= pair[0] + 1e-9),
            "{steps:?}"
        );
        // Without animation it is there at once.
        assert_eq!(Glide::new([1.0], [2.0], 5.0, 0.0).at(5.0), [2.0]);
    }

    #[test]
    fn values_turn_round_without_a_jump_and_then_stand_still() {
        let ctx = egui::Context::default();
        let at = |time: f64, goal: f32, seconds: f32| {
            let input = egui::RawInput {
                time: Some(time),
                ..Default::default()
            };
            let mut seen = 0.0;
            let output = ctx.run(input, |ctx| {
                seen = glide(ctx, egui::Id::new("value"), goal, seconds);
            });
            let wait = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            (seen, wait.is_zero())
        };
        // The first passes of a context ask for frames by themselves.
        for step in 0..5 {
            assert_eq!(at(1.0 + step as f64 * 0.01, 0.0, 0.2).0, 0.0);
        }
        assert_eq!(at(1.05, 0.0, 0.2), (0.0, false));
        assert_eq!(at(1.10, 1.0, 0.2), (0.0, true));
        let (up, _) = at(1.15, 1.0, 0.2);
        assert!((0.4..0.9).contains(&up));
        // Back again before it arrived.
        assert!((at(1.15, 0.0, 0.2).0 - up).abs() < 1e-6);
        let (down, moving) = at(1.16, 0.0, 0.2);
        assert!(down < up && down > up - 0.25 && moving);
        assert_eq!(at(1.36, 0.0, 0.2).0, 0.0);
        assert!(!at(1.40, 0.0, 0.2).1);
        // Less motion wanted, or not seen for a while: at once.
        assert_eq!(at(1.41, 1.0, 0.0), (1.0, false));
        assert_eq!(at(9.0, 0.0, 0.2).0, 0.0);
    }
}

use gpui::{ScrollDelta, ScrollWheelEvent, TouchPhase};
use std::time::{Duration, Instant};

// GPUI multiplies WM_MOUSEWHEEL detents by the Windows scroll-line setting.
pub(super) fn notches(lines: f32) -> f32 {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{
            SPI_GETWHEELSCROLLLINES, SystemParametersInfoW,
        };
        let mut lines_per_notch = 0_u32;
        let result = unsafe {
            SystemParametersInfoW(
                SPI_GETWHEELSCROLLLINES,
                0,
                Some((&raw mut lines_per_notch).cast()),
                Default::default(),
            )
        };
        lines
            / if result.is_ok() && lines_per_notch > 0 {
                lines_per_notch as f32
            } else {
                3.
            }
    }
    #[cfg(not(windows))]
    {
        // GPUI reports 1.0 line per discrete mouse-wheel notch on macOS and Linux.
        lines
    }
}

fn current_input_is_touchpad() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Input::{
            GetCurrentInputMessageSource, IMDT_TOUCHPAD, INPUT_MESSAGE_SOURCE,
        };
        let mut source = INPUT_MESSAGE_SOURCE::default();
        unsafe { GetCurrentInputMessageSource(&mut source) }.is_ok()
            && source.deviceType == IMDT_TOUCHPAD
    }
    #[cfg(not(windows))]
    {
        false
    }
}

const GESTURE_IDLE: Duration = Duration::from_millis(180);
const PIXELS_PER_TURN: f32 = 48.;

#[derive(Default)]
pub(super) struct PageWheel {
    last: Option<Instant>,
    precise: bool,
    distance: f32,
    turned: bool,
}

impl PageWheel {
    /// None leaves horizontal scrolling to the viewport. Some(0) consumes a
    /// partial gesture or its inertia so the parent cannot scroll the page.
    pub(super) fn pages(&mut self, event: &ScrollWheelEvent) -> Option<isize> {
        if matches!(event.touch_phase, TouchPhase::Started) {
            *self = Self::default();
        }
        let (x, y) = match event.delta {
            ScrollDelta::Lines(d) => (d.x, d.y),
            ScrollDelta::Pixels(d) => (f32::from(d.x), f32::from(d.y)),
        };
        let pages = (y != 0. && y.abs() >= x.abs()).then(|| {
            let (distance, precise) = match event.delta {
                ScrollDelta::Pixels(_) => (-y / PIXELS_PER_TURN, true),
                ScrollDelta::Lines(_) => {
                    let touchpad = current_input_is_touchpad();
                    (-notches(y), touchpad)
                }
            };
            self.steps(distance, precise, Instant::now())
        });
        if matches!(event.touch_phase, TouchPhase::Ended) {
            *self = Self::default();
        }
        pages
    }

    fn steps(&mut self, distance: f32, precise: bool, now: Instant) -> isize {
        if self.last.is_some_and(|last| now - last >= GESTURE_IDLE) {
            *self = Self::default();
        }
        self.last = Some(now);
        // GPUI emits only Moved on Windows. Some drivers also omit the device
        // type, but fractional detents identify a fine-grained input stream.
        self.precise |= precise || (distance - distance.round()).abs() > 0.001;
        if !self.precise {
            self.turned = true;
            return distance.round() as isize;
        }
        if self.turned {
            return 0;
        }
        self.distance += distance;
        if self.distance.abs() < 1. - 0.0001 {
            return 0;
        }
        self.turned = true;
        self.distance.signum() as isize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_detents_turn_independently_even_at_the_same_time() {
        let now = Instant::now();
        let mut wheel = PageWheel::default();
        for steps in [1, 1, 3, -2, -1] {
            assert_eq!(wheel.steps(steps as f32, false, now), steps);
        }
    }

    #[test]
    fn fine_wheel_accumulates_then_absorbs_inertia_until_idle() {
        let mut now = Instant::now();
        let mut wheel = PageWheel::default();
        for (input, expected) in [(0.25, 0), (0.25, 0), (0.5, 1), (2., 0), (0.5, 0), (-0.1, 0)] {
            now += Duration::from_millis(50);
            assert_eq!(wheel.steps(input, false, now), expected);
        }
        now += GESTURE_IDLE;
        assert_eq!(wheel.steps(-1., false, now), -1);
        assert_eq!(wheel.steps(-0.5, false, now), 0);
    }

    #[test]
    fn precise_gestures_with_large_deltas_turn_once_and_discard_stale_partial_input() {
        let mut now = Instant::now();
        let mut wheel = PageWheel::default();
        assert_eq!(wheel.steps(0.75, true, now), 0);
        now += GESTURE_IDLE;
        assert_eq!(wheel.steps(0.5, true, now), 0);
        assert_eq!(wheel.steps(4., true, now), 1);
        assert_eq!(wheel.steps(2., true, now), 0);
        now += GESTURE_IDLE;
        assert_eq!(wheel.steps(-3., true, now), -1);
    }

    #[test]
    fn pixel_gestures_ignore_horizontal_input_and_restart_on_touch_down() {
        use gpui::{point, px};
        let mut wheel = PageWheel::default();
        let mut event = ScrollWheelEvent {
            delta: ScrollDelta::Pixels(point(px(60.), px(-12.))),
            ..Default::default()
        };
        assert_eq!(wheel.pages(&event), None);
        event.delta = ScrollDelta::Pixels(point(px(0.), px(-24.)));
        assert_eq!(wheel.pages(&event), Some(0));
        assert_eq!(wheel.pages(&event), Some(1));
        assert_eq!(wheel.pages(&event), Some(0));
        event.touch_phase = TouchPhase::Started;
        event.delta = ScrollDelta::Pixels(point(px(0.), px(50.)));
        assert_eq!(wheel.pages(&event), Some(-1));
    }
}

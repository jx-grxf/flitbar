/// A number on its way to another one, fast at first and slowing down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    pub value: f32,
    target: f32,
}

impl Motion {
    pub fn at(value: f32) -> Self {
        Self { value, target: value }
    }

    pub fn jump(&mut self, to: f32) {
        *self = Self::at(to);
    }

    pub fn go(&mut self, to: f32) {
        self.target = to;
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn is_moving(&self) -> bool {
        self.value != self.target
    }

    /// Moves on by `seconds`. `pace` is the time for the first two thirds of the way, `close` is the distance
    /// nobody sees any more. Gives whether something changed.
    pub fn step(&mut self, seconds: f32, pace: f32, close: f32) -> bool {
        if !self.is_moving() {
            return false;
        }
        self.value += (self.target - self.value) * (1.0 - (-seconds / pace).exp());
        if (self.target - self.value).abs() <= close {
            self.value = self.target;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_arrives_and_then_rests() {
        for rate in [60.0, 144.0] {
            let mut motion = Motion::at(0.0);
            motion.go(100.0);
            let mut last = 0.0;
            let mut frames = 0;
            while motion.step(1.0 / rate, 0.04, 0.5) {
                assert!(motion.value > last && motion.value <= 100.0);
                last = motion.value;
                frames += 1;
            }
            assert_eq!(motion.value, 100.0);
            assert!(frames as f32 / rate < 0.3, "{frames} frames at {rate} Hz");
        }
    }
}

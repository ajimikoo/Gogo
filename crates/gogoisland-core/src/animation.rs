#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringParams {
    pub stiffness: f32,
    pub damping: f32,
    pub settle_eps: f32,
}

impl SpringParams {
    pub const fn peek_140ms() -> Self {
        Self {
            stiffness: 784.0,
            damping: 56.0,
            settle_eps: 0.002,
        }
    }

    pub const fn expand_360ms() -> Self {
        // Zeta ~ 0.75 guarantees peak overshoot <= 3% while settling cleanly within ~360ms.
        Self {
            stiffness: 225.0,
            damping: 22.6,
            settle_eps: 0.002,
        }
    }

    pub const fn collapse_260ms() -> Self {
        Self {
            stiffness: 306.25,
            damping: 35.0,
            settle_eps: 0.002,
        }
    }

    pub const fn press_90ms() -> Self {
        Self {
            stiffness: 1600.0,
            damping: 80.0,
            settle_eps: 0.003,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpringState {
    value: f32,
    velocity: f32,
    target: f32,
    params: SpringParams,
}

impl SpringState {
    pub const fn new(initial: f32) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
            params: SpringParams::collapse_260ms(),
        }
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    pub fn velocity(&self) -> f32 {
        self.velocity
    }

    pub fn target(&self) -> f32 {
        self.target
    }

    pub fn is_settled(&self) -> bool {
        (self.target - self.value).abs() <= self.params.settle_eps
            && self.velocity.abs() <= self.params.settle_eps * 10.0
    }

    pub fn set_target(&mut self, target: f32, params: SpringParams) {
        self.target = target;
        self.params = params;
    }

    pub fn snap(&mut self, target: f32) {
        self.value = target;
        self.target = target;
        self.velocity = 0.0;
    }

    pub fn step(&mut self, dt_secs: f32) {
        if self.is_settled() || dt_secs <= 0.0 {
            self.value = self.target;
            self.velocity = 0.0;
            return;
        }

        // Fixed 4ms sub-stepping keeps spring stability independent of refresh rate (60Hz/144Hz).
        let clamped_dt = dt_secs.min(0.05);
        let substeps = ((clamped_dt / 0.004).ceil() as usize).max(1);
        let sub_dt = clamped_dt / substeps as f32;

        for _ in 0..substeps {
            let accel = (self.target - self.value) * self.params.stiffness
                - self.velocity * self.params.damping;
            self.velocity += accel * sub_dt;
            self.value += self.velocity * sub_dt;
        }

        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
        }
    }
}

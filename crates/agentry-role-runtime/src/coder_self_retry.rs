/// Bounded in-runner self-retry on acceptance or self-review failure.
/// Derives from `agent_contract.md ## CoderSelfRetry`. Value 2 is the
/// doctrine default — acceptance and self-review each get up to 2 fix
/// attempts before the exitpoint emits `done failed`.
pub struct CoderSelfRetry {
    pub max_attempts: u32,
}

impl CoderSelfRetry {
    pub const DEFAULT_MAX_ATTEMPTS: u32 = 2;
    pub const DEFAULT: Self = Self {
        max_attempts: Self::DEFAULT_MAX_ATTEMPTS,
    };
}

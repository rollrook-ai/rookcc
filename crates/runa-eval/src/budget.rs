use crate::failure::Failure;

/// How much deterministic work may be done between two yields, and how large a value may grow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Budget {
    steps_left: u64,
}

impl Budget {
    /// The evaluation steps allowed between two yields.
    pub const BUDGET_STEPS: u64 = 1_000_000;
    /// The most items a list, dict or tuple may hold.
    pub const BUDGET_ITEMS: usize = 100_000;
    /// The most bytes a `str` may hold.
    pub const BUDGET_BYTES: usize = 10 * 1024 * 1024;

    /// A full budget.
    pub fn new() -> Budget {
        Budget {
            steps_left: Self::BUDGET_STEPS,
        }
    }

    /// A budget of some steps, for tests and hosts with a smaller bound.
    pub fn with_steps(steps: u64) -> Budget {
        Budget { steps_left: steps }
    }

    /// Fill the budget again, as runa-rt does at each yield.
    pub fn reset(&mut self) {
        self.steps_left = Self::BUDGET_STEPS;
    }

    /// The steps left.
    pub fn steps_left(&self) -> u64 {
        self.steps_left
    }

    /// Take one step.
    ///
    /// # Errors
    ///
    /// A `Failure` once the steps are used up.
    pub fn step(&mut self) -> Result<(), Failure> {
        self.steps(1)
    }

    /// Take some steps.
    ///
    /// # Errors
    ///
    /// A `Failure` once the steps are used up.
    pub fn steps(&mut self, count: u64) -> Result<(), Failure> {
        if self.steps_left < count {
            self.steps_left = 0;
            return Err(Failure::base(Failure::FAILURE_STEPS));
        }
        self.steps_left -= count;
        Ok(())
    }

    /// Check a container's size.
    ///
    /// # Errors
    ///
    /// A `Failure` past [`Budget::BUDGET_ITEMS`].
    pub fn check_items(&self, count: usize) -> Result<(), Failure> {
        if count > Self::BUDGET_ITEMS {
            return Err(Failure::base(format!(
                "a list, dict or tuple holds at most {} items",
                Self::BUDGET_ITEMS
            )));
        }
        Ok(())
    }

    /// Check a text's size.
    ///
    /// # Errors
    ///
    /// A `Failure` past [`Budget::BUDGET_BYTES`].
    pub fn check_bytes(&self, count: usize) -> Result<(), Failure> {
        if count > Self::BUDGET_BYTES {
            return Err(Failure::base(format!(
                "a str holds at most {} bytes",
                Self::BUDGET_BYTES
            )));
        }
        Ok(())
    }
}

impl Default for Budget {
    fn default() -> Budget {
        Budget::new()
    }
}

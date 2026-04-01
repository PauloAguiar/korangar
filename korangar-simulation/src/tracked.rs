/// A value paired with a generation counter. The generation auto-increments
/// on mutable access, allowing consumers to detect changes by comparing
/// generations without deep equality checks.
///
/// The main thread caches `last_seen_generation` and only re-applies
/// state when `generation() != last_seen`. This replaces the scattered
/// `field` + `field_generation: u64` pattern in SharedGameState.
pub struct Tracked<T> {
    value: T,
    generation: u64,
}

impl<T> Tracked<T> {
    pub fn new(value: T) -> Self {
        Self { value, generation: 0 }
    }

    /// Read the value without incrementing the generation.
    pub fn get(&self) -> &T {
        &self.value
    }

    /// Current generation counter.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Mutably access the value, incrementing the generation.
    /// Any mutation (even a no-op) bumps the counter.
    pub fn get_mut(&mut self) -> &mut T {
        self.generation += 1;
        &mut self.value
    }

    /// Replace the value entirely, incrementing the generation.
    pub fn set(&mut self, value: T) {
        self.generation += 1;
        self.value = value;
    }
}

impl<T: Default> Default for Tracked<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_generation_is_zero() {
        let tracked: Tracked<Vec<i32>> = Tracked::new(vec![]);
        assert_eq!(tracked.generation(), 0);
    }

    #[test]
    fn get_does_not_increment_generation() {
        let tracked = Tracked::new(42);
        let _ = tracked.get();
        let _ = tracked.get();
        assert_eq!(tracked.generation(), 0);
    }

    #[test]
    fn get_mut_increments_generation() {
        let mut tracked = Tracked::new(vec![1, 2, 3]);
        assert_eq!(tracked.generation(), 0);

        tracked.get_mut().push(4);
        assert_eq!(tracked.generation(), 1);

        tracked.get_mut().push(5);
        assert_eq!(tracked.generation(), 2);
    }

    #[test]
    fn set_increments_generation() {
        let mut tracked = Tracked::new(String::from("hello"));
        assert_eq!(tracked.generation(), 0);

        tracked.set(String::from("world"));
        assert_eq!(tracked.generation(), 1);
        assert_eq!(tracked.get(), "world");
    }

    #[test]
    fn default_starts_at_zero() {
        let tracked: Tracked<Vec<u8>> = Tracked::default();
        assert_eq!(tracked.generation(), 0);
        assert!(tracked.get().is_empty());
    }
}

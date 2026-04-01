/// A value paired with a generation counter for change detection.
/// The generation auto-increments on writes, allowing consumers to
/// detect changes by comparing generations without deep equality.
pub struct Generational<T> {
    value: T,
    generation: u64,
}

impl<T> Generational<T> {
    pub fn new(value: T) -> Self {
        Self { value, generation: 0 }
    }

    /// Read the value without changing the generation.
    pub fn read(&self) -> &T {
        &self.value
    }

    /// Current generation counter.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Mutably access the value, incrementing the generation.
    /// Use for in-place mutations like `state.inventory.write().push(item)`.
    pub fn write(&mut self) -> &mut T {
        self.generation += 1;
        &mut self.value
    }

    /// Replace the value entirely, incrementing the generation.
    pub fn replace(&mut self, value: T) {
        self.generation += 1;
        self.value = value;
    }

    /// Replace the value without incrementing the generation.
    /// Use when the value needs to stay in sync but the change should
    /// not trigger generation-based polling (e.g. the orchestrator
    /// unconditionally copies lobby state every pump, but only specific
    /// events should trigger a UI refresh).
    pub fn sync(&mut self, value: T) {
        self.value = value;
    }
}

impl<T: Default> Default for Generational<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initial_generation_is_zero() {
        let tracked: Generational<Vec<i32>> = Generational::new(vec![]);
        assert_eq!(tracked.generation(), 0);
    }

    #[test]
    fn read_does_not_increment_generation() {
        let tracked = Generational::new(42);
        let _ = tracked.read();
        let _ = tracked.read();
        assert_eq!(tracked.generation(), 0);
    }

    #[test]
    fn write_increments_generation() {
        let mut tracked = Generational::new(vec![1, 2, 3]);
        assert_eq!(tracked.generation(), 0);

        tracked.write().push(4);
        assert_eq!(tracked.generation(), 1);

        tracked.write().push(5);
        assert_eq!(tracked.generation(), 2);
    }

    #[test]
    fn replace_increments_generation() {
        let mut tracked = Generational::new(String::from("hello"));
        assert_eq!(tracked.generation(), 0);

        tracked.replace(String::from("world"));
        assert_eq!(tracked.generation(), 1);
        assert_eq!(tracked.read(), "world");
    }

    #[test]
    fn sync_does_not_increment_generation() {
        let mut tracked = Generational::new(42);
        assert_eq!(tracked.generation(), 0);

        tracked.sync(99);
        assert_eq!(tracked.generation(), 0);
        assert_eq!(*tracked.read(), 99);
    }

    #[test]
    fn default_starts_at_zero() {
        let tracked: Generational<Vec<u8>> = Generational::default();
        assert_eq!(tracked.generation(), 0);
        assert!(tracked.read().is_empty());
    }
}

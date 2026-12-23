//! The parts of the renderer that have to know when it starts and stops.
//!
//! Derived from `r_modules.c`. What a part does then may also change the list, so whoever
//! goes through it asks for one place after the other.

/// Up to `N` modules, in the order in which they were added.
#[derive(Debug)]
pub struct Modules<T, const N: usize> {
    list: [Option<Module<T>>; N],
}

#[derive(Clone, Copy, Debug)]
struct Module<T> {
    module: T,
    active: bool,
}

/// Why a module can't be added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// It is already there.
    Twice,
    /// There is no place left.
    Full,
}

/// What to do with a module when the renderer starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start<T> {
    /// It has to start. From now on it is active.
    Now(T),
    /// Nothing, because it was active before.
    Already(T),
}

impl<T: Copy, const N: usize> Default for Modules<T, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy, const N: usize> Modules<T, N> {
    /// An empty list.
    pub const fn new() -> Self {
        Self { list: [None; N] }
    }

    /// Adds a module that isn't active, unless `is_same` is true for one that is there.
    pub fn add(&mut self, module: T, is_same: impl Fn(&T) -> bool) -> Result<(), Error> {
        if self.list.iter().flatten().any(|old| is_same(&old.module)) {
            return Err(Error::Twice);
        }
        let free = self.list.iter_mut().find(|place| place.is_none());
        *free.ok_or(Error::Full)? = Some(Module {
            module,
            active: false,
        });
        Ok(())
    }

    /// Makes the module at a place active, if there is one.
    pub fn start(&mut self, place: usize) -> Option<Start<T>> {
        let Module { module, active } = self.list[place].as_mut()?;
        let was_active = core::mem::replace(active, true);
        Some(if was_active {
            Start::Already(*module)
        } else {
            Start::Now(*module)
        })
    }

    /// Makes the module at a place inactive. `None` if it already was, or there is none.
    pub fn stop(&mut self, place: usize) -> Option<T> {
        let module = self.active(place)?;
        self.list[place].as_mut()?.active = false;
        Some(module)
    }

    /// The module at a place, if there is one and it is active.
    pub fn active(&self, place: usize) -> Option<T> {
        let module = self.list[place].filter(|module| module.active)?;
        Some(module.module)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modules_are_added_once_while_there_is_space() {
        let mut modules = Modules::<_, 2>::new();
        let mut add = |name| modules.add(name, |old| *old == name);
        assert_eq!(add("sky"), Ok(()));
        assert_eq!(add("sky"), Err(Error::Twice));
        assert_eq!(add("text"), Ok(()));
        assert_eq!(add("sky"), Err(Error::Twice));
        assert_eq!(add("water"), Err(Error::Full));
    }

    #[test]
    fn modules_start_and_stop_once() {
        let mut modules = Modules::<_, 2>::new();
        assert_eq!(modules.start(0), None);
        assert_eq!(modules.add("sky", |_| false), Ok(()));
        assert_eq!((modules.active(0), modules.stop(0)), (None, None));
        assert_eq!(modules.start(0), Some(Start::Now("sky")));
        assert_eq!(modules.start(0), Some(Start::Already("sky")));
        assert_eq!((modules.active(0), modules.active(1)), (Some("sky"), None));
        assert_eq!((modules.stop(0), modules.stop(0)), (Some("sky"), None));
    }
}

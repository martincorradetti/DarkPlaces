//! The order in which transparent things are drawn: from the farthest to the nearest.
//!
//! The distance is divided into layers. What is in the same layer is drawn in the order
//! in which it was added.

/// Where something is in the order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Depth {
    /// Behind everything else.
    Sky,
    /// As far from the viewer as this.
    Distance(f32),
    /// In front of everything else.
    Front,
}

/// How distances are divided into layers.
#[derive(Clone, Copy, Debug)]
pub struct Layers {
    /// How many there are, at least 1.
    pub count: u16,
    /// Everything nearer than this is in the nearest layer.
    pub nearest: i32,
    /// Everything farther than this is in the same layer.
    pub farthest: i32,
}

/// What has to be drawn. Keeps its memory from one frame to the next.
#[derive(Debug)]
pub struct Queue<T> {
    items: Vec<T>,
    /// The same number, separate because only sorting needs them.
    depths: Vec<Depth>,
    farthest: f32,
    /// The items from the farthest to the nearest.
    order: Vec<u32>,
    /// The layer of each item, only for sorting.
    layers: Vec<u16>,
    /// Where the next item of each layer goes, only for sorting.
    places: Vec<u32>,
}

impl<T> Default for Queue<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> Queue<T> {
    /// An empty queue.
    pub const fn new() -> Self {
        Self {
            items: Vec::new(),
            depths: Vec::new(),
            farthest: 0.0,
            order: Vec::new(),
            layers: Vec::new(),
            places: Vec::new(),
        }
    }

    /// Removes everything.
    pub fn clear(&mut self) {
        self.items.clear();
        self.depths.clear();
        self.order.clear();
        self.farthest = 0.0;
    }

    /// Whether nothing was added.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Adds something. The distance counts for the size of the layers, also if it isn't
    /// used for the order.
    pub fn push(&mut self, item: T, depth: Depth, distance: f32) {
        self.items.push(item);
        self.depths.push(depth);
        self.farthest = larger(self.farthest, distance);
    }

    /// Finds the order. Until this is called, [`Queue::get`] returns nothing.
    pub fn sort(&mut self, layers: Layers) {
        let last = layers.count.max(1) - 1;
        let farthest = smaller(self.farthest, layers.farthest as f32);
        let scale = f32::from(last) / farthest;
        // Layers count from the farthest one here.
        let layer = |depth: &Depth| match *depth {
            Depth::Sky => 0,
            Depth::Front => last,
            Depth::Distance(distance) => {
                let distance = distance - layers.nearest as f32;
                let distance = if distance >= 0.0 {
                    smaller(distance, layers.farthest as f32)
                } else {
                    0.0
                };
                last - whole(distance * scale, last)
            }
        };

        self.places.clear();
        self.places.resize(usize::from(last) + 1, 0);
        self.layers.clear();
        self.layers.extend(self.depths.iter().map(layer));
        for &layer in &self.layers {
            self.places[usize::from(layer)] += 1;
        }
        let mut start = 0;
        for place in &mut self.places {
            start += std::mem::replace(place, start);
        }
        self.order.clear();
        self.order.resize(self.items.len(), 0);
        for (i, &layer) in self.layers.iter().enumerate() {
            let place = &mut self.places[usize::from(layer)];
            self.order[*place as usize] = i as u32;
            *place += 1;
        }
    }
}

impl<T: Copy> Queue<T> {
    /// What has to be drawn after `position` others.
    pub fn get(&self, position: usize) -> Option<T> {
        let index = *self.order.get(position)?;
        self.items.get(index as usize).copied()
    }
}

/// The larger number, or `b` if one of them isn't a number.
fn larger(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// The smaller number, or `b` if one of them isn't a number.
fn smaller(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

/// Cuts off the fraction, and limits the result. What doesn't fit into an `i32` gives 0,
/// as in C on x86.
fn whole(value: f32, max: u16) -> u16 {
    if value < 2_147_483_648.0 {
        value.min(f32::from(max)) as u16
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYERS: Layers = Layers {
        count: 11,
        nearest: 0,
        farthest: 1000,
    };

    fn order(queue: &Queue<char>) -> String {
        (0..).map_while(|i| queue.get(i)).collect()
    }

    #[test]
    fn draws_from_far_to_near() {
        let mut queue = Queue::new();
        let items = [
            ('h', Depth::Front, 90.0),
            ('n', Depth::Distance(12.0), 12.0),
            ('f', Depth::Distance(100.0), 100.0),
            ('m', Depth::Distance(55.0), 55.0),
            // In the same layer, so they stay in this order.
            ('o', Depth::Distance(19.0), 19.0),
            ('s', Depth::Sky, 3.0),
            ('p', Depth::Distance(10.0), 10.0),
        ];
        for (item, depth, distance) in items {
            queue.push(item, depth, distance);
        }
        assert_eq!(order(&queue), "");
        queue.sort(LAYERS);
        assert_eq!(order(&queue), "fsmnoph");
        queue.clear();
        queue.sort(LAYERS);
        assert_eq!(order(&queue), "");
    }

    #[test]
    fn strange_distances_are_somewhere() {
        for count in [0, 1, 2, u16::MAX] {
            let mut queue = Queue::new();
            for distance in [f32::NAN, f32::INFINITY, -1.0, 0.0, 1e-45, f32::NAN] {
                queue.push('x', Depth::Distance(distance), distance);
                queue.sort(Layers {
                    count,
                    nearest: i32::MIN,
                    farthest: i32::MAX,
                });
            }
            assert_eq!(order(&queue), "xxxxxx");
        }
    }
}

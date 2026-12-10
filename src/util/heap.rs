//! Binärer Min-Heap mit Gleitkomma-Schlüsseln für Ereignisse und Wegsuche.

#[derive(Debug, Clone)]
pub struct MinHeap<V> {
    keys: Vec<f64>,
    vals: Vec<V>,
}

impl<V> Default for MinHeap<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V> MinHeap<V> {
    pub fn new() -> Self {
        Self {
            keys: Vec::new(),
            vals: Vec::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub fn push(&mut self, key: f64, val: V) {
        self.keys.push(key);
        self.vals.push(val);
        let mut i = self.keys.len() - 1;
        while i > 0 {
            let p = (i - 1) >> 1;
            if self.keys[p] <= key {
                break;
            }
            self.keys.swap(i, p);
            self.vals.swap(i, p);
            i = p;
        }
    }

    pub fn peek_key(&self) -> Option<f64> {
        self.keys.first().copied()
    }

    pub fn pop(&mut self) -> Option<(f64, V)> {
        if self.keys.is_empty() {
            return None;
        }
        let n = self.keys.len() - 1;
        self.keys.swap(0, n);
        self.vals.swap(0, n);
        let key = self.keys.pop()?;
        let val = self.vals.pop()?;
        let n = self.keys.len();
        let mut i = 0;
        loop {
            let l = 2 * i + 1;
            if l >= n {
                break;
            }
            let r = l + 1;
            let c = if r < n && self.keys[r] < self.keys[l] {
                r
            } else {
                l
            };
            if self.keys[c] >= self.keys[i] {
                break;
            }
            self.keys.swap(i, c);
            self.vals.swap(i, c);
            i = c;
        }
        Some((key, val))
    }

    pub fn clear(&mut self) {
        self.keys.clear();
        self.vals.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod pop {
        use super::*;

        #[test]
        fn pop_returns_keys_in_ascending_order() {
            let mut h = MinHeap::new();
            for (i, k) in [5.0, 1.0, 4.0, 2.0, 3.0, 0.5].iter().enumerate() {
                h.push(*k, i);
            }
            let mut out = Vec::new();
            while let Some((k, _)) = h.pop() {
                out.push(k);
            }
            assert_eq!(out, vec![0.5, 1.0, 2.0, 3.0, 4.0, 5.0]);
        }

        #[test]
        fn pop_on_empty_heap_returns_none() {
            let mut h: MinHeap<u8> = MinHeap::new();
            assert!(h.pop().is_none());
            assert_eq!(h.peek_key(), None);
        }
    }

    mod push {
        use super::*;

        #[test]
        fn push_keeps_value_with_its_key() {
            let mut h = MinHeap::new();
            h.push(2.0, "b");
            h.push(1.0, "a");
            h.push(3.0, "c");
            assert_eq!(h.pop(), Some((1.0, "a")));
            assert_eq!(h.pop(), Some((2.0, "b")));
            assert_eq!(h.len(), 1);
        }

        #[test]
        fn clear_empties_heap() {
            let mut h = MinHeap::new();
            h.push(1.0, 1);
            h.clear();
            assert!(h.is_empty());
        }
    }
}

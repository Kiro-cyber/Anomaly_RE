//! Shader Model 6.6 Bindless Descriptor Indexing Engine
//!
//! Provides unbounded descriptor heap management, allowing HLSL shaders to index any texture
//! or buffer dynamically via `ResourceDescriptorHeap[index]` without CPU descriptor table rebinding.

use std::collections::{HashSet, VecDeque};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

pub const INVALID_DESCRIPTOR_INDEX: u32 = u32::MAX;
pub const MAX_BINDLESS_DESCRIPTORS: u32 = 1_000_000; // SM 6.6 Tier 2 / 3 limit
/// Capacity actually allocated by `Dx12Renderer`; keep descriptor tables in sync.
pub const RENDERER_BINDLESS_CAPACITY: u32 = 100_000;

/// Strongly typed 32-bit descriptor index referencing a slot in the GPU descriptor heap
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(transparent)]
pub struct DescriptorIndex(pub u32);

impl DescriptorIndex {
    pub const INVALID: DescriptorIndex = DescriptorIndex(INVALID_DESCRIPTOR_INDEX);

    #[inline(always)]
    pub fn is_valid(self) -> bool {
        self.0 != INVALID_DESCRIPTOR_INDEX
    }
}

/// Standard 32-bit push constants layout passed to HLSL Root Signature
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(C)]
pub struct PushDrawConstants {
    pub albedo_index: u32,
    pub normal_index: u32,
    pub material_index: u32,
    pub transform_index: u32,
    pub custom_param0: u32,
    pub custom_param1: u32,
    pub custom_param2: u32,
    pub custom_param3: u32,
}

#[derive(Debug, Clone, Copy)]
struct DeferredRelease {
    index: u32,
    fence_value: u64,
}

/// Thread-safe bindless descriptor index allocator with GPU fence-synchronized recycling.
///
/// Prevents GPU hazards by ensuring descriptor indices are never recycled until
/// the GPU command list referencing them has completed execution past its associated fence value.
#[derive(Default)]
struct AllocatorState {
    free_list: Vec<u32>,
    allocated: HashSet<u32>,
}

/// Recover a descriptor allocator mutex after a worker panic. Allocator state remains
/// structurally valid because each mutation is performed while holding its mutex.
fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub struct BindlessIndexAllocator {
    next_index: AtomicU32,
    state: Mutex<AllocatorState>,
    deferred_releases: Mutex<VecDeque<DeferredRelease>>,
    capacity: u32,
}

impl BindlessIndexAllocator {
    pub fn new(capacity: u32) -> Self {
        Self {
            next_index: AtomicU32::new(0),
            state: Mutex::new(AllocatorState::default()),
            deferred_releases: Mutex::new(VecDeque::new()),
            capacity: capacity.min(MAX_BINDLESS_DESCRIPTORS),
        }
    }

    /// Allocate a 32-bit descriptor index
    pub fn allocate(&self) -> Option<DescriptorIndex> {
        let mut state = lock_unpoisoned(&self.state);
        let idx = if let Some(idx) = state.free_list.pop() {
            idx
        } else {
            // Increment monotonically. Saturate at capacity instead of allowing
            // AtomicU32 wraparound to make an exhausted allocator hand out old slots.
            let idx = self
                .next_index
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                    (current < self.capacity).then_some(current + 1)
                })
                .ok()?;
            idx
        };
        let inserted = state.allocated.insert(idx);
        debug_assert!(
            inserted,
            "bindless free list contained an allocated descriptor"
        );
        Some(DescriptorIndex(idx))
    }

    /// Enqueue a descriptor for deferred release once the specified GPU fence value is signaled.
    ///
    /// This prevents in-flight GPU draw calls from reading corrupted descriptor tables.
    pub fn free_deferred(&self, index: DescriptorIndex, fence_value: u64) {
        if index.is_valid() && index.0 < self.capacity {
            let mut state = lock_unpoisoned(&self.state);
            if state.allocated.remove(&index.0) {
                drop(state);
                let mut deferred = lock_unpoisoned(&self.deferred_releases);
                // Fence values are normally monotonic, but keep the queue ordered so
                // an out-of-order retirement request cannot block an earlier fence.
                let insert_at = deferred
                    .iter()
                    .position(|entry| entry.fence_value > fence_value)
                    .unwrap_or(deferred.len());
                deferred.insert(
                    insert_at,
                    DeferredRelease {
                        index: index.0,
                        fence_value,
                    },
                );
            }
        }
    }

    /// Immediate free without fence synchronization (use ONLY for resources never submitted to GPU).
    pub fn free_immediate(&self, index: DescriptorIndex) {
        if index.is_valid() && index.0 < self.capacity {
            let mut state = lock_unpoisoned(&self.state);
            if state.allocated.remove(&index.0) {
                state.free_list.push(index.0);
            }
        }
    }

    /// Process deferred releases against the latest GPU completed fence value.
    ///
    /// Any descriptors associated with `fence_value <= completed_fence` are immediately
    /// returned to the active free list.
    pub fn retire_fences(&self, completed_fence: u64) -> usize {
        let mut deferred = lock_unpoisoned(&self.deferred_releases);
        let mut retired_count = 0;

        let mut ready = Vec::new();
        while deferred
            .front()
            .is_some_and(|front| front.fence_value <= completed_fence)
        {
            let Some(item) = deferred.pop_front() else {
                break;
            };
            ready.push(item.index);
            retired_count += 1;
        }

        if !ready.is_empty() {
            let mut state = lock_unpoisoned(&self.state);
            state.free_list.extend(ready);
        }

        retired_count
    }

    /// Get current count of descriptors pending GPU fence retirement
    pub fn pending_deferred_count(&self) -> usize {
        lock_unpoisoned(&self.deferred_releases).len()
    }

    /// Get current active descriptor count (allocated and not yet in free list)
    pub fn allocated_count(&self) -> u32 {
        lock_unpoisoned(&self.state).allocated.len() as u32
    }
}

impl Default for BindlessIndexAllocator {
    fn default() -> Self {
        Self::new(MAX_BINDLESS_DESCRIPTORS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poisoned_allocator_mutexes_are_recovered() {
        let allocator = BindlessIndexAllocator::new(4);
        let state_panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = allocator.state.lock().unwrap();
            panic!("simulated allocator worker panic");
        }));
        assert!(state_panic.is_err());
        assert_eq!(allocator.allocate(), Some(DescriptorIndex(0)));

        let deferred_panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = allocator.deferred_releases.lock().unwrap();
            panic!("simulated retirement worker panic");
        }));
        assert!(deferred_panic.is_err());
        let index = allocator.allocate().unwrap();
        allocator.free_deferred(index, 1);
        assert_eq!(allocator.retire_fences(1), 1);
    }

    #[test]
    fn test_bindless_allocation_and_immediate_free() {
        let allocator = BindlessIndexAllocator::new(10);
        let d0 = allocator.allocate().unwrap();
        let d1 = allocator.allocate().unwrap();
        assert_eq!(d0.0, 0);
        assert_eq!(d1.0, 1);
        assert_eq!(allocator.allocated_count(), 2);

        // Immediate free d0 and re-allocate
        allocator.free_immediate(d0);
        assert_eq!(allocator.allocated_count(), 1);

        let d_recycled = allocator.allocate().unwrap();
        assert_eq!(d_recycled.0, 0); // Reused slot 0
        assert_eq!(allocator.allocated_count(), 2);
    }

    #[test]
    fn duplicate_or_unowned_frees_do_not_duplicate_descriptors() {
        let allocator = BindlessIndexAllocator::new(2);
        let d0 = allocator.allocate().unwrap();

        allocator.free_immediate(d0);
        allocator.free_immediate(d0);
        allocator.free_deferred(d0, 0);
        assert_eq!(allocator.allocated_count(), 0);

        let recycled = allocator.allocate().unwrap();
        assert_eq!(recycled, d0);
        assert_eq!(allocator.allocate().unwrap().0, 1);
        assert!(allocator.allocate().is_none());
    }

    #[test]
    fn deferred_releases_are_retired_in_fence_order() {
        let allocator = BindlessIndexAllocator::new(3);
        let a = allocator.allocate().unwrap();
        let b = allocator.allocate().unwrap();
        allocator.free_deferred(a, 20);
        allocator.free_deferred(b, 10);

        assert_eq!(allocator.retire_fences(10), 1);
        assert_eq!(allocator.allocate().unwrap(), b);
        assert_eq!(allocator.retire_fences(20), 1);
        assert_eq!(allocator.allocate().unwrap(), a);
    }

    #[test]
    fn test_bindless_deferred_fence_retirement() {
        let allocator = BindlessIndexAllocator::new(10);
        let d0 = allocator.allocate().unwrap();
        let d1 = allocator.allocate().unwrap();

        // Enqueue deferred release associated with GPU fence value 100
        allocator.free_deferred(d0, 100);
        allocator.free_deferred(d1, 105);

        assert_eq!(allocator.pending_deferred_count(), 2);

        // GPU has only reached fence 99: neither descriptor should be recycled yet
        let retired = allocator.retire_fences(99);
        assert_eq!(retired, 0);
        assert_eq!(allocator.pending_deferred_count(), 2);

        // Next allocation should NOT reuse d0 (it's still in-flight on GPU)
        let d2 = allocator.allocate().unwrap();
        assert_eq!(d2.0, 2);

        // GPU reaches fence 100: d0 is safe to retire, but d1 is still in-flight
        let retired = allocator.retire_fences(100);
        assert_eq!(retired, 1);
        assert_eq!(allocator.pending_deferred_count(), 1);

        // Now allocate should reuse d0
        let d0_reused = allocator.allocate().unwrap();
        assert_eq!(d0_reused.0, 0);

        // GPU reaches fence 105: d1 is now retired
        let retired = allocator.retire_fences(105);
        assert_eq!(retired, 1);
        assert_eq!(allocator.pending_deferred_count(), 0);

        let d1_reused = allocator.allocate().unwrap();
        assert_eq!(d1_reused.0, 1);
    }
}

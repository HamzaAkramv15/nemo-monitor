//! One definition of "is memory a problem", used by every page (the Memory check, the swap check, "Why is it slow?", the slow moments in History, the report).
//! Nothing here reads how much swap is merely *occupied*: Linux parks cold pages there on purpose. A problem is programs waiting for memory (the kernel's pressure
//! numbers), swap that is being written to hard and for a while, or so little memory available that nothing more can start. Every input can be missing (`None`):
//! a kernel without pressure information is judged by what is available, and the answer says so.

use crate::diagnostics::{memory_pressure_sev, MemPressure, Sev};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MemInput {
    /// total and available memory in bytes (available already counts the reclaimable file cache)
    pub total: u64,
    pub available: u64,
    pub swap_total: u64,
    pub swap_used: u64,
    pub pressure: MemPressure,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Basis {
    /// the kernel's pressure numbers were available and decided
    Pressure,
    /// no pressure numbers: judged by what is left to start things with
    Availability,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MemVerdict {
    pub sev: Sev,
    /// part of the verdict that comes from running out of room
    pub capacity: Sev,
    /// part that comes from programs waiting and swap traffic
    pub pressure: Sev,
    pub basis: Basis,
    pub available_pct: f32,
    pub reason: &'static str,
}

pub fn assess(i: &MemInput) -> MemVerdict {
    let avail_pct = if i.total > 0 { i.available as f32 * 100.0 / i.total as f32 } else { 100.0 };
    let pressure = memory_pressure_sev(&i.pressure);
    let have_pressure = i.pressure.psi_some.is_some() || i.pressure.swap_out_bps.is_some();
    // room: a nearly empty "available" is a problem on its own (nothing more can start), a low one is only worth a note while nothing waits
    let capacity = if avail_pct < 4.0 {
        Sev::Bad
    } else if avail_pct < 8.0 {
        Sev::Warn
    } else if avail_pct < 15.0 && (!have_pressure || pressure >= Sev::Note) {
        Sev::Note
    } else {
        Sev::Good
    };
    let sev = pressure.max(capacity);
    let reason = match (sev, pressure >= capacity) {
        (Sev::Good, _) => "memory is fine",
        (_, true) => "programs are waiting for memory",
        (_, false) => "very little memory is left",
    };
    MemVerdict { sev, capacity, pressure, basis: if have_pressure { Basis::Pressure } else { Basis::Availability }, available_pct: avail_pct, reason }
}

/// the minute-by-minute test used by the History's slow moments: `psi` is the "some" 10-second average at that minute (None for samples written before it was recorded)
pub fn sample_is_short_of_memory(used_pct: f32, psi: Option<f32>, swap_out_bps: Option<f32>) -> bool {
    let avail_pct = 100.0 - used_pct;
    let p = MemPressure { psi_some: psi, psi_full: None, swap_out_bps };
    memory_pressure_sev(&p) >= Sev::Warn || avail_pct < 8.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    fn input(avail_gb: f64, psi: Option<f32>, out: Option<f32>, swap_used_gb: u64) -> MemInput {
        MemInput { total: 16 * GB, available: (avail_gb * GB as f64) as u64, swap_total: 8 * GB, swap_used: swap_used_gb * GB, pressure: MemPressure { psi_some: psi, psi_full: Some(0.0), swap_out_bps: out } }
    }

    #[test]
    fn a_full_looking_memory_with_a_lot_of_swap_parked_is_fine_when_nothing_waits() {
        // 16 GB, 3 GB available (cache counted), 6 GB parked in swap, no waiting, no swap traffic: this is how a healthy Linux machine looks
        let v = assess(&input(3.0, Some(0.0), Some(0.0), 6));
        assert_eq!(v.sev, Sev::Good, "{v:?}");
        assert_eq!(v.basis, Basis::Pressure);
    }

    #[test]
    fn waiting_for_memory_and_swap_traffic_are_what_make_it_a_problem() {
        assert_eq!(assess(&input(3.0, Some(14.0), Some(0.0), 0)).sev, Sev::Warn);
        assert_eq!(assess(&input(3.0, Some(2.0), Some(9e6), 0)).sev, Sev::Warn);
        assert_eq!(assess(&input(3.0, Some(60.0), Some(0.0), 0)).sev, Sev::Bad);
        assert_eq!(assess(&input(3.0, Some(14.0), Some(0.0), 0)).reason, "programs are waiting for memory");
    }

    #[test]
    fn almost_nothing_available_is_a_problem_even_without_waiting() {
        let v = assess(&input(1.0, Some(0.0), Some(0.0), 0));
        assert_eq!(v.sev, Sev::Warn);
        assert_eq!(v.reason, "very little memory is left");
        assert_eq!(assess(&input(0.2, Some(0.0), Some(0.0), 0)).sev, Sev::Bad);
    }

    #[test]
    fn a_kernel_without_pressure_numbers_is_judged_by_availability_and_says_so() {
        let ok = assess(&input(4.0, None, None, 6));
        assert_eq!((ok.sev, ok.basis), (Sev::Good, Basis::Availability), "swap occupancy still does not count");
        let low = assess(&input(2.0, None, None, 0));
        assert_eq!((low.sev, low.basis), (Sev::Note, Basis::Availability));
        assert_eq!(assess(&MemInput::default()).sev, Sev::Good, "no data at all is not a problem");
    }

    #[test]
    fn the_history_test_agrees_with_the_live_one() {
        // the same four situations, minute by minute
        assert!(!sample_is_short_of_memory(80.0, Some(0.0), Some(0.0)), "80 % used, nothing waiting");
        assert!(sample_is_short_of_memory(80.0, Some(25.0), None));
        assert!(sample_is_short_of_memory(95.0, None, None), "old samples without pressure: judged by what was left");
        assert!(!sample_is_short_of_memory(70.0, None, None));
        // and the live assessment gives the same answers for the same inputs
        for (used, psi, out) in [(80.0f32, Some(0.0f32), Some(0.0f32)), (80.0, Some(25.0), None), (95.0, None, None), (70.0, None, None)] {
            let live = assess(&MemInput { total: 100, available: (100.0 - used) as u64, pressure: MemPressure { psi_some: psi, psi_full: None, swap_out_bps: out }, ..Default::default() });
            assert_eq!(live.sev >= Sev::Warn, sample_is_short_of_memory(used, psi, out), "used {used} psi {psi:?}");
        }
    }
}

//! One heavy job at a time. The disk map, the internet speed test and the PC
//! speed check each load the PC or the line enough to spoil the others, so
//! they share this one slot. A bottleneck check is separate
//! (`perfcheck::is_active`): every job refuses to start during one and stops
//! if one begins.
//!
//! A job holds its `Claim` for as long as it runs (move it into the job's
//! thread or closure); dropping the claim frees the slot, panics included.

use std::sync::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)] // `Net` and `Pc` are taken by the speed test and the PC speed check.
pub enum Kind {
    /// Free up space: the disk map.
    Map,
    /// PC Health > Network: the internet speed test.
    Net,
    /// PC Health > PC health: the PC speed check.
    Pc,
    /// Free up space: Windows' own cleanup tools, run as administrator.
    Clean,
}

impl Kind {
    /// Why another job can't start while this one runs.
    pub fn busy_text(self) -> &'static str {
        match self {
            Kind::Map => "FX is mapping a drive. Try again when the map is done, or stop it in Free up space.",
            Kind::Net => "The internet speed test is running. Try again when it finishes, or stop it on the Network tab.",
            Kind::Pc => "The PC speed check is running. Try again when it finishes, or stop it on the PC health tab.",
            Kind::Clean => "Windows' cleanup tools are running for Free up space. Try again when they finish; it can take up to half an hour.",
        }
    }
}

static SLOT: Mutex<Option<Kind>> = Mutex::new(None);

fn slot() -> std::sync::MutexGuard<'static, Option<Kind>> {
    // Only an Option is kept under the lock, so a panic elsewhere can't leave it half-changed.
    SLOT.lock().unwrap_or_else(|p| p.into_inner())
}

/// Held by the running job; frees the slot when dropped.
#[derive(Debug)]
pub struct Claim(Kind);

impl Drop for Claim {
    fn drop(&mut self) {
        let mut s = slot();
        if *s == Some(self.0) {
            *s = None;
        }
    }
}

/// Takes the slot for `kind`, or says which job has it.
pub fn claim(kind: Kind) -> Result<Claim, &'static str> {
    let mut s = slot();
    if let Some(k) = *s {
        return Err(k.busy_text());
    }
    *s = Some(kind);
    Ok(Claim(kind))
}

/// The job running now, if any.
pub fn current() -> Option<Kind> {
    *slot()
}

#[cfg(test)]
mod tests {
    use super::*;

    // One test, so parallel test threads can't race on the shared slot.
    #[test]
    fn one_job_at_a_time_and_drop_frees_the_slot() {
        let a = claim(Kind::Net).expect("free slot");
        assert_eq!(current(), Some(Kind::Net));
        assert_eq!(claim(Kind::Pc).unwrap_err(), Kind::Net.busy_text());
        assert_eq!(claim(Kind::Net).unwrap_err(), Kind::Net.busy_text());
        drop(a);
        assert_eq!(current(), None);
        let b = std::thread::spawn(|| {
            let c = claim(Kind::Map).unwrap();
            panic!("job failed while holding {:?}", c.0);
        })
        .join();
        assert!(b.is_err());
        assert_eq!(current(), None, "a panicking job still frees the slot");
    }
}

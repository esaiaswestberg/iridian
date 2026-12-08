//! Finds the devices on a DMX line.

use std::collections::BTreeSet;

use super::{
    Permit, RdmError, Uid,
    message::{Class, Request, pid},
};

/// What came back when some devices were called.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Heard {
    Nothing,
    One(Uid),
    /// Several at once, or something else that cannot be understood.
    Noise,
}

/// What is needed of a line for that.
pub(crate) trait Line {
    /// Calls the devices in a range that have not been told to be silent.
    fn call(&mut self, request: &Request) -> Result<Heard, RdmError>;
    /// Sends something to all devices.
    fn broadcast(&mut self, request: &Request) -> Result<(), RdmError>;
    /// Whether a device confirms that it will be silent.
    fn mute(&mut self, request: &Request) -> Result<bool, RdmError>;
}

/// How often a device that was heard is told to be silent before it counts as noise.
const MUTE_TRIES: usize = 3;
/// How often devices are called before it is certain that there are no more.
const QUIET: usize = 2;
/// How often devices can be called, and more for each one that was found. It only takes that many if something is broken.
const MAX_CALLS: usize = 500;
const MAX_CALLS_PER_DEVICE: usize = 200;

/// Finds all devices: whenever several answer, it calls one half of them and then the other. Those
/// that were heard are silenced, so that the others can be, too.
pub(crate) fn search(
    line: &mut impl Line,
    permit: &Permit,
    found: &mut dyn FnMut(usize),
) -> Result<BTreeSet<Uid>, RdmError> {
    let mut transaction = 0u8;
    let mut request = |to, pid, data| {
        transaction = transaction.wrapping_add(1);
        Request {
            to,
            transaction,
            class: Class::Discovery,
            pid,
            data,
        }
    };
    let mut devices = BTreeSet::<Uid>::new();
    let mut calls = 0;
    // Twice, as nobody confirms it.
    for _ in 0..2 {
        line.broadcast(&request(Uid::ALL, pid::DISC_UN_MUTE, vec![]))?;
    }
    // How often all devices were called without finding another. Answers can get lost, so once is not enough.
    let mut quiet = 0;
    while quiet < QUIET {
        quiet += 1;
        let mut ranges = vec![(Uid::FIRST, Uid::LAST)];
        while let Some((first, last)) = ranges.pop() {
            permit.check()?;
            calls += 1;
            if calls > MAX_CALLS + MAX_CALLS_PER_DEVICE * devices.len() {
                let problem = "answers do not stop coming, so something on the line is broken";
                return Err(RdmError::Unavailable(problem.into()));
            }
            let data = [first.bytes(), last.bytes()].concat();
            let uid = match line.call(&request(Uid::ALL, pid::DISC_UNIQUE_BRANCH, data))? {
                Heard::Nothing => continue,
                Heard::One(uid) if (first..=last).contains(&uid) => Some(uid),
                _ => None,
            };
            // Noise can sound like a device, so it has to confirm. One that has already done so but still answers must
            // not keep others from being found.
            if let Some(uid) = uid.filter(|uid| !devices.contains(uid)) {
                let mut muted = false;
                for _ in 0..MUTE_TRIES {
                    permit.check()?;
                    muted = line.mute(&request(uid, pid::DISC_MUTE, vec![]))?;
                    if muted {
                        break;
                    }
                }
                if muted {
                    devices.insert(uid);
                    found(devices.len());
                    quiet = 0;
                    ranges.push((first, last));
                    continue;
                }
            }
            if first < last {
                let (middle, next) = first.halves(last);
                ranges.push((next, last));
                ranges.push((first, middle));
            }
        }
    }
    Ok(devices)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{super::simulator::SimulatedLine, *};

    fn find(line: &SimulatedLine) -> Vec<Uid> {
        let mut line = line.clone();
        let found = search(&mut line, &Permit::new(Arc::new(|| true)), &mut |_| {}).unwrap();
        found.into_iter().collect()
    }

    fn line(uids: &[(u16, u32)]) -> (SimulatedLine, Vec<Uid>) {
        let line = SimulatedLine::default();
        let mut uids: Vec<_> = uids.iter().map(|(m, d)| Uid::new(*m, *d)).collect();
        for uid in &uids {
            line.add(*uid, "Spot", 1, &[("Standard", 16)]);
        }
        uids.sort();
        (line, uids)
    }

    #[test]
    fn devices_that_answer_at_once_are_all_found() {
        let (empty, _) = line(&[]);
        assert_eq!(find(&empty), []);
        let (few, uids) = line(&[(0, 0), (0x4144, 7), (0x4144, 6), (0xfffe, 0xffff_fffe)]);
        assert_eq!(find(&few), uids);
        // Also if they have been found before.
        assert_eq!(find(&few), uids);
        let many: Vec<_> = (0..200)
            .map(|i| (0x1000 + i % 3, 0x77 + u32::from(i) * 13))
            .collect();
        let (many, uids) = line(&many);
        assert_eq!(find(&many), uids);
    }

    #[test]
    fn a_broken_device_does_not_hide_the_others() {
        let (line, uids) = line(&[(0x4144, 1), (0x4144, 2), (0x4144, 3)]);
        // Says that it will be silent, but is not.
        line.change(uids[1], |device| device.faults.never_silent = true);
        assert_eq!(find(&line), uids);
        // Does not even say that, so it may as well be noise.
        line.change(uids[1], |device| device.faults.deaf = true);
        assert_eq!(find(&line), [uids[0], uids[2]]);
    }

    #[test]
    fn answers_can_get_lost() {
        let (line, uids) = line(&[(0x4144, 1), (0x5000, 2), (0x6000, 3)]);
        line.lose_every(5);
        assert_eq!(find(&line), uids);
    }

    #[test]
    fn it_can_be_cancelled() {
        let (mut line, _) = line(&[(1, 1)]);
        let permit = Permit::new(Arc::new(|| true));
        permit.cancel();
        let result = search(&mut line, &permit, &mut |_| {});
        assert_eq!(result, Err(RdmError::Cancelled));
    }
}

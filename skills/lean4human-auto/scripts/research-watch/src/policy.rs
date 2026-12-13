#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (eligible && !already_dispatched)
))]
pub fn should_dispatch(eligible: bool, already_dispatched: bool) -> bool {
    eligible && !already_dispatched
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (papers_changed || activity_due)
))]
pub fn recheck_review(papers_changed: bool, activity_due: bool) -> bool {
    papers_changed || activity_due
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (ready && review && !in_flight && !replayed)
))]
pub fn may_claim(ready: bool, review: bool, in_flight: bool, replayed: bool) -> bool {
    ready && review && !in_flight && !replayed
}

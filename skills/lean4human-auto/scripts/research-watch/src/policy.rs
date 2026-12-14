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

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (same_delivery && !pending_claim && valid_transition)
))]
pub fn may_transition(same_delivery: bool, pending_claim: bool, valid_transition: bool) -> bool {
    same_delivery && !pending_claim && valid_transition
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (1 <= length && length <= 160 && all_valid)
))]
pub fn valid_id(length: usize, all_valid: bool) -> bool {
    (1 <= length && length <= 160) && all_valid
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == ((48 <= b && b <= 57) || (65 <= b && b <= 90)
        || (97 <= b && b <= 122) || b == 45)
))]
pub fn id_byte(b: u8) -> bool {
    // ASCII digits, uppercase and lowercase letters, and hyphen.
    (48 <= b && b <= 57) || (65 <= b && b <= 90) || (97 <= b && b <= 122) || b == 45
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (!has_tasks && !once && !http && !personal)
))]
pub fn ack_only(has_tasks: bool, once: bool, http: bool, personal: bool) -> bool {
    !(has_tasks || once || http || personal)
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (same_subject && same_service)
))]
pub fn verified_route(same_subject: bool, same_service: bool) -> bool {
    same_subject && same_service
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (explicit || (session && personal))
))]
pub fn private_dispatch(explicit: bool, session: bool, personal: bool) -> bool {
    explicit || (session && personal)
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (version == 2 && same_session)
))]
pub fn matches_dispatch(version: u64, same_session: bool) -> bool {
    version == 2 && same_session
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (valid && (pending || adjudicating) && !visited)
))]
pub fn review_candidate(valid: bool, pending: bool, adjudicating: bool, visited: bool) -> bool {
    valid && (pending || adjudicating) && !visited
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (unproved && prefixed && valid)
))]
pub fn proof_candidate(unproved: bool, prefixed: bool, valid: bool) -> bool {
    unproved && prefixed && valid
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (requested && valid)
))]
pub fn revision_candidate(requested: bool, valid: bool) -> bool {
    requested && valid
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (latest && all_revisable)
))]
pub fn revision_open(latest: bool, all_revisable: bool) -> bool {
    latest && all_revisable
}

pub enum Ack {
    AlreadySeen,
    ClaimPending,
    Record,
    Reject,
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures (result == Ack::AlreadySeen) == seen,
            (result == Ack::ClaimPending) == (!seen && claimed),
            (result == Ack::Record) == (!seen && !claimed && matches_pending),
            (result == Ack::Reject) == (!seen && !claimed && !matches_pending)
))]
pub fn acknowledgment(seen: bool, claimed: bool, matches_pending: bool) -> Ack {
    if seen {
        Ack::AlreadySeen
    } else if claimed {
        Ack::ClaimPending
    } else if matches_pending {
        Ack::Record
    } else {
        Ack::Reject
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (if i == 8 || i == 13 || i == 18 || i == 23 {
        b == 45
    } else if i == 14 {
        b == 52
    } else if i == 19 {
        (56 <= b && b <= 57) || (97 <= b && b <= 98)
    } else {
        (48 <= b && b <= 57) || (97 <= b && b <= 102)
    })
))]
pub fn uuid_v4_byte(i: usize, b: u8) -> bool {
    // ASCII hyphens, version 4, variant 8/9/a/b and lowercase hex digits.
    match i {
        8 | 13 | 18 | 23 => b == 45,
        14 => b == 52,
        19 => b == 56 || b == 57 || b == 97 || b == 98,
        _ => (48 <= b && b <= 57) || (97 <= b && b <= 102),
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (!matched_write || (same_delivery && !(accepted && received)))
))]
pub fn may_replace_delivery(
    matched_write: bool,
    same_delivery: bool,
    accepted: bool,
    received: bool,
) -> bool {
    !(matched_write && (!same_delivery || (accepted && received)))
}

pub enum ClaimOutcome {
    Empty,
    Assigned,
    Uncertain,
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures
        (result == ClaimOutcome::Empty) == (paper_null && assignment_missing),
        (result == ClaimOutcome::Assigned) == (!(paper_null && assignment_missing) && paper_valid && assignment_valid),
        (result == ClaimOutcome::Uncertain) == (!(paper_null && assignment_missing) && !(paper_valid && assignment_valid))
))]
pub fn claim_outcome(
    paper_null: bool,
    assignment_missing: bool,
    paper_valid: bool,
    assignment_valid: bool,
) -> ClaimOutcome {
    if paper_null && assignment_missing {
        ClaimOutcome::Empty
    } else if paper_valid && assignment_valid {
        ClaimOutcome::Assigned
    } else {
        ClaimOutcome::Uncertain
    }
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (same_request && same_subject && same_service && review && (uncertain == reconciled))
))]
pub fn may_finish_claim(
    same_request: bool,
    same_subject: bool,
    same_service: bool,
    review: bool,
    uncertain: bool,
    reconciled: bool,
) -> bool {
    same_request && same_subject && same_service && review && uncertain == reconciled
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (!staging && !pending && due)
))]
pub fn may_fetch_fallback(staging: bool, pending: bool, due: bool) -> bool {
    !staging && !pending && due
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (was_pending && !still_pending)
))]
pub fn resume_after_control(was_pending: bool, still_pending: bool) -> bool {
    was_pending && !still_pending
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (digits && width > 0 && (width == 1 || !starts_zero))
))]
pub fn valid_version_part(width: usize, digits: bool, starts_zero: bool) -> bool {
    digits && width != 0 && !(width > 1 && starts_zero)
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (valid_owner && !reserved_name && valid_chars)
))]
pub fn valid_release_repo(valid_owner: bool, reserved_name: bool, valid_chars: bool) -> bool {
    valid_owner && !reserved_name && valid_chars
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (published && stable)
))]
pub fn eligible_release(published: bool, stable: bool) -> bool {
    published && stable
}

#[cfg_attr(verus_keep_ghost, verus_spec(result =>
    ensures result == (new[0] > seen[0]
        || (new[0] == seen[0] && new[1] > seen[1])
        || (new[0] == seen[0] && new[1] == seen[1] && new[2] > seen[2]))
))]
pub fn newer_release(new: [u64; 3], seen: [u64; 3]) -> bool {
    if new[0] != seen[0] {
        new[0] > seen[0]
    } else if new[1] != seen[1] {
        new[1] > seen[1]
    } else {
        new[2] > seen[2]
    }
}

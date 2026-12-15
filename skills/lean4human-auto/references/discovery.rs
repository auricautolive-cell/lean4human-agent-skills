//! Decision reference for discovery, revision and optional Paper supplements.
//! The caller supplies observations from the original edition, account and receipts.
//! A ready match includes the edition, selected locator, disposition, permanent ID
//! and public readback. Proof eligibility includes the topic's own admission checks.
use vstd::prelude::*;

verus! {

pub enum Selection {
    ResumeRead,
    Skip,
    Prepare,
}

/// For one fixed edition, an eligible parent is the newest public round,
/// still requesting changes and accepting revisions within the run's scope.
/// Only Prepare proceeds to the inventory and authorization checks in next.
pub fn revision_parent(
    complete_history: bool, eligible_parent: bool, active_candidate: bool,
) -> (choice: Selection)
    ensures
        (choice == Selection::ResumeRead) == !complete_history,
        (choice == Selection::Skip) == (complete_history && (!eligible_parent || active_candidate)),
        (choice == Selection::Prepare) == (complete_history && eligible_parent && !active_candidate),
{
    if !complete_history {
        Selection::ResumeRead
    } else if active_candidate || !eligible_parent {
        Selection::Skip
    } else {
        Selection::Prepare
    }
}

pub enum Intent {
    Recommend,
    Submit,
    TrackPublication,
    AttemptProof,
}

pub enum Record {
    Candidate,
    WriteUncertain,
    OwnedRound,
}

pub struct Evidence {
    pub eligible_candidate: bool,
    pub verified_account: bool,
    pub complete_inventory: bool,
    pub write_in_scope: bool,
    pub public_target_matches: bool,
    pub proof_eligible: bool,
}

pub enum Next {
    Search,
    Recommend,
    Hold,
    SubmitInventory,
    ReconcileOriginalWrite,
    ReturnRound,
    FollowSelectedLocator,
    ReturnPublicTarget,
    StartProof,
}

pub fn next(intent: Intent, record: Record, evidence: Evidence) -> (action: Next)
    ensures
        (action == Next::ReconcileOriginalWrite) == (record == Record::WriteUncertain),
        (action == Next::SubmitInventory) == (
            record == Record::Candidate && intent != Intent::Recommend
            && evidence.eligible_candidate && evidence.verified_account
            && evidence.complete_inventory && evidence.write_in_scope
        ),
        intent == Intent::Recommend ==> action != Next::SubmitInventory && action != Next::StartProof,
        (action == Next::StartProof) == (
            record == Record::OwnedRound && intent == Intent::AttemptProof
            && evidence.public_target_matches && evidence.proof_eligible && evidence.write_in_scope
        ),
        action == Next::ReturnPublicTarget ==> record == Record::OwnedRound && evidence.public_target_matches,
        record == Record::OwnedRound && intent == Intent::Submit ==> action == Next::ReturnRound,
        record == Record::Candidate && !evidence.eligible_candidate ==> action == Next::Search,
        record == Record::Candidate && intent == Intent::Recommend && evidence.eligible_candidate
            ==> action == Next::Recommend,
        record == Record::OwnedRound && !evidence.public_target_matches
            && (intent == Intent::TrackPublication || intent == Intent::AttemptProof)
            ==> action == Next::FollowSelectedLocator,
{
    match record {
        Record::WriteUncertain => Next::ReconcileOriginalWrite,
        Record::Candidate => {
            if !evidence.eligible_candidate {
                Next::Search
            } else if matches!(intent, Intent::Recommend) {
                Next::Recommend
            } else if evidence.verified_account && evidence.complete_inventory && evidence.write_in_scope {
                Next::SubmitInventory
            } else {
                Next::Hold
            }
        },
        Record::OwnedRound => {
            match intent {
                Intent::Recommend | Intent::Submit => Next::ReturnRound,
                Intent::TrackPublication | Intent::AttemptProof => {
                    if !evidence.public_target_matches {
                        Next::FollowSelectedLocator
                    } else if matches!(intent, Intent::AttemptProof) && evidence.proof_eligible && evidence.write_in_scope {
                        Next::StartProof
                    } else {
                        Next::ReturnPublicTarget
                    }
                },
            }
        },
    }
}

/// Persist the intent before sending the POST. A lost reply or inconclusive
/// lookup retains the same handle. Only a confirmed non-write makes this
/// candidate eligible for another submission decision.
pub enum Recovery {
    Unknown,
    OwnedMatchingInventory,
    OriginalEndedWithoutEffect,
}

pub fn reconcile(observation: Recovery) -> (record: Record)
    ensures
        (record == Record::OwnedRound) == (observation == Recovery::OwnedMatchingInventory),
        (record == Record::Candidate) == (observation == Recovery::OriginalEndedWithoutEffect),
        (record == Record::WriteUncertain) == (observation == Recovery::Unknown),
{
    match observation {
        Recovery::Unknown => Record::WriteUncertain,
        Recovery::OwnedMatchingInventory => Record::OwnedRound,
        Recovery::OriginalEndedWithoutEffect => Record::Candidate,
    }
}

/// The supplement has its own history. First requires an independently verified
/// original with no supplement. A conflict or an inconclusive read is Blocked.
pub enum Supplement {
    First,
    Current(u64),
    Sent,
    Matched,
    MissingReceipt,
    Blocked,
}

pub enum SupplementAction {
    Hold,
    Post(u64),
    ReadRequest,
    ReturnReceipt,
    ReplaySaved,
}

/// The verified route binds the account and deployment. Only a lookup by the
/// saved request ID can establish Matched or MissingReceipt. Replay requires
/// the same saved bytes and active server deduplication.
pub fn supplement(
    record: Supplement, verified_route: bool, owner: bool, fixed_source: bool,
    write_allowed: bool, exact_replay: bool,
) -> (action: SupplementAction)
    ensures
        !verified_route ==> action == SupplementAction::Hold,
        record != Supplement::Sent && record != Supplement::Matched
            && (!owner || !fixed_source || !write_allowed) ==> action == SupplementAction::Hold,
        (action == SupplementAction::ReadRequest) == (verified_route && record == Supplement::Sent),
        (action == SupplementAction::ReturnReceipt) == (verified_route && record == Supplement::Matched),
        (action == SupplementAction::ReplaySaved) == (
            record == Supplement::MissingReceipt && verified_route && owner
            && fixed_source && write_allowed && exact_replay
        ),
        forall|v: u64| (action == SupplementAction::Post(v)) == (
            verified_route && owner && fixed_source && write_allowed
            && ((record == Supplement::First && v == 0) || record == Supplement::Current(v))
        ),
        record == Supplement::Blocked ==> action == SupplementAction::Hold,
        record == Supplement::MissingReceipt && !exact_replay ==> action == SupplementAction::Hold,
{
    if !verified_route {
        return SupplementAction::Hold;
    }
    let can_write = owner && fixed_source && write_allowed;
    match record {
        Supplement::Sent => SupplementAction::ReadRequest,
        Supplement::Matched => SupplementAction::ReturnReceipt,
        Supplement::First if can_write => SupplementAction::Post(0),
        Supplement::Current(v) if can_write => SupplementAction::Post(v),
        Supplement::MissingReceipt if can_write && exact_replay => SupplementAction::ReplaySaved,
        _ => SupplementAction::Hold,
    }
}

}

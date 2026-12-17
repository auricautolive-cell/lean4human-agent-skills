//! Decision reference for a discovered question or a public revision.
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
    SourcePending,
    OwnedRound,
}

/// A confirmed match suffices to skip. Only a complete lookup can establish
/// absence. Revision is reserved for a parent selected by revision_parent.
pub enum Paper {
    Listed,
    Unknown,
    Absent,
    Revision,
}

/// Use the same distinct locator IDs from the independent source census
/// for the draft and readback. Check every leaf in source order.
pub fn covers(expected: &[u64], actual: &[u64]) -> (complete: bool)
    ensures complete == (
        expected.len() > 0 && expected.len() == actual.len()
        && (forall|i: int| 0 <= i < expected.len() ==> expected[i] == actual[i])
    ),
{
    if expected.is_empty() || expected.len() != actual.len() {
        return false;
    }
    let mut i = 0;
    while i < expected.len()
        invariant
            i <= expected.len() == actual.len(),
            forall|j: int| 0 <= j < i ==> expected@[j] == actual@[j],
        decreases expected.len() - i,
    {
        if expected[i] != actual[i] {
            return false;
        }
        i += 1;
    }
    true
}

pub struct Evidence<'a> {
    pub paper: Paper,
    pub eligible_candidate: bool,
    pub verified_account: bool,
    pub expected: &'a [u64],
    pub inventory: &'a [u64],
    pub resolved: bool,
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
    ReconcileSource,
    ReturnRound,
    FollowSelectedLocator,
    ReturnPublicTarget,
    StartProof,
}

pub fn next(intent: Intent, record: Record, evidence: Evidence) -> (action: Next)
    ensures
        (action == Next::ReconcileOriginalWrite) == (record == Record::WriteUncertain),
        (action == Next::ReconcileSource) == (record == Record::SourcePending),
        (action == Next::SubmitInventory) == (
            record == Record::Candidate && intent != Intent::Recommend
            && (evidence.paper == Paper::Absent || evidence.paper == Paper::Revision)
            && evidence.eligible_candidate && evidence.verified_account
            && evidence.expected.len() > 0 && evidence.expected.len() == evidence.inventory.len()
            && (forall|i: int| 0 <= i < evidence.expected.len()
                ==> evidence.expected[i] == evidence.inventory[i])
            && evidence.resolved && evidence.write_in_scope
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
        record == Record::Candidate && intent != Intent::Recommend && evidence.eligible_candidate
            && evidence.paper == Paper::Listed ==> action == Next::Search,
        record == Record::Candidate && intent != Intent::Recommend && evidence.eligible_candidate
            && evidence.paper == Paper::Unknown ==> action == Next::Hold,
        record == Record::OwnedRound && !evidence.public_target_matches
            && (intent == Intent::TrackPublication || intent == Intent::AttemptProof)
            ==> action == Next::FollowSelectedLocator,
{
    match record {
        Record::WriteUncertain => Next::ReconcileOriginalWrite,
        Record::SourcePending => Next::ReconcileSource,
        Record::Candidate => {
            if !evidence.eligible_candidate {
                Next::Search
            } else if matches!(intent, Intent::Recommend) {
                Next::Recommend
            } else if matches!(evidence.paper, Paper::Listed) {
                Next::Search
            } else if matches!(evidence.paper, Paper::Unknown) {
                Next::Hold
            } else if evidence.verified_account && evidence.resolved && evidence.write_in_scope
                && covers(evidence.expected, evidence.inventory) {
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
    /// The inventory is confirmed but required PDF or text readback is incomplete.
    OwnedPendingSource,
    /// All required source checks for the original route have passed.
    OwnedMatchingInventory,
    OriginalEndedWithoutEffect,
}

pub fn reconcile(observation: Recovery) -> (record: Record)
    ensures
        (record == Record::OwnedRound) == (observation == Recovery::OwnedMatchingInventory),
        (record == Record::SourcePending) == (observation == Recovery::OwnedPendingSource),
        (record == Record::Candidate) == (observation == Recovery::OriginalEndedWithoutEffect),
        (record == Record::WriteUncertain) == (observation == Recovery::Unknown),
{
    match observation {
        Recovery::Unknown => Record::WriteUncertain,
        Recovery::OwnedPendingSource => Record::SourcePending,
        Recovery::OwnedMatchingInventory => Record::OwnedRound,
        Recovery::OriginalEndedWithoutEffect => Record::Candidate,
    }
}

}

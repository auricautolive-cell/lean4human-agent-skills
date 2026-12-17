//! Exercises the boundary between an uncertain submission and an admitted target.
#[path = "../../skills/lean4human-auto/references/discovery.rs"]
mod discovery;
use discovery::*;
use vstd::prelude::*;

verus! {

pub fn discovered_paper(listed: bool, complete_lookup: bool) {
    let locators = [1u64, 2, 3, 4];
    let evidence = Evidence {
        paper: if listed { Paper::Listed } else if complete_lookup { Paper::Absent } else { Paper::Unknown },
        eligible_candidate: true,
        verified_account: true,
        expected: &locators,
        inventory: &locators,
        resolved: true,
        write_in_scope: true,
        public_target_matches: false,
        proof_eligible: false,
    };
    let action = next(Intent::Submit, Record::Candidate, evidence);
    assert(listed ==> action == Next::Search);
    assert(!listed && !complete_lookup ==> action == Next::Hold);
    assert(!listed && complete_lookup ==> action == Next::SubmitInventory);
}

/// Definition, theorem, linked question, appendix lemma, in source order.
pub fn mixed_inventory() {
    let expected = [1u64, 2, 3, 4];
    let question_only = [3u64];
    let repeated = [1u64, 2, 3, 3];
    let reordered = [1u64, 3, 2, 4];
    let full = covers(&expected, &expected);
    let partial = covers(&expected, &question_only);
    let duplicate = covers(&expected, &repeated);
    let swapped = covers(&expected, &reordered);
    assert(full && !partial && !duplicate && !swapped);
}

pub fn interrupted_submission(intent: Intent, evidence: Evidence) {
    let record = reconcile(Recovery::Unknown);
    let action = next(intent, record, evidence);
    assert(action == Next::ReconcileOriginalWrite);
}

pub fn pending_material(intent: Intent, evidence: Evidence) {
    let record = reconcile(Recovery::OwnedPendingSource);
    let action = next(intent, record, evidence);
    assert(action == Next::ReconcileSource);
}

pub fn revision_handoff(
    complete_history: bool, eligible_parent: bool, active_candidate: bool,
    changed: bool, resolved: bool, grant: bool, scope: bool,
) {
    let selection = revision_parent(complete_history, eligible_parent, active_candidate);
    assert(!complete_history ==> selection == Selection::ResumeRead);
    assert(complete_history && (!eligible_parent || active_candidate)
        ==> selection == Selection::Skip);
    if matches!(selection, Selection::Prepare) {
        let locators = [1u64];
        let evidence = Evidence {
            paper: Paper::Revision,
            eligible_candidate: changed,
            verified_account: true,
            expected: &locators,
            inventory: &locators,
            resolved,
            write_in_scope: grant && scope,
            public_target_matches: false,
            proof_eligible: false,
        };
        let action = next(Intent::Submit, Record::Candidate, evidence);
        assert((action == Next::SubmitInventory)
            == (complete_history && eligible_parent && !active_candidate
                && changed && resolved && grant && scope));
    }
    assert(complete_history && eligible_parent && !active_candidate
        ==> selection == Selection::Prepare);
}

pub fn publication_to_proof(public_match: bool, eligible: bool, in_scope: bool) {
    let locators = [1u64];
    let evidence = Evidence {
        paper: Paper::Listed,
        eligible_candidate: true,
        verified_account: true,
        expected: &locators,
        inventory: &locators,
        resolved: true,
        write_in_scope: in_scope,
        public_target_matches: public_match,
        proof_eligible: eligible,
    };
    let record = reconcile(Recovery::OwnedMatchingInventory);
    let action = next(Intent::AttemptProof, record, evidence);
    assert((action == Next::StartProof) == (public_match && eligible && in_scope));
    assert(!public_match ==> action == Next::FollowSelectedLocator);
}

}

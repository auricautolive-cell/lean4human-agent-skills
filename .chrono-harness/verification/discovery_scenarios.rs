//! Exercises the boundary between an uncertain submission and an admitted target.
#[path = "../../skills/lean4human-auto/references/discovery.rs"]
mod discovery;
use discovery::*;
use vstd::prelude::*;

verus! {

pub fn interrupted_submission(intent: Intent, evidence: Evidence) {
    let record = reconcile(Recovery::Unknown);
    let action = next(intent, record, evidence);
    assert(action == Next::ReconcileOriginalWrite);
}

pub fn supplement_after_submission(
    owner: bool, fixed_source: bool, authorized: bool, version: u64,
) {
    let original = reconcile(Recovery::OwnedMatchingInventory);
    let first = supplement(Supplement::First, true, owner, fixed_source, authorized, false);
    let edit = supplement(Supplement::Current(version), true, owner, fixed_source, authorized, false);
    if owner && fixed_source && authorized {
        assert(first == SupplementAction::Post(0));
        assert(edit == SupplementAction::Post(version));
    } else {
        assert(first == SupplementAction::Hold && edit == SupplementAction::Hold);
    }
    let conflict = supplement(Supplement::Blocked, true, owner, fixed_source, authorized, true);
    assert(conflict == SupplementAction::Hold);
    assert(original == Record::OwnedRound);
}

pub fn lost_supplement_reply(route: bool, authorized: bool, saved_bytes: bool, dedup: bool) {
    let sent = supplement(Supplement::Sent, route, true, true, authorized, true);
    assert(route ==> sent == SupplementAction::ReadRequest);
    assert(!route ==> sent == SupplementAction::Hold);
    let found = supplement(Supplement::Matched, route, true, true, authorized, false);
    assert(route ==> found == SupplementAction::ReturnReceipt);
    assert(!route ==> found == SupplementAction::Hold);
    let missing = supplement(
        Supplement::MissingReceipt, route, true, true, authorized, saved_bytes && dedup,
    );
    assert((missing == SupplementAction::ReplaySaved)
        == (route && authorized && saved_bytes && dedup));
    assert(missing != SupplementAction::Post(0));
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
        let evidence = Evidence {
            eligible_candidate: changed,
            verified_account: true,
            complete_inventory: resolved,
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
    let evidence = Evidence {
        eligible_candidate: true,
        verified_account: true,
        complete_inventory: true,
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

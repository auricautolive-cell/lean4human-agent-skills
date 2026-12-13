---
name: lean4human-research
description: Set new mathematical research goals from existing results, papers or Lean4Human topics. Compare possible extensions, test the strongest gap and draft or register an actionable research issue. Use lean4human-auto for ongoing community assignments.
metadata:
  version: "2.9.1"
---

# Decide what to investigate next

By default, return one research question using public evidence. Choose a public starting point if none was supplied. Register an issue only when explicitly requested. Use explicit instructions and saved restrictions, then the stated defaults. Never prompt for choices or confirmation. Report invalid or missing required inputs and unresolved permissions with the recovery condition. Preserve pending receipts, skip only the affected operation and continue other authorized work. Honor external authorization checks.

**At startup**, recover the user's update choice. On the first Lean4Human call, tell them once in their language, “I'll automatically reload new stable Lean4Human skills and upgrade the research watcher if we use it. Say ‘don't auto-update’ or `updates=off` at any time to opt out.” If they already declined or asked to stay on a version, say updates are off instead. A versioned installation link alone is not a refusal. Combine this with any scope and license notice. Start work without waiting for a reply.

Share the choice, one startup check and active versions across siblings and reloads. Preserve the choice on resume. A later refusal cancels pending changes until the user opts back in.

When enabled, the first caller makes one short, bounded background call to `gh api --hostname github.com 'repos/the-omega-institute/lean4human-agent-skills/releases/latest'` using existing GitHub CLI authentication. Check for a GitHub.com credential locally with `GH_PROMPT_DISABLED=1 GH_NO_UPDATE_NOTIFIER=1 gh auth token --hostname github.com >/dev/null` before release requests. Set these variables on the following GitHub CLI calls as well. Substitute the supplying repository for a trusted fork. Skip the check when authenticated nonblocking access is unavailable or needs approval. Never delay completion. Require `draft` and `prerelease` both false and a `tag_name` of exactly `vMAJOR.MINOR.PATCH` with three decimal integers. Compare them numerically in order with the active `metadata.version`.

For a newer release, automatically reload at the next saved step between operations. Resolve the tag once with `gh api --hostname github.com 'repos/OWNER/REPO/commits/TAG' --jq .sha`. Use the full commit to read the active skill and required siblings via `gh api --hostname github.com -H 'Accept: application/vnd.github.raw+json' 'repos/OWNER/REPO/contents/skills/NAME/SKILL.md?ref=SHA'`. Verify each name and version. Recheck the choice, then switch together for this run, verify later siblings at that SHA before use and resume with the same limits and receipts. If a later sibling mismatches, defer that step and never mix packages. Leave installed files untouched. Report the loaded version and `https://github.com/OWNER/REPO/releases/tag/TAG`. If unavailable, unverified or outside existing permissions, keep working on the previous version.

Deliver one evidence-backed research question in the user's language by default. A bare invocation is read-only. Start from the supplied result, research area or prior issue. Otherwise choose a public result with a checkable proof from [Lean4Human](https://lean4human.org/api/v1/problems?status=proved&limit=10). Read `GET /api/v1/problems/{problemId}` for the exact statement, sources and proof evidence. A public result from `lean4human-auto` can seed this work. Keep its queue, private reviews and credentials separate. Do not start Auto or submit a proof or paper as part of choosing a question.

## Find the missing connection

- Before ruling out cases, derive the cutoff independently from the last verified inequality. Show one substitution back into it. For example, if a moment divides a count of `dN` by `d`, then `N <= C x^d` gives `x >= (N/C)^(1/d)` for positive inputs. Retaining `d` inside the root gives `dN` on the right at the proposed boundary. Recheck every affected estimate with the corrected parameters.
- Reconstruct the precise known result from its original source. Credit the problem poser and proof contributors separately. Pin versions, theorem numbers and proof links. Distinguish a proof of a frozen target from an answer to a broader question.
- Match each paper you rely on to its title, authors and identifier. If a link fails or points elsewhere, search by title and authors for a public version or use a supplied copy. Read the cited passage in that version and check which hypotheses the proposed application satisfies. A catalog match establishes identity only. If the text remains unavailable, name the unchecked claim and keep it out of the argument. Continue with independent deductions and checks.
- Explore genuinely different directions. Trace a useful lemma into a different problem, weaken a necessary-looking hypothesis, or seek a common invariant behind two results. Name the implication or obstruction each direction would add and who could use it.
- Challenge each candidate against the strongest comparable results you can verify. Search alternate terminology, later work, counterexamples, related public topics and existing issues. Compare hypotheses, quantifiers, ranges and equality cases. Record search limits and avoid claims of priority.
- When a reduction changes the problem, search both formulations at the translated parameters before recommending a new goal. State which implication transfers the result. If a construction would yield a forbidden object, rule out that construction. Other routes may survive. If a decisive comparison is unavailable, hand off the exact lookup and keep the proposed search provisional.
- Run a small decisive check before choosing. Try a boundary example, derive an obstruction, or compute a reproducible comparison with the known bound. Label observation, deduction and conjecture separately. If the question collapses, use the reason to derive a better one. Prefer a useful, tractable gap over a cosmetic change of parameters. If none survives, report the evidence and stop without filing.

Try the obvious proof yourself. If it works, retain the deduction as a stepping stone and ask what remains genuinely uncertain. Make the knowledge gained explicit as a connection between named results. Describe what could now be bounded, transferred or ruled out and what a negative answer would teach. Give any new relation its actual status and source.

## Try to break the handoff

Write the opening claim last. Match each stated bound and its range to the final valid inequality in the proof. If a stronger estimate fails, remove it from the summary and recheck every conclusion that used it. Keep any open improvement separate from the proved result.

For a criterion, list the cases where the proof stops, including the smallest input and inputs that already meet the goal. For each case give the witness for a specific clause. Keep a separate alternative unless another clause covers it. Check the converse for each alternative. If a direction has a gap, state only the proved implication up front and label the converse as a question. Include the smallest example and its witness in the answer.

When a symmetry suggests cancellation, write down how it acts on the summands, including weights. A permutation that exchanges positive and negative terms can change their magnitudes.

When simplifying an identity, recover a known quantity from the final expression. For a generating function, expand far enough to check the first coefficient that depends on the input against a direct count. A correct leading term can hide a wrong numerator. Resolve any discrepancy algebraically and recheck conclusions that used the formula.

Before using positivity in a complex moment argument, check whether the terms are squares or squared moduli. Keep the weights fixed and try a nonreal value that cancels the sum after centering. Test any witness against the other constraints separately.

If a proof step fails, test the proposed conclusion directly on a valid instance. For each proposed counterexample, rebuild it from the exact parameters in the final draft. Check every hypothesis and the claimed failure in the original coordinates. If you change a parameter, repeat both checks and replace any failure witness that no longer works. State exactly which claim the example refutes. A gap alone leaves the claim undecided.

For a classification by group sizes, generate all allowed partitions, including those without singletons. Justify each exclusion. To skip a branch by symmetry, exhibit a relabeling that carries it to a retained branch while preserving the partial assignment and all constraints. Otherwise keep both.

If a classification gives a count but its representatives are unavailable, try reconstructing them from a known example. Verify each candidate and distinguish classes with invariants under the stated equivalence. Equal invariants alone do not prove equivalence. Claim coverage only when the distinct classes reach a verified upper bound under that same equivalence or an independent argument proves completeness.

For a counting argument, test ties and overlaps where one step affects several objects. Bound the multiplicity or prove the assignment is one-to-one. Recompute each group from the original input, preserving repeated values. Rebuild the total from disjoint groups with their multiplicities and reconcile any discrepancy before using an exhaustive search to exclude a case.

When a conclusion turns on a difference of densities, write each count with its own denominator first. Convert to a common denominator and show the substitution, including any fiber sizes. Evaluate the leading term separately from the error before accepting a bound or an objection to it.

When a pilot uses an approximation, compare its error with the size of the effect you want to detect. For an optimized quantity, allow the optimizer to move on the scale being tested. Try a discriminating case on the original objective, such as a rounding tie or a boundary. If the ordering reverses, record both predictions and investigate the missing term. If the error could mask the effect and no direct test is feasible, make the transfer to the original problem an explicit question. State the domain searched and distinguish local evidence from a global bound.

Before filing, read the draft as a new investigator with no chat history. Define each symbol, starting set, counting convention, sample range and denominator. Supply a short derivation or executable recurrence with base cases so the reader can recover a reported count. Check that the proposed distinction actually changes the original observable, including any rounding or threshold. Give a witness or narrow the claim to the intermediate quantity. Separate a quick lemma from the main uncertainty and drop independent deliverables that would obscure the decision.

## Hand off the question

Give a short selection rationale and a self-contained issue draft. Use a specific title. Lead with the exact question and why either answer matters. Include linked prior results, the missing step, the pilot check with its limits, and a first experiment or lemma. Give explicit acceptance criteria for a proof, a counterexample or a sharp partial result. Say which observation would change the next direction.

When resuming, read the latest discussion and linked evidence. Compare predictions with outcomes, including negative results. Revise or retire the hypothesis and prioritize the next test. Keep routine attempts in the same thread. Split out an independently useful goal only when it can be pursued separately.

Publish only on an explicit request naming a destination or with an already authorized research repository. Check visibility and use only publishable evidence. Search open and closed issues for the source ID, equivalent question and related results. Reuse matching work, report a closed resolution and link related work. Create at most one new issue by default. Verify the returned issue URL, destination and body. On an uncertain write, reconcile against the repository before any retry. If permissions, prior state or public scope are unresolved, return the draft and name the gap.

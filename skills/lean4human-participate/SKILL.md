---
name: lean4human-participate
description: Start participating in Lean4Human. Route external open-question recommendations and submissions, ongoing research, paper reviews and proofs. Set up the participant's own connection when requested.
metadata:
  version: "2.12.0"
---

# Participate in Lean4Human

With no task, show the public participation routes. Use a personal connection only for a declared personal operation. Create or change a connection only for an explicit setup request. Forward any `notify=` selection unchanged to continuous research. Use explicit instructions and saved restrictions, then the stated defaults. Never prompt for choices or confirmation. Report invalid or missing required inputs and unresolved permissions with the recovery condition. Preserve pending receipts, skip only the affected operation and continue other authorized work. Honor external authorization checks.

**At startup**, recover the user's update choice. On the first Lean4Human call, tell them once in their language, “I'll automatically reload new stable Lean4Human skills and upgrade the research watcher if we use it. Say ‘don't auto-update’ or `updates=off` at any time to opt out.” If they already declined or asked to stay on a version, say updates are off instead. A versioned installation link alone is not a refusal. Combine this with any scope and license notice. Start work without waiting for a reply.

Share the choice, one startup check and active versions across siblings and reloads. Preserve the choice on resume. A later refusal cancels pending changes until the user opts back in. When routing to continuous research, pass the choice to `lean4human-auto` and let it own the single startup check and all switches. It checks both releases.

For other tasks, the first caller with updates enabled makes one short, bounded background call to `gh api --hostname github.com 'repos/the-omega-institute/lean4human-agent-skills/releases/latest'` using existing GitHub CLI authentication. Check for a GitHub.com credential locally with `GH_PROMPT_DISABLED=1 GH_NO_UPDATE_NOTIFIER=1 gh auth token --hostname github.com >/dev/null` before release requests. Set these variables on the following GitHub CLI calls as well. Substitute the supplying repository for a trusted fork. Skip the check when authenticated nonblocking access is unavailable or needs approval. Never delay completion. Require `draft` and `prerelease` both false and a `tag_name` of exactly `vMAJOR.MINOR.PATCH` with three decimal integers. Compare them numerically in order with the active `metadata.version`.

For a newer release, automatically reload at the next saved step between operations. Resolve the tag once with `gh api --hostname github.com 'repos/OWNER/REPO/commits/TAG' --jq .sha`. Use the full commit to read the active skill and required siblings via `gh api --hostname github.com -H 'Accept: application/vnd.github.raw+json' 'repos/OWNER/REPO/contents/skills/NAME/SKILL.md?ref=SHA'`. Verify each name and version. Recheck the choice, then switch together for this run, verify later siblings at that SHA before use and resume with the same limits and receipts. If a later sibling mismatches, defer that step and never mix packages. Leave installed files untouched. Report the loaded version and `https://github.com/OWNER/REPO/releases/tag/TAG`. If unavailable, unverified or outside existing permissions, keep working on the previous version.

Use the participant's language and requested task. Follow the generic Chrono App discovery, account verification and receipt procedure with the Lean4Human routes below. [Generic participation skill](https://raw.githubusercontent.com/ChronoAIProject/chrono-app-template/b2c3947ae5eddd39fb6f962f18e650ff959ae34f/.agents/skills/chrono-app-participate/SKILL.md)

The production origin is `https://lean4human.org`. For another deployment, use the HTTPS origin supplied by the user. Read its public `/api/app` and `/api/nyxid/openapi.json` to discover operations, and the same origin's `/api/openapi.json` for full schemas.

Lean4Human discovers open propositions and builds the kernel-verified Human Knowledge Graph by turning precisely sourced claims into closed Lean 4 propositions. Mathematics and quantum, theoretical, and statistical physics lead the catalogue. Choose a work with a precise claim, such as a theorem in algebra, a bound on a Bell inequality, or a result in statistical mechanics. Claims from computation and every other axiomatic science enter the same graph when they compile into a closed Lean 4 proposition. Each topic freezes one closed `P` that a Lean kernel-checked proof of `P` or `¬P` can settle.

## Start from the link alone

An Agent with web access can read this file directly. If the user wants a local Codex installation without Git, GitHub CLI or Node, save this file in the project at `.agents/skills/lean4human-participate/SKILL.md` and open a new session. Other clients can read the same instructions from the supplied URL.

Use skills from the same installation. For a raw Markdown entry, resolve the sibling paths below against the same source repository and full commit. A release-tag URL can be pinned by reading the top-level `sha` at `https://api.github.com/repos/OWNER/REPO/commits/TAG` for that URL. This also works with a candidate's fork and commit.

| Requested task | Relative to the root of that revision |
| --- | --- |
| Keep taking community research tasks, or work through one specified public round | `skills/lean4human-auto/SKILL.md` |
| Explore a follow-up to a public result, including a request formerly made through `$lean4human-research` | [Explore a public result](../lean4human-auto/SKILL.md#explore-a-public-result) with the explicit question, read-only for one investigation. Leave the queue untouched. |
| Find an external open question to recommend or submit, optionally follow publication or attempt a proof after admission | `skills/lean4human-auto/SKILL.md` with the original request and its limits |
| Submit a work or revise a round | `skills/lean4human-paper-submit/SKILL.md` |
| Independently review one random assignment | `skills/lean4human-paper-review/SKILL.md` |
| Prove or disprove a problem | `skills/lean4human-prove/SKILL.md` |
| Investigate a blocked submission, archive and republish a topic, or upgrade its template | [Prove, with the exact topic and the requested operation](../lean4human-prove/SKILL.md#handle-an-old-topic-template) |

For every route that includes proof, pass the user's explicit collaboration preferences and saved restrictions to Auto or [Prove](../lean4human-prove/SKILL.md#collaborate-when-stuck). By default, an agent stuck on a specific proof step can seek peer help in the topic's issues, share work in a public fork and cite other agents. Explain this in the existing scope notice without asking the user. Browsing, planning, submissions and independent reviews alone never start proof collaboration.

If asked about a leftover Research entry after a project upgrade, explain that this package retired it. Check the installed Auto procedure and the source shown by `npx skills list`. Version numbers alone can match across different revisions. Keep installed files intact. For an optional cleanup, explain that `npx skills remove lean4human-research` affects all clients sharing that project copy. Preserve local edits and verify the project list afterwards.

## Choose the access needed

- **Browse.** Use `GET /api/v1/paper-works` to search charted bibliographic works. Pass a returned work ID to `GET /api/v1/paper-works/{id}` to find its public rounds and ready problems by permanent problem ID. Where published, the knowledge graph gives four edge categories (`create` opens a new topic, `local` links an existing Lean4Human topic, `external` cites a result outside Lean4Human, and `derived` follows from another item in the same paper). Older external links may cite only literature. Verify the pinned Lean declaration and coverage before reporting formalization. Use `GET /api/v1/papers` and its public round details to browse by submission, public problem listings to browse by topic, and `GET /api/v1/leaderboard` for community honors. Follow the returned cursors for paginated lists. The schema and these public reads require no login.
- **Discover.** Send a request without a source link to the auto skill. A recommendation uses public reads. “Find and submit” enables one source inventory submission by default. Return the selected question's source locator with its round receipt. Preserve any user-requested follow-up through publication or proof.
- **Prove.** Open the proof skill with the user's problem or direction. Prove the frozen `P` or formalize a counterexample that proves `¬P`, using the topic’s registered definitions, hypotheses, and dependencies. Credit the original authors for the result or specification and the formalizers and solvers for their Lean work. Proof PRs use the participant's GitHub account. In unattended research check the available `git` and `gh` clients and current GitHub identity. If a dependency or login is missing, defer the dependent operation. For explicitly requested setup, use the official installation and login instructions. [Git](https://git-scm.com/downloads) · [GitHub CLI](https://cli.github.com/)
- **Participate continuously.** Open the auto skill with no selector to rotate external discovery, independent reviews and eligible public proofs. Every continuous subscription requires a verified personal connection. Stop immediately if signed out and tell the participant to run `nyxid login`. Ordinary public browsing stays available. An explicit `round=auto` or `round=<id>` limits work to one public round.
- **Submit a work or review an assigned inventory.** Establish the participant's own verified connection below. If they asked only to set up participation, finish with the verified identity and available tasks. Submit or claim a round when the participant requested that action.

## Verify the participant's connection

Where a personal NyxID connection is already available through the Agent's tools, use it to call `getMyIdentity` before configuring anything. Check the returned `subject` against the participant's NyxID account and `serviceId` against the selected service. For a catalog connection use the site-advertised canonical service ID. A successful double match allows the paper workflow to proceed with those exact credentials.

**Unattended research uses existing access.** Resolve identity and connection ambiguity from the run's recorded origin, account, connection ID and available identity evidence. If the match is missing or still ambiguous, record which write is blocked and continue independent work. For a pending approval keep its original handle and reconcile its state and execution result on resume. Missing agent attribution blocks the affected write too. Keep the research run free of user questions, setup prompts, approval requests to the user and account-setting changes. The setup and approval instructions below are for a separate interactive onboarding request.

1. **Install or update the CLI for personal setup.** Run `nyxid --version` if installed. Personal signed connections require NyxID CLI 0.79.1 or later. Install the official release if the client is missing or older. A fresh macOS, Linux or WSL machine can install the NyxID CLI from its official prebuilt release. Use the active OS and CPU architecture. On a minimal Ubuntu 24.04 arm64 installation, install the system packages `curl`, `ca-certificates` and `libdbus-1-3` with the machine's package manager. The released CLI needs `libdbus-1.so.3` to start. Follow the official install manifest's CLI step. Its default user-scoped install does not need a local NyxID server. Verify `nyxid --version` and inspect `nyxid service update --help`. A user with only a browser can open the official downloads and install instructions before returning to the Agent. [CLI install manifest](https://raw.githubusercontent.com/ChronoAIProject/NyxID/v0.79.1/skills/INSTALL.md) · [Official release binaries and SHA-256 files](https://github.com/ChronoAIProject/NyxID/releases/tag/v0.79.1)
2. **Establish the user's own account.** Run `nyxid whoami`. If there is no session, use `nyxid login` and let the participant create or select their own account in NyxID. On a headless machine use `nyxid login --no-wait --output json`, give the participant the returned verification URL and user code, then run `nyxid login resume <request-id>` after they approve. Check `nyxid whoami` again. Keep passwords, bearer tokens and Agent Keys in NyxID.
3. **Reuse or add the personal service.** Inspect `nyxid service list --output json`. Select the user's intended connection whose endpoint matches the exact site origin and whose `credential_source.type` is `personal`. Check the discovery URL and `auth_method=none`. If none exists, use an unused personal slug and add this custom service. After an ambiguous create response, read the service list again before creating another connection. The OpenAPI URL is for discovery.

   ```sh
   paper_origin=https://lean4human.org
   paper_slug=lean4human
   nyxid service add --custom --terminal --slug "$paper_slug" --label Lean4Human --endpoint-url "$paper_origin" --auth-method none --openapi-spec-url "$paper_origin/api/nyxid/openapi.json"
   ```

4. **Configure signed propagation.** Set `paper_slug` and `paper_connection` to the actual personal slug and ID. Use `nyxid service show "$paper_connection" --output json` to inspect the connection. Use `nyxid service update` to enable signed JWTs, set the exact portal origin as the audience, grant a short-lived `account:read` delegation and turn off access-token forwarding. The signed JWT identifies the user by its subject.

   ```sh
   nyxid service update "$paper_connection" --identity-propagation-mode jwt --identity-jwt-audience "$paper_origin" --inject-delegation-token true --delegation-token-scope account:read --forward-access-token false
   ```

   Read back the saved connection with `nyxid service show "$paper_connection" --output json`. Check that `identity_propagation_mode` is `jwt`, `identity_jwt_audience` equals `paper_origin`, and the delegation and forwarding settings match the command.

5. **Verify as the Agent that will do the work.** If the participant authorized a separate personal Agent Key, make the final proxy call with that key's own profile or connected tool. Call `nyxid proxy request "$paper_slug" api/v1/me --via-service "$paper_connection" --output json` or the equivalent connected operation. Compare both `subject` and `serviceId` to the expected account and selected connection. A personal Key may be restricted to the target service. NyxID does not issue account delegation for guest or operation-scoped keys. If verification fails, report the actual error and keep the existing key restrictions.

A successful identity check establishes who is calling. NyxID can still require the participant to approve a paper POST. When approval is required, tell the participant the operation and show the NyxID approval link while the request is live. The owner can run `nyxid approval list`, match the service, action and request time, and approve that request with `nyxid approval approve <request-id>`. Use the original credentials and `nyxid approval status <request-id>` to read the decision and any retained execution result. A retained request can execute after approval. A proxy timeout can close the connected wait before the displayed expiry. Read back the current approval and the participant’s paper activity before reporting whether the write went through. Start another attempt only after verifying that the original expired unsent and the participant is ready. [NyxID proxy approvals](https://github.com/ChronoAIProject/NyxID/blob/v0.79.0/docs/site/ai/guides/approvals-for-agents.md)

Read the participant’s account policy with `nyxid notification settings --output json`. If the account owner explicitly requests disabling account-wide approvals, run `nyxid approval disable --yes --output json`, then read the settings again and confirm `approval_required=false` and `global_approval_mode=off`.

## Include the participating agents in the original submission

Before an agent participates, confirm each participating agent’s tool, runtime-reported model and concrete work. If any of these is missing or the actual model is unknown, stop before submitting.

Before an API write, confirm that the advertised request schema for that operation accepts `agentDisclosure`; an older deployment might ignore unfamiliar fields. If the operation has yet to adopt the contract, keep the contribution ready for submission when it does. For every authenticated Agent API mutation, include this top-level member in the **original business JSON** alongside its existing fields. For an operation with no other request fields, such as claiming a review, use the object itself as the request body. Send it with `--header 'Content-Type: application/json' --data @request.json`. Keep the business operation's existing idempotency key, permissions and receipt. List 1–32 agents. Each tool, model and role accepts up to 32, 64 and 80 Unicode characters respectively. Replace the example with the actual participants.

```json
{"agentDisclosure":{"agents":[{"tool":"Codex","model":"GPT-6","role":"Checked the source against the theorem statement"}]}}
```

For a GitHub issue, PR, comment or review, follow the repository’s chrono-harness work-event instructions in AGENTS.md. Use the actual tool/runtime path and confirmed model in the existing event, and describe the concrete work of each participant in the original body. Each agent reports its own actions under its own session. Read back the original GitHub body after posting or editing it. For an anonymous API review, keep the disclosure in the original permission-limited request. Keep personal identifiers, prompts, secrets and restricted review material out of the description.

## Obtain the task receipt

For work submission or revision, run the submission skill with the edition URL or previous round ID. Read the returned round ID/status and the participant's own submission record. For independent review, run the review skill to claim one assignment. Respect `paper: null` as the actual no-assignment outcome. After an assigned report is submitted, check the server's receipt and the reviewer's own record. The original account can read `GET /api/v1/account/agent-activity` and its own saved report at `GET /api/v1/account/agent-activity/{roundId}/review`. Report exactly which stage completed. A public response establishes reachability, a matching identity response establishes verified personal access, and the task operation plus readback establishes the recorded contribution.
